//! What is told of one network or device, and what is still to be stored of it.
//!
//! [The rule](ToldState) goes on whether or not anybody can store what it tells. So this keeps what the rule does not: the row
//! as it is in the store, how many changes no entry has, and what is needed to give the one entry its one time when the store
//! takes changes again.

use std::collections::BTreeMap;

use kelva_base::clock::Moment;
use kelva_base::id::{EntityId, NetworkId, ServiceId};
use kelva_base::journal::{
    Act, Body, Entry, NodeService, NotAppended, Stamp, Stamps, Subject, Who,
};
use kelva_base::store::{ChangeError, Done, Prepared, Step, StoreError};
use kelva_base::told_state::{Change, ToldState};

use super::DAMPING;
use super::entries::{Evidence, HealthChanged, Reason, utc_us};
use super::rows::{Keeps, Row, puts};
use super::words::State;

/// What one look shows of a network or a device.
pub(super) struct Seen<'a, S: State> {
    pub(super) of: S::Of,
    /// `None` when that is not known.
    pub(super) state: Option<S>,
    /// How often the state has changed, as a number that runs on.
    pub(super) changes: u64,
    /// The network that a device is on.
    pub(super) network: Option<NetworkId>,
    pub(super) health: &'a <S::Evidence as Evidence<S>>::Health,
}

/// One network or device.
pub(super) struct Trouble<S: State> {
    of: S::Of,
    rule: ToldState<S>,
    /// The row as it is in the store, as far as this knows. `None` when there is none, and then it was told to be well.
    row: Option<Row<S>>,
    /// The last try to store something, when nobody knows what became of it. Whoever has this asks for the rows before they try
    /// anything newer.
    lost: Option<Lost<S>>,
    /// How many changes were told of by the rule and are in no entry.
    untold: u64,
    /// What the rule tells now, unless that is what this began with.
    newest: Option<Newest<S>>,
    /// Each state that was told and is over, with the time from which on it last was.
    over: BTreeMap<S, Moment>,
}

/// A try that had no answer.
struct Lost<S> {
    /// What it was to put into the row. The best state takes the row away.
    wanted: S,
    /// How many changes its entry has.
    changes: u64,
}

/// What the rule told last, with everything that the entry has of the look at which it did. The store may take that entry much
/// later.
struct Newest<S: State> {
    at: Moment,
    /// The one time that the rule gave it.
    since: Moment,
    stamp: Stamp,
    reason: Option<Reason>,
    network: Option<NetworkId>,
    evidence: S::Evidence,
}

/// What came of a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tried {
    /// What is told is in the store.
    InOrder,
    /// Nothing was stored, because the row is another one than it was left.
    ChangedByHand,
}

/// A network or a device, for whoever stores what is told of it.
pub(super) trait Tells {
    fn of(&self) -> EntityId;

    /// Stores what is told now and is not in the store, with its entry, as one change. `at` is the time of this look. Not while
    /// the last try [is lost](Trouble::is_lost).
    ///
    /// # Errors
    ///
    /// Why the store did not take it. The next look tries again.
    fn tell(
        &mut self,
        store: &mut dyn Keeps,
        by: ServiceId,
        at: Moment,
    ) -> Result<Tried, ChangeError<NotAppended>>;
}

impl<S: State> Trouble<S> {
    /// One that was told to be as its row says. `count` is how many changes there were before that are not to be told.
    pub(super) fn new(of: S::Of, row: Option<Row<S>>, count: u64) -> Self {
        Self {
            of,
            rule: ToldState::new(DAMPING, row.map_or(S::BEST, |row| row.state), count),
            row,
            lost: None,
            untold: 0,
            newest: None,
            over: BTreeMap::new(),
        }
    }

    /// Takes a look at `at`.
    pub(super) fn sees(&mut self, at: Moment, seen: &Seen<'_, S>, stamps: &Stamps) {
        if let Some(change) = self.rule.look(at, seen.state, seen.changes) {
            let newest = Newest {
                at,
                since: change.since,
                stamp: stamps.now(),
                reason: None,
                network: seen.network,
                evidence: S::Evidence::of(seen.health),
            };
            self.is_told(change, newest);
        }
    }

    /// Ends it at `at`, because the site has it no longer. Nobody knows its network or its health any more.
    pub(super) fn is_gone(&mut self, at: Moment, stamps: &Stamps) {
        if let Some(change) = self.rule.end(at) {
            let newest = Newest {
                at,
                since: change.since,
                stamp: stamps.now(),
                reason: Some(Reason::NoLongerInTheSite),
                network: None,
                evidence: S::Evidence::default(),
            };
            self.is_told(change, newest);
        }
    }

    /// Whether the store does not have what is told, as far as this knows.
    pub(super) fn is_open(&self) -> bool {
        self.lost.is_some() || self.rule.told() != self.stored()
    }

    /// Whether nobody knows what became of the last try.
    pub(super) const fn is_lost(&self) -> bool {
        self.lost.is_some()
    }

    /// Begins as a new one when it has a row, because nobody can read that any more. `count` is as for [`new`](Self::new). It
    /// does so once, however long the store keeps what is there.
    pub(super) fn loses_its_row(&mut self, count: u64) {
        if self.row.is_some() {
            *self = Self::new(self.of, None, count);
        }
    }

    /// Takes the row that is there now, which says what became of a try that had no answer. False when it is neither the one
    /// before that try nor the one after it, or when there was no such try and it is not the one that this knows: then somebody
    /// else has changed it.
    ///
    /// The row that the try wanted counts also when something else is told by now, and when that is the state from before the
    /// try. Otherwise the journal would say for good what is not so.
    #[must_use]
    pub(super) fn settles(&mut self, found: Option<Row<S>>) -> bool {
        let lost = self.lost.take();
        if found == self.row {
            return true;
        }
        let Some(lost) = lost else { return false };
        let is_stored = match found {
            None => lost.wanted == S::BEST,
            // The entry of the try has a number of its own.
            Some(found) => {
                let is_new = self.row.is_none_or(|row| row.entry != found.entry);
                is_new && found.state == lost.wanted
            }
        };
        if is_stored {
            self.row = found;
            self.untold = self.untold.saturating_sub(lost.changes);
        }
        is_stored
    }

    /// The state that the newest entry has.
    fn stored(&self) -> S {
        self.row.map_or(S::BEST, |row| row.state)
    }

    fn is_told(&mut self, change: Change<S>, newest: Newest<S>) {
        self.untold = self.untold.saturating_add(change.changes);
        self.over.insert(change.before, change.since);
        self.newest = Some(newest);
    }

    /// The one time of an entry from the state `before` to what is told now. For a worse state it is that of the last change
    /// that was told. For a better one it is that of the first one to something better than `before`, since that was last told
    /// or something as bad.
    fn since(&self, before: S) -> Option<Moment> {
        if self.rule.told() > before {
            return self.newest.as_ref().map(|newest| newest.since);
        }
        let as_bad = self.over.range(before..).map(|(_, since)| *since);
        as_bad.max_by_key(|since| since.monotonic())
    }
}

impl<S: State> Tells for Trouble<S>
where
    HealthChanged<S>: Body,
{
    fn of(&self) -> EntityId {
        self.of.into()
    }

    fn tell(
        &mut self,
        store: &mut dyn Keeps,
        by: ServiceId,
        at: Moment,
    ) -> Result<Tried, ChangeError<NotAppended>> {
        let (before, after) = (self.stored(), self.rule.told());
        let (Some(newest), Some(since)) = (&self.newest, self.since(before)) else {
            return Ok(Tried::InOrder);
        };
        if before == after {
            return Ok(Tried::InOrder);
        }
        let entry = Entry::of(Act {
            stamp: newest.stamp.clone(),
            source: None,
            operation: None,
            actor: {
                let service = NodeService::HealthEvents;
                Who::Service { service, id: by }.into()
            },
            subject: Subject::of(self.of),
            others: newest.network.map(Subject::of).into_iter().collect(),
            outcome: None,
            body: HealthChanged {
                before,
                after,
                since_utc_us: utc_us(since),
                changes: self.untold,
                reason: newest.reason,
                evidence: newest.evidence.about(before, after),
            },
        });
        // It always fits.
        let not_stored = |error: StoreError| ChangeError::NotStored(error.into());
        let entry = entry.map_err(|_| not_stored(StoreError::TooMuch))?;
        let is_late = newest.at != at;
        let appends = if is_late {
            Step::AppendLate
        } else {
            Step::Append
        };
        let change = Prepared::of(Some(puts(self.of, self.row, after)), vec![appends(entry)]);
        match store.change(&change.map_err(not_stored)?) {
            Ok(Done::Stored(entry)) => {
                // The last step is the entry, so there is a number. Without one the next change would not find its row, and
                // everything would begin anew from the rows.
                let entry = entry.unwrap_or_default().cast_signed();
                let row = Row {
                    state: after,
                    entry,
                };
                self.row = (after > S::BEST).then_some(row);
                self.untold = 0;
                Ok(Tried::InOrder)
            }
            Ok(Done::AlreadyThere) => Ok(Tried::ChangedByHand),
            Err(error) => {
                if matches!(error, ChangeError::NotKnown(_)) {
                    let (wanted, changes) = (after, self.untold);
                    self.lost = Some(Lost { wanted, changes });
                }
                Err(error)
            }
        }
    }
}
