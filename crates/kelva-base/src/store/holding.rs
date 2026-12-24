//! Who holds the lock of the store, and for how long.
//!
//! A change of a core part is never ended for the time that it takes, and neither is a commit, because a slow disk is no
//! fault of either. It is told instead: when it is over, and before that when another change is refused for it. The store
//! has no log of its own, so it counts here, and whoever has one compares two answers.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::wait::now;
use super::{Shape, StoreError};

/// A change that holds the lock for longer than this is a [`LongHold`].
const LONG: Duration = Duration::from_secs(2);

/// How long a change may hold the lock at the load that a node is made for (`docs/design/data-and-service-patterns.md`, "One
/// writer per crate, short transactions"). A longer one is [counted](LockTimes::over_the_bound) and not told.
const BOUND: Duration = Duration::from_millis(50);

/// Who keeps the store from the other writers at this moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holder {
    /// The crate whose change has the lock, as its tables name it: `model` for `model_draft`, and `node` when they are of
    /// more than one crate. `None` when the change whose turn it is waits for the lock, which a writer outside of this
    /// process has then.
    pub by: Option<&'static str>,
    /// Since the change has the lock, or has waited for it.
    pub lasts: Duration,
}

/// How long the changes of one crate held the lock, from when they had it until their transaction was over. The last step
/// counts, in which the disk takes the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LockTimes {
    /// The crate, as in [`Holder::by`].
    pub by: &'static str,
    /// How many changes they were, those that were not stored too.
    pub changes: u64,
    /// The mean of their times.
    pub mean: Duration,
    /// The longest of them.
    pub longest: Duration,
    /// How many of them took more than 50 ms, which a change is not to take: a person's command may be waiting.
    pub over_the_bound: u64,
}

/// That the changes of one crate, or writers outside of this process, held the lock for more than two seconds. It is told
/// once until one of them is quick again.
///
/// A change that the [guard](super::ServiceWriter#the-guard) has ended is none: that one is counted there. A disk that is
/// slow to give the lock looks like a writer outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongHold {
    /// Who, as in [`Holder::by`].
    pub by: Option<&'static str>,
    /// How many times it was told since the store was opened.
    pub told: u64,
    /// For how long the lock had been held when it was told last. The change may have gone on after that.
    pub lasted: Duration,
}

/// What is known of the lock.
#[derive(Debug)]
pub(super) struct Holding {
    /// More than this is long.
    pub(super) long: Duration,
    /// The change whose turn it is.
    turn: Option<Turn>,
    times: BTreeMap<&'static str, Times>,
    long_ones: BTreeMap<Option<&'static str>, Long>,
}

#[derive(Debug)]
struct Turn {
    by: &'static str,
    /// Since it has the lock, or has asked for it.
    since: Instant,
    has_lock: bool,
    is_ended_by_the_guard: bool,
}

#[derive(Debug, Default)]
pub(super) struct Times {
    changes: u64,
    all: Duration,
    longest: Duration,
    over_the_bound: u64,
}

impl Times {
    pub(super) fn add(&mut self, lasted: Duration) {
        self.changes += 1;
        self.all += lasted;
        self.longest = self.longest.max(lasted);
        self.over_the_bound += u64::from(lasted > BOUND);
    }

    /// As those of the crate `by`.
    pub(super) fn of(&self, by: &'static str) -> LockTimes {
        // There is at least one, or the crate had no entry.
        let mean = self.all.as_nanos() / u128::from(self.changes.max(1));
        LockTimes {
            by,
            changes: self.changes,
            mean: Duration::from_nanos(u64::try_from(mean).unwrap_or(u64::MAX)),
            longest: self.longest,
            over_the_bound: self.over_the_bound,
        }
    }
}

#[derive(Debug, Default)]
struct Long {
    /// Whether the last one was told and none was quick since.
    is_told: bool,
    told: u64,
    lasted: Duration,
}

impl Default for Holding {
    fn default() -> Self {
        Self {
            long: LONG,
            turn: None,
            times: BTreeMap::new(),
            long_ones: BTreeMap::new(),
        }
    }
}

/// The crate that changes these tables, for all of its parts together. The tables of `kelva-base` are in the changes of
/// every crate, so it has the change only when there are no others. No crate changes those of another one, but
/// `kelva-node` makes them all at its start.
pub(super) fn crate_of(shapes: &[Shape]) -> &'static str {
    const BASE: &str = "base";
    let names = shapes
        .iter()
        .filter_map(|shape| shape.name.split('_').next());
    let mut names = names.filter(|name| *name != BASE);
    let first = names.next().unwrap_or(BASE);
    if names.all(|name| name == first) {
        first
    } else {
        "node"
    }
}

impl Holding {
    /// It is the turn of a change of `by`, which asks for the lock now.
    pub(super) fn begins(&mut self, by: &'static str) {
        self.turn = Some(Turn {
            by,
            since: now(),
            has_lock: false,
            is_ended_by_the_guard: false,
        });
    }

    /// The change has the lock, or none because of this error.
    pub(super) fn has_asked(&mut self, error: Option<&StoreError>) {
        let Some(turn) = &mut self.turn else { return };
        let waited = now().saturating_duration_since(turn.since);
        if error.is_none() {
            turn.has_lock = true;
            turn.since += waited;
        }
        // The disk can take its time over the question too. That says nothing of anybody else.
        if matches!(error, None | Some(StoreError::Busy)) {
            self.tell(None, waited, error.is_none());
        }
    }

    /// The guard has ended the change.
    pub(super) fn is_ended_by_the_guard(&mut self) {
        if let Some(turn) = &mut self.turn {
            turn.is_ended_by_the_guard = true;
        }
    }

    /// The turn is over.
    pub(super) fn ends(&mut self) {
        let Some(turn) = self.turn.take().filter(|turn| turn.has_lock) else {
            return;
        };
        let lasted = now().saturating_duration_since(turn.since);
        self.times.entry(turn.by).or_default().add(lasted);
        if !turn.is_ended_by_the_guard {
            self.tell(Some(turn.by), lasted, true);
        }
    }

    /// Another change was refused because this turn is not over.
    pub(super) fn has_kept_one_out(&mut self) {
        if let Some(Holder { by, lasts }) = self.holder() {
            self.tell(by, lasts, false);
        }
    }

    pub(super) fn holder(&self) -> Option<Holder> {
        self.turn.as_ref().map(|turn| Holder {
            by: turn.has_lock.then_some(turn.by),
            lasts: now().saturating_duration_since(turn.since),
        })
    }

    /// Counts a hold that is long, unless the last one is told and none was quick since.
    fn tell(&mut self, by: Option<&'static str>, lasted: Duration, is_over: bool) {
        let is_long = lasted > self.long;
        let long = self.long_ones.entry(by).or_default();
        if is_long && !long.is_told {
            long.told += 1;
            long.lasted = lasted;
        }
        long.is_told = is_long || (long.is_told && !is_over);
    }

    pub(super) fn long_ones(&self) -> Vec<LongHold> {
        let told = self.long_ones.iter().filter(|(_, long)| long.told > 0);
        told.map(|(by, long)| LongHold {
            by: *by,
            told: long.told,
            lasted: long.lasted,
        })
        .collect()
    }

    pub(super) fn times(&self) -> Vec<LockTimes> {
        self.times.iter().map(|(by, times)| times.of(by)).collect()
    }
}
