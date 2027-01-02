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
//!   end. It always succeeds. What cannot be stored is kept, and stored together with the next change or
//!   after a pause. Until then a [`Claim::is_recorded`] says so.
//!
//! Whole rows are stored, so the newest one of a claim is all there is to keep. Each is written over the row
//! of the same claim if there is one, in the same change. So it does not matter whether an earlier try
//! came to the disk. One change holds everything that waits, and one [writer](Writer) makes them all.
//!
//! # An end does not wait for the disk
//!
//! Nothing here takes longer than a second, whatever the disk does: it fails, another connection keeps it
//! busy, it is slow, or a call never returns. A call that takes longer goes on [by itself](disk), and there is
//! never more than one. Until it is back, everything is kept in memory and nothing new is asked of the disk.
//! Whether the change that it makes is stored is not known until then.
//!
//! After a failure the disk is left alone for a pause, which grows from a second to a minute. No claim is made
//! while a call is out or in the pause. The first change that is stored ends all of it. When the thread of a call
//! panics that is a failure like any other, and the next call has a [writer](Writer) again.
//!
//! # A busy store is no failure
//!
//! The changes here go ahead of those of every other crate, and wait for their turn for less than anybody waits for a
//! call. So a claim that finds the store busy for too long is [known](ChangeError::NotStored) not to be stored. The disk
//! did not fail, so there is no pause and the next claim is tried at once. What only has to be recorded rests for a
//! second: else each end would wait for its turn in vain once more.
//!
//! # A slow store
//!
//! A store that takes each change, but late, would delay every end by its own changes. So it rests as well once the ends
//! that are due have waited for it for [a second](Ledger::ends_wait). While no write is under way, its calls of more than
//! [0.1 s](QUICK) keep the ends that the node has decided waiting for less than two seconds together. Then they do not wait
//! for it at all for at least a second, unless a write stores a change in that time. That repeats until no end is due.
//!
//! - **What ends the rest** is its second, or a change that the store takes in time. Only a write asks for one then.
//! - **A call that was given up never ends the rest and never shortens it**, whatever it [brings back](Ledger::take), a
//!   change or a look at the files: else the next end would wait for a second of its own. When it brings back that the
//!   store was busy, a new rest begins.
//! - A claim whose time comes while another one is being ended is decided only after that. Until then it can wait for three
//!   calls, just under three seconds together, and then for up to a second until the node looks. That holds while nobody
//!   releases a claim: a person's release in that time can add a call.
//!
//! The price: an end is not stored before its release is sent while the store rests, as with a disk that fails. With calls
//! of more than a second it stays unrecorded for the second of the rest too. If the node crashes in that time, the next
//! start finds the claim as not ended. And a write can wait for its answer for about that second as well, since the ends
//! go before it while the store rests.
//!
//! Calls of 0.1 s or less bring no rest. On a healthy disk every end is stored first, however many are due, and the last
//! one goes only after the changes of all of them.
//!
//! # What the log says
//!
//! Both ways show others how the claims are, and that is the one place where the log [says](super::told) what is new.

mod disk;
mod row;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::id::{ClaimId, PointId};
use kelva_base::store::{ChangeError, Shape, Store, StoreError, Writer};
use kelva_base::supervision::Heartbeat;
use rusqlite::{Connection, OptionalExtension, Row, Transaction};

use self::disk::{Disk, Done};
pub(super) use self::row::{is_same_request, normal_end, normal_text, to_the_microsecond};
use super::claim::{Claim, ClaimState, EndCause, Orphan, Orphans, Outcome, UnreadableClaim};
use super::footprint::ClaimsFootprint;
use super::request::RequestKey;
use super::settings::LedgerError;
use super::told::Told;

/// How long the disk is left alone after it has failed for the first time. Each pause is twice the one before.
const FIRST_PAUSE: Duration = Duration::from_secs(1);

const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// How long nothing is stored but a new claim after the store was busy, or after the ends that are due have waited for it
/// for as long.
const REST: Duration = Duration::from_secs(1);

/// A call that takes no longer is a quick one: it waits for one change of another crate, which may take half of this, and
/// makes its own.
const QUICK: Duration = Duration::from_millis(100);

/// How long nothing is asked of the disk when nothing is to be stored. Then the ledger looks whether its files
/// are still there.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// The most claims that wait for the storage before new ones are refused without a try.
const MOST_UNSAVED: usize = 64;

/// The table of the ledger and its indexes.
pub const SHAPE: Shape = Shape {
    name: "points_claim",
    table: row::TABLE,
    indexes: row::INDEXES,
};

/// The claims, as the command path writes them.
#[derive(Debug)]
pub(super) struct Ledger {
    /// The heartbeat of the path that has the ledger. Each try at the disk marks it when that is over.
    pub(super) heartbeat: Heartbeat,
    /// What changes the table, and nothing else does.
    disk: Disk,
    clock: Clock,
    /// The claims whose newest state is not on the disk.
    unsaved: BTreeMap<ClaimId, Claim>,
    /// Those that have changed since the last change of the table began. It does not store how they are now.
    changed: BTreeSet<ClaimId>,
    /// When the disk is asked again after it failed.
    paused_until: Option<MonotonicTime>,
    /// How long the pause after the next failure is.
    pause: Duration,
    /// When what is kept is stored after the store was busy or slow, if no claim is made before.
    rests_until: Option<MonotonicTime>,
    /// How long the store has taken for the calls that were not [quick](QUICK) since no end was due, or since the last
    /// rest.
    waited: Duration,
    /// When the disk is looked at again, if nothing is stored before.
    look_at: MonotonicTime,
    view: Arc<View>,
    /// What the log says of the claims.
    told: Told,
}

/// A claim that is not over, and the one that it took the place of if that is not settled.
pub(super) type Opened = (Claim, Option<Claim>);

impl Ledger {
    /// Takes the ledger in `store`, and reads the claims that are not over. Each comes with the claim that it
    /// took the place of, unless its own value was seen in the slot. The [view](Self::view) has the rows that
    /// cannot be read. The table is made when it is not there. It blocks for as long as the disk takes, and up
    /// to five seconds for another connection. From then on each try at the disk marks `heartbeat`.
    ///
    /// # Errors
    ///
    /// The error of the store. A row that cannot be read is none.
    pub(super) fn open(
        store: &Store,
        clock: Clock,
        heartbeat: Heartbeat,
    ) -> Result<(Self, Vec<Opened>), LedgerError> {
        let mut writer = store.command_writer(&[SHAPE])?;
        let (open, unreadable) = writer.read(open_claims)?;
        let view = View {
            store: store.clone(),
            shown: Arc::default(),
            unreadable,
        };
        let claims = open.iter().map(|(claim, _)| claim);
        view.show(claims.clone(), true);
        let earlier = open.iter().filter_map(|(_, earlier)| earlier.as_ref());
        let ledger = Self {
            told: Told::found(claims.chain(earlier)),
            heartbeat,
            disk: Disk::new(writer),
            unsaved: BTreeMap::new(),
            changed: BTreeSet::new(),
            paused_until: None,
            pause: FIRST_PAUSE,
            rests_until: None,
            waited: Duration::ZERO,
            look_at: clock.now().monotonic().saturating_add(LOOK_AGAIN),
            clock,
            view: Arc::new(view),
        };
        Ok((ledger, open))
    }

    /// What others see of the ledger.
    pub(super) fn view(&self) -> Arc<View> {
        Arc::clone(&self.view)
    }

    /// Stores `claims`, all in one transaction or none of them. They are on the disk when this is `Ok`. While
    /// the disk does not work it is not asked.
    ///
    /// # Errors
    ///
    /// Whether they are not there, or [may be](ChangeError::NotKnown). They may also come there later, when a
    /// call that took too long is done after all. So whoever gets an error [records](Self::record) how those
    /// claims really are before anything else. After [`StoreError::Busy`] the next claim can be made at once.
    pub(super) async fn commit(
        &mut self,
        claims: Vec<Claim>,
    ) -> Result<(), ChangeError<StoreError>> {
        self.take_up().await;
        if !self.may_ask() || !self.has_room() {
            let known = self.view.storage_error();
            return Err(ChangeError::NotStored(known.unwrap_or(StoreError::Full)));
        }
        let mut all = self.unsaved.clone();
        all.extend(claims.into_iter().map(|claim| (claim.id, claim)));
        self.put(all).await
    }

    /// Takes how `claims` are now, and stores it as soon as the disk works.
    pub(super) async fn record(&mut self, claims: Vec<Claim>) {
        self.keep(claims);
        self.retry().await;
    }

    /// Takes how `claims` are now, and stores it with the next change.
    pub(super) fn keep(&mut self, claims: Vec<Claim>) {
        self.show(&claims, false);
        self.changed.extend(claims.iter().map(|claim| claim.id));
        let claims = claims.into_iter().map(|claim| (claim.id, claim));
        self.unsaved.extend(claims);
    }

    /// Until when only a new claim is stored, because the store was busy or slow. That time may be over.
    pub(super) const fn rests_until(&self) -> Option<MonotonicTime> {
        self.rests_until
    }

    fn rests(&self) -> bool {
        let now = self.clock.now().monotonic();
        self.rests_until.is_some_and(|until| now < until)
    }

    /// Takes that an end is due, before something is recorded. Once the calls of more than [0.1 s](QUICK) have taken a
    /// second together, whatever they stored, the store rests. The last of them can take up to a second itself, so the ends
    /// have waited for less than two by then. Those that are still due after the rest wait once more.
    pub(super) fn ends_wait(&mut self) {
        if self.waited >= REST {
            self.waited = Duration::ZERO;
            self.rest();
        }
    }

    /// Takes that no end is due. The next ones have a second of their own.
    pub(super) fn no_end_waits(&mut self) {
        self.waited = Duration::ZERO;
    }

    /// Stores what waits for the disk, unless the disk has just failed or the store [rests](Self::rests_until). If nothing
    /// waits, it looks now and then whether the disk still works.
    pub(super) async fn retry(&mut self) {
        self.take_up().await;
        if !self.may_ask() || self.rests() {
            return;
        }
        if !self.unsaved.is_empty() {
            // An error shows in the view, and the claims stay.
            let _ = self.put(self.unsaved.clone()).await;
        } else if self.view.storage_error().is_some()
            || self.look_at <= self.clock.now().monotonic()
        {
            let look = |writer: &mut Writer| Done::Looked(writer.has_its_files());
            match self.call(look).await {
                Some(done) => self.take(done),
                None => self.is_late(),
            }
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
        let found = self.read(key.as_str().to_owned()).await?;
        // The disk may have a claim that gave its key back since: it was never known whether it was stored.
        Ok(found.filter(|claim| self.view.shown(claim.id).is_none_or(|newer| has_it(&newer))))
    }

    /// Reads the row with `key`, also in a pause: a disk that takes nothing may still be read.
    async fn read(&mut self, key: String) -> Result<Option<Claim>, LedgerError> {
        self.take_up().await;
        if !self.disk.is_free() {
            let known = self.view.storage_error();
            return Err(LedgerError::Store(known.unwrap_or_else(disk::no_answer)));
        }
        let find = move |writer: &mut Writer| {
            let found = writer.read(|moment| find(moment, row::SELECT_BY_KEY, &key));
            Done::Found(Box::new(found))
        };
        match self.call(find).await {
            Some(Done::Found(found)) => *found,
            Some(done) => {
                self.take(done);
                Err(LedgerError::Store(disk::failed()))
            }
            None => {
                self.is_late();
                Err(LedgerError::Store(disk::no_answer()))
            }
        }
    }

    async fn put(
        &mut self,
        claims: BTreeMap<ClaimId, Claim>,
    ) -> Result<(), ChangeError<StoreError>> {
        self.changed.clear();
        let store = move |writer: &mut Writer| {
            let stored = writer.change(|change| put(change, &claims));
            Done::Stored(stored.map(|()| claims))
        };
        match self.call(store).await {
            Some(Done::Stored(stored)) => self.stored(stored),
            // Nobody knows how far it came.
            Some(done) => {
                self.take(done);
                Err(ChangeError::NotKnown(disk::failed()))
            }
            None => {
                self.is_late();
                Err(ChangeError::NotKnown(disk::no_answer()))
            }
        }
    }

    /// Asks the disk for something, and counts how long that takes unless it is [quick](QUICK). A turn of the path can have
    /// several of these in a row, each up to a second long, so each is a piece of work of its own that marks.
    async fn call(
        &mut self,
        work: impl FnOnce(&mut Writer) -> Done + Send + 'static,
    ) -> Option<Done> {
        let asked = self.clock.now().monotonic();
        let done = self.disk.call(work).await;
        self.heartbeat.mark();
        let took = self.clock.now().monotonic().checked_duration_since(asked);
        if let Some(took) = took.filter(|took| *took > QUICK) {
            self.waited = self.waited.saturating_add(took);
        }
        done
    }

    /// Whether the disk can be asked to store something now.
    fn may_ask(&self) -> bool {
        let now = self.clock.now().monotonic();
        self.disk.is_free() && self.paused_until.is_none_or(|until| until <= now)
    }

    /// Takes what came of a call that took too long, if it is back.
    async fn take_up(&mut self) {
        if let Some(done) = self.disk.back().await {
            self.take(done);
        }
    }

    /// Takes what came of a call that was given up, of one that panicked, and of a look at the files, also of one in time.
    ///
    /// **A call that was given up leaves a rest as long as it was**, or the later end holds when it has begun another one.
    /// That it was stored shows that the disk works, and not that the next one comes in time. No look in time comes during
    /// a rest, because the store is not asked for one then.
    fn take(&mut self, done: Done) {
        let rested_until = self.rests_until;
        match done {
            // Whoever wanted it stored was told that nobody knows, and has recorded how it is since.
            Done::Stored(stored) => drop(self.stored(stored)),
            Done::Found(_) => self.fails(disk::no_answer()),
            Done::Looked(true) => self.works(),
            Done::Looked(false) => self.fails(StoreError::Gone),
            Done::Failed => self.fails(disk::failed()),
        }
        self.rests_until = self.rests_until.max(rested_until);
    }

    fn stored(
        &mut self,
        stored: Result<BTreeMap<ClaimId, Claim>, ChangeError<StoreError>>,
    ) -> Result<(), ChangeError<StoreError>> {
        match stored {
            Ok(mut claims) => {
                // What has changed since is still to be stored.
                claims.retain(|id, _| !self.changed.contains(id));
                self.unsaved.retain(|id, _| !claims.contains_key(id));
                self.works();
                self.show(claims.values(), true);
                Ok(())
            }
            Err(error) => {
                match &error {
                    ChangeError::NotStored(StoreError::Busy) => self.is_busy(),
                    ChangeError::NotStored(why) | ChangeError::NotKnown(why) => {
                        self.fails(why.clone());
                    }
                }
                Err(error)
            }
        }
    }

    fn works(&mut self) {
        self.paused_until = None;
        self.rests_until = None;
        self.pause = FIRST_PAUSE;
        self.look_at = self.clock.now().monotonic().saturating_add(LOOK_AGAIN);
        self.view.lock().storage = None;
    }

    /// The pause begins now, at the end of the try.
    fn fails(&mut self, why: StoreError) {
        let now = self.clock.now().monotonic();
        self.paused_until = Some(now.saturating_add(self.pause));
        self.pause = self.pause.saturating_mul(2).min(LONGEST_PAUSE);
        self.view.lock().storage = Some(why);
    }

    /// The change did not get its turn or the lock. Nothing is known of the disk, so a pause that has grown stays as long
    /// as it is.
    fn is_busy(&mut self) {
        self.rest();
        self.view.lock().storage = Some(StoreError::Busy);
    }

    fn rest(&mut self) {
        let now = self.clock.now().monotonic();
        self.rests_until = Some(now.saturating_add(REST));
    }

    /// The call that is out keeps everything else from the disk.
    fn is_late(&self) {
        self.view.lock().storage = Some(disk::no_answer());
    }

    /// Shows others how `claims` are, and the log says what is new of them. Whatever changes a claim comes through
    /// here, so nobody sees a change that the log does not tell.
    fn show<'a>(&mut self, claims: impl IntoIterator<Item = &'a Claim> + Clone, is_recorded: bool) {
        self.view.show(claims.clone(), is_recorded);
        self.told.tell(claims, is_recorded);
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

/// The claims that are not over, the oldest first, and the rows that the node cannot take up.
///
/// One row that cannot be read keeps no other claim from its end. Only an error of the store does.
fn open_claims(
    moment: &Transaction<'_>,
) -> Result<(Vec<Opened>, Vec<UnreadableClaim>), LedgerError> {
    let mut statement = moment.prepare(row::SELECT_OPEN).map_err(failed)?;
    let mut rows = statement.query([]).map_err(failed)?;
    let (mut open, mut unreadable) = (Vec::<Opened>::new(), Vec::new());
    while let Some(row) = rows.next().map_err(failed)? {
        let claim = match claim_or_rest(row)? {
            Ok(claim) => claim,
            Err(rest) => {
                unreadable.push(rest);
                continue;
            }
        };
        if open.iter().any(|(first, _)| first.point == claim.point) {
            unreadable.push(row::what_is_left(row, "point")?);
            continue;
        }
        // Until then the value of the earlier one may still be in the slot, and it is the node's.
        let is_settled = matches!(claim.outcome, Outcome::Applied | Outcome::Shadowed { .. });
        let earlier = match claim.replaces.filter(|_| !is_settled) {
            None => None,
            Some(id) => {
                let earlier = moment
                    .query_row(row::SELECT_BY_ID, [id.to_string()], |row| {
                        Ok(claim_or_rest(row))
                    })
                    .optional()
                    .map_err(failed)?;
                match earlier.transpose()? {
                    Some(Ok(earlier)) if is_the_one_before(&earlier, &claim) => Some(earlier),
                    // What it left in the slot is not known, and is listed if it is found there.
                    Some(Err(rest)) => {
                        unreadable.push(rest);
                        None
                    }
                    // The same when its row is not there. This claim ends in time all the same.
                    None => {
                        unreadable.push(row::what_is_left(row, "replaces")?);
                        None
                    }
                    Some(Ok(_)) => {
                        unreadable.push(row::what_is_left(row, "replaces")?);
                        continue;
                    }
                }
            }
        };
        open.push((claim, earlier));
    }
    Ok((open, unreadable))
}

/// Whether `later` can have taken the place of `earlier`.
fn is_the_one_before(earlier: &Claim, later: &Claim) -> bool {
    let slot = |claim: &Claim| {
        let hold = claim.hold.as_ref()?;
        Some((hold.slot, hold.place.clone()))
    };
    earlier.state == ClaimState::Over(EndCause::Replaced)
        && earlier.point == later.point
        && slot(earlier) == slot(later)
}

/// The claim of `row`, or what can still be read of it.
fn claim_or_rest(row: &Row<'_>) -> Result<Result<Claim, UnreadableClaim>, LedgerError> {
    match row::read(row) {
        Err(LedgerError::Unreadable { column, .. }) => row::what_is_left(row, column).map(Err),
        claim => claim.map(Ok),
    }
}

/// The claim that `statement` finds for `wanted`.
///
/// A row that cannot be read may be as the node wrote it, in a table that somebody has altered. Then the table is
/// what is wrong, and the claim can be read again once that is put right.
fn find(
    connection: &Connection,
    statement: &str,
    wanted: &str,
) -> Result<Option<Claim>, LedgerError> {
    let found = connection
        .query_row(statement, [wanted], |row| Ok(row::read(row)))
        .optional()
        .map_err(|error| SHAPE.why(connection, error))?;
    match found.transpose() {
        Err(_) if SHAPE.is_altered(connection) => Err(StoreError::OtherShape(SHAPE.name).into()),
        claim => claim,
    }
}

fn failed(error: rusqlite::Error) -> LedgerError {
    LedgerError::Store(error.into())
}

/// What others see of the ledger without the disk. Reading it waits for nothing.
#[derive(Debug)]
pub(super) struct View {
    /// Where the claims are that are not shown any more.
    store: Store,
    shown: Arc<Mutex<Shown>>,
    /// What the ledger held at the start. Nothing in the node changes such a row.
    unreadable: Vec<UnreadableClaim>,
}

#[derive(Debug, Default)]
pub(super) struct Shown {
    /// Every claim that is open, and every one whose newest state is not on the disk.
    pub(super) claims: BTreeMap<ClaimId, Claim>,
    orphans: BTreeMap<PointId, Vec<Orphan>>,
    /// The points whose slots were not read yet.
    not_read: BTreeSet<PointId>,
    /// Why the storage failed, until it works again.
    storage: Option<StoreError>,
}

impl View {
    /// Shows how `claims` are. One that is over and on the disk is found there.
    fn show<'a>(&self, claims: impl IntoIterator<Item = &'a Claim>, is_recorded: bool) {
        let mut shown = self.lock();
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

    /// Another reader of the whole ledger. It blocks for as long as the disk takes.
    ///
    /// # Errors
    ///
    /// The error of the store.
    pub(super) fn reader(self: &Arc<Self>) -> Result<Reader, StoreError> {
        Ok(Reader {
            connection: Mutex::new(self.store.writer(&[SHAPE])?),
            view: Arc::clone(self),
        })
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

    pub(super) fn unrecorded_claims(&self) -> Vec<Claim> {
        let shown = self.lock();
        let unrecorded = shown.claims.values().filter(|claim| !claim.is_recorded);
        unrecorded.cloned().collect()
    }

    pub(super) fn unreadable_claims(&self) -> &[UnreadableClaim] {
        &self.unreadable
    }

    pub(super) fn orphans(&self) -> Orphans {
        let shown = self.lock();
        Orphans {
            found: shown.orphans.values().flatten().cloned().collect(),
            not_read: shown.not_read.iter().copied().collect(),
        }
    }

    /// Notes that the slots of `points` are to be read, and were not yet.
    pub(super) fn expect_orphans(&self, points: impl IntoIterator<Item = PointId>) {
        self.lock().not_read.extend(points);
    }

    pub(super) fn show_orphans(&self, point: PointId, orphans: Vec<Orphan>) {
        let mut shown = self.lock();
        shown.not_read.remove(&point);
        shown.orphans.insert(point, orphans);
    }

    pub(super) fn storage_error(&self) -> Option<StoreError> {
        self.lock().storage.clone()
    }

    /// The first claim shown that `is_wanted`. It clones that one alone.
    pub(super) fn find(&self, is_wanted: impl Fn(&Claim) -> bool) -> Option<Claim> {
        let shown = self.lock();
        let found = shown.claims.values().find(|claim| is_wanted(claim));
        found.cloned()
    }

    pub(super) fn footprint(&self) -> ClaimsFootprint {
        ClaimsFootprint(Arc::downgrade(&self.shown))
    }

    fn lock(&self) -> MutexGuard<'_, Shown> {
        lock(&self.shown)
    }
}

pub(super) fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    // Every change is one step, so the lists are whole after a panic.
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads the whole ledger for one handle of command authority.
///
/// Its connection is a second one beside the one that changes the ledger, and only reads. So it takes no turn among those
/// that write, and nobody who looks at the ledger waits for a change of it. Those who share a reader wait for each other,
/// and for nobody who has another.
#[derive(Debug)]
pub(super) struct Reader {
    connection: Mutex<Writer>,
    view: Arc<View>,
}

impl Reader {
    /// The claim with `id`. It blocks for as long as the disk takes, unless the claim is open.
    pub(super) fn claim(&self, id: ClaimId) -> Result<Option<Claim>, LedgerError> {
        // A claim leaves this list only once it is on the disk.
        if let Some(claim) = self.view.shown(id) {
            return Ok(Some(claim));
        }
        // Nothing of it is changed in between, so it is whole after a panic.
        let mut connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        connection.read(|moment| find(moment, row::SELECT_BY_ID, &id.to_string()))
    }
}

#[cfg(test)]
mod tests;
