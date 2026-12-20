//! The ledger: every claim, on the disk before anything goes to a device.
//!
//! The table is `points_claim`, in the [node store](kelva_base::store), which says how the file is opened
//! and what happens to a table of another shape.
//!
//! # Two ways to store
//!
//! - [`Ledger::commit`] is for what gives the node a right: a new claim. When it fails, the claim was not
//!   made, also when nobody knows whether it is on the disk all the same.
//! - [`Ledger::record`] is for what the node has found out, and for what takes a right away: an outcome, an
//!   end. It always succeeds. What cannot be stored is kept, and stored together with the next change or a
//!   second later. Until then a [`Claim::is_recorded`] says so.
//!
//! Whole rows are stored, so the newest one of a claim is all there is to keep. Each is written over the row
//! of the same claim if there is one, in the same change. So it does not matter whether an earlier try
//! came to the disk. One change holds everything that waits, and one [writer](Writer) makes them all.

mod row;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::id::{ClaimId, PointId};
use kelva_base::store::{ChangeError, Shape, Store, StoreError, Writer};
use rusqlite::{Connection, OptionalExtension, Transaction};
use tokio::task::spawn_blocking;

pub(super) use self::row::{is_same_request, normal_end, normal_text, to_the_microsecond};
use super::claim::{Claim, Orphan, Outcome};
use super::request::RequestKey;
use super::settings::LedgerError;

/// How long the ledger waits after the storage failed before it tries again. One try can take five
/// seconds, and an end must not wait for each of them.
const PAUSE: Duration = Duration::from_secs(1);

/// The most claims that wait for the storage before new ones are refused without a try.
const MOST_UNSAVED: usize = 64;

const SHAPE: Shape = Shape {
    name: "points_claim",
    table: row::TABLE,
    indexes: row::INDEXES,
};

/// The claims, as the command path writes them.
#[derive(Debug)]
pub(super) struct Ledger {
    /// The only one that changes the table. `None` while a call runs on it.
    writer: Option<Writer>,
    /// The claims whose newest state is not on the disk.
    unsaved: BTreeMap<ClaimId, Claim>,
    /// When the storage is tried again after it failed.
    paused_until: Option<MonotonicTime>,
    view: Arc<View>,
}

/// A claim that is not over, and the one that it took the place of if that is not settled.
pub(super) type Opened = (Claim, Option<Claim>);

impl Ledger {
    /// Takes the ledger in `store`, and reads the claims that are not over. Each comes with the claim that it
    /// took the place of, unless its own value was seen in the slot. The table is made when it
    /// is not there. It blocks for as long as the disk takes, and up to five seconds for another connection.
    ///
    /// # Errors
    ///
    /// [`LedgerError::Unreadable`] when the row of a claim that is not over cannot be read: nobody could
    /// end it.
    pub(super) fn open(store: &Store) -> Result<(Self, Vec<Opened>), LedgerError> {
        let mut writer = store.writer(&[SHAPE])?;
        let open = writer.read(open_claims)?;
        let view = View {
            reader: Mutex::new(store.writer(&[SHAPE])?),
            shown: Mutex::default(),
        };
        let ledger = Self {
            writer: Some(writer),
            unsaved: BTreeMap::new(),
            paused_until: None,
            view: Arc::new(view),
        };
        ledger.show(open.iter().map(|(claim, _)| claim), true);
        Ok((ledger, open))
    }

    /// What others see of the ledger.
    pub(super) fn view(&self) -> Arc<View> {
        Arc::clone(&self.view)
    }

    /// Stores `claims`, all in one transaction or none of them. They are on the disk when this is `Ok`.
    ///
    /// # Errors
    ///
    /// Whether they are not there, or [may be](ChangeError::NotKnown). Whoever gets an error
    /// [records](Self::record) how those claims really are.
    pub(super) async fn commit(
        &mut self,
        claims: Vec<Claim>,
        now: MonotonicTime,
    ) -> Result<(), ChangeError<StoreError>> {
        if self.unsaved.len() >= MOST_UNSAVED {
            let known = self.view.lock().storage.clone();
            return Err(ChangeError::NotStored(known.unwrap_or(StoreError::Full)));
        }
        let mut all = self.unsaved.clone();
        all.extend(claims.into_iter().map(|claim| (claim.id, claim)));
        self.put(all, now).await
    }

    /// Takes how `claims` are now, and stores it as soon as the storage works.
    pub(super) async fn record(&mut self, claims: Vec<Claim>, now: MonotonicTime) {
        self.keep(claims);
        self.retry(now).await;
    }

    /// Takes how `claims` are now, and stores it with the next change.
    pub(super) fn keep(&mut self, claims: Vec<Claim>) {
        self.show(&claims, false);
        let claims = claims.into_iter().map(|claim| (claim.id, claim));
        self.unsaved.extend(claims);
    }

    /// Stores what waits for the storage, unless it has just failed.
    pub(super) async fn retry(&mut self, now: MonotonicTime) {
        let is_paused = self.paused_until.is_some_and(|until| now < until);
        if !self.unsaved.is_empty() && !is_paused {
            // An error shows in the view, and the claims stay.
            let _ = self.put(self.unsaved.clone(), now).await;
        }
    }

    /// Whether the ledger can keep one more refusal for later. It always keeps what concerns a claim that
    /// was made: there are no more of those than points.
    pub(super) fn has_room(&self) -> bool {
        self.unsaved.len() < MOST_UNSAVED
    }

    /// The claim of the request with `key`.
    pub(super) async fn by_key(&mut self, key: &RequestKey) -> Result<Option<Claim>, LedgerError> {
        let has_it = |claim: &Claim| claim.key.as_ref() == Some(key);
        let shown = self.view.find(has_it);
        if shown.is_some() {
            return Ok(shown);
        }
        let text = key.as_str().to_owned();
        let found = self
            .on_disk(move |writer| writer.read(|moment| find(moment, row::SELECT_BY_KEY, &text)))
            .await?;
        // The disk may have a claim that gave its key back since: it was never known whether it was stored.
        Ok(found.filter(|claim| self.view.shown(claim.id).is_none_or(|newer| has_it(&newer))))
    }

    /// The claim with `id`.
    pub(super) async fn by_id(&mut self, id: ClaimId) -> Result<Option<Claim>, LedgerError> {
        let shown = self.view.shown(id);
        if shown.is_some() {
            return Ok(shown);
        }
        let id = id.to_string();
        self.on_disk(move |writer| writer.read(|moment| find(moment, row::SELECT_BY_ID, &id)))
            .await
    }

    async fn put(
        &mut self,
        claims: BTreeMap<ClaimId, Claim>,
        now: MonotonicTime,
    ) -> Result<(), ChangeError<StoreError>> {
        let stored = self
            .on_disk(move |writer| {
                Ok(writer
                    .change(|change| put(change, &claims))
                    .map(|()| claims))
            })
            .await;
        // The thread failed, and with it every later change. Nobody knows how far it came.
        let lost =
            |error: LedgerError| ChangeError::NotKnown(StoreError::Sqlite(error.to_string()));
        match stored.unwrap_or_else(|error| Err(lost(error))) {
            Ok(claims) => {
                self.unsaved.clear();
                self.paused_until = None;
                self.view.lock().storage = None;
                self.show(claims.values(), true);
                Ok(())
            }
            Err(error) => {
                self.paused_until = Some(now.saturating_add(PAUSE));
                let (ChangeError::NotStored(why) | ChangeError::NotKnown(why)) = &error;
                self.view.lock().storage = Some(why.clone());
                Err(error)
            }
        }
    }

    /// Runs `work` where it may block. Whoever drops this call drops the ledger with it.
    async fn on_disk<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Writer) -> Result<T, LedgerError> + Send + 'static,
    ) -> Result<T, LedgerError> {
        let lost =
            || LedgerError::Store(StoreError::Sqlite("the store's thread failed".to_owned()));
        let mut writer = self.writer.take().ok_or_else(lost)?;
        let done = spawn_blocking(move || {
            let result = work(&mut writer);
            (writer, result)
        });
        let (writer, result) = done.await.map_err(|_| lost())?;
        self.writer = Some(writer);
        result
    }

    /// Shows how `claims` are. One that is over and on the disk is found there.
    fn show<'a>(&self, claims: impl IntoIterator<Item = &'a Claim>, is_recorded: bool) {
        let mut shown = self.view.lock();
        for claim in claims {
            if claim.is_open() || !is_recorded {
                let claim = Claim {
                    is_recorded,
                    ..claim.clone()
                };
                shown.claims.insert(claim.id, claim);
            } else {
                shown.claims.remove(&claim.id);
            }
        }
    }
}

/// Writes every one of `claims` into the table, each over its own row if it has one.
fn put(change: &Transaction<'_>, claims: &BTreeMap<ClaimId, Claim>) -> Result<(), StoreError> {
    // A point has one claim that is open, and a key belongs to one claim. So the claim that gives something
    // up comes before the one that gets it. The indexes refuse everything else.
    let mut claims: Vec<_> = claims.values().collect();
    claims.sort_by_key(|claim| (claim.is_open(), claim.key.is_some()));
    claims
        .into_iter()
        .try_for_each(|claim| row::put(change, claim))
}

/// The claims that are not over, the oldest first.
fn open_claims(moment: &Transaction<'_>) -> Result<Vec<Opened>, LedgerError> {
    let mut statement = moment.prepare(row::SELECT_OPEN).map_err(failed)?;
    let mut rows = statement.query([]).map_err(failed)?;
    let mut open = Vec::new();
    while let Some(row) = rows.next().map_err(failed)? {
        let claim = row::read(row)?;
        // Until then the value of the earlier one may still be in the slot, and it is the node's.
        let is_settled = matches!(claim.outcome, Outcome::Applied | Outcome::Shadowed { .. });
        let earlier = match claim.replaces.filter(|_| !is_settled) {
            None => None,
            Some(id) => {
                let earlier = find(moment, row::SELECT_BY_ID, &id.to_string())?;
                Some(earlier.ok_or_else(|| row::unreadable(row, "replaces"))?)
            }
        };
        open.push((claim, earlier));
    }
    Ok(open)
}

fn find(
    connection: &Connection,
    statement: &str,
    wanted: &str,
) -> Result<Option<Claim>, LedgerError> {
    let found = connection
        .query_row(statement, [wanted], |row| Ok(row::read(row)))
        .optional()
        .map_err(failed)?;
    found.transpose()
}

fn failed(error: rusqlite::Error) -> LedgerError {
    LedgerError::Store(error.into())
}

/// What others see of the ledger. Reading it waits for no device.
#[derive(Debug)]
pub(super) struct View {
    /// A second connection, which only reads. So nobody who looks at the ledger waits for a change of it.
    reader: Mutex<Writer>,
    shown: Mutex<Shown>,
}

#[derive(Debug, Default)]
struct Shown {
    /// Every claim that is open, and every one whose newest state is not on the disk.
    claims: BTreeMap<ClaimId, Claim>,
    orphans: BTreeMap<PointId, Vec<Orphan>>,
    /// Why the storage failed, until it works again.
    storage: Option<StoreError>,
}

impl View {
    /// The claim with `id`. It blocks for as long as the disk takes, unless the claim is open.
    pub(super) fn claim(&self, id: ClaimId) -> Result<Option<Claim>, LedgerError> {
        // A claim leaves this list only once it is on the disk.
        if let Some(claim) = self.shown(id) {
            return Ok(Some(claim));
        }
        // Nothing of it is changed in between, so it is whole after a panic.
        let mut reader = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        reader.read(|moment| find(moment, row::SELECT_BY_ID, &id.to_string()))
    }

    /// The claim with `id`, if it is open or its newest state is not on the disk.
    pub(super) fn shown(&self, id: ClaimId) -> Option<Claim> {
        self.lock().claims.get(&id).cloned()
    }

    pub(super) fn open_claims(&self) -> Vec<Claim> {
        let shown = self.lock();
        let open = shown.claims.values().filter(|claim| claim.is_open());
        open.cloned().collect()
    }

    pub(super) fn orphans(&self) -> Vec<Orphan> {
        self.lock().orphans.values().flatten().cloned().collect()
    }

    pub(super) fn show_orphans(&self, point: PointId, orphans: Vec<Orphan>) {
        self.lock().orphans.insert(point, orphans);
    }

    pub(super) fn storage_error(&self) -> Option<StoreError> {
        self.lock().storage.clone()
    }

    fn find(&self, is_wanted: impl Fn(&Claim) -> bool) -> Option<Claim> {
        let shown = self.lock();
        let found = shown.claims.values().find(|claim| is_wanted(claim));
        found.cloned()
    }

    fn lock(&self) -> MutexGuard<'_, Shown> {
        // Every change is one step, so the lists are whole after a panic.
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
