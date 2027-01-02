//! Who reads the store, and for how long.
//!
//! While somebody reads, the log cannot begin anew, and it grows with every change. Nobody ends a reading for that: it is
//! told when it is long. The store has no log of its own, so it counts here, and whoever has one compares two answers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::OPEN;
use super::files::{FileNumber, Files};
use super::wait::now;

/// A read transaction that is open for longer than this is a long one.
pub(super) const LONG: Duration = Duration::from_secs(5);

/// How many long ones that are over the store still names.
pub(super) const KEPT: usize = 32;

/// One read transaction of this process, from before it began until it was over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadTime {
    /// Its number. One that began later has a higher one, and no two of an open store have the same.
    pub number: u64,
    /// The crate that opened the reader, without `kelva-`. For a [`Writer`](super::Writer) it is as in
    /// [`Holder::by`](super::Holder::by).
    pub by: &'static str,
    /// How long it has lasted so far, and how long it did when it is over.
    pub lasts: Duration,
}

/// The read transactions of a store that somebody may want to hear of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadTimes {
    /// Of those that are open the one that began first, however short it is.
    pub oldest: Option<ReadTime>,
    /// Those that lasted longer than five seconds: first the last 32 that are over, in the order in which they ended, and then
    /// those that are open. Each keeps its number when it ends, so whoever has told all of one answer tells of the next only
    /// what has a number that is new. Readers [for long](super::open_to_read_for_long) are not among them.
    pub long: Vec<ReadTime>,
}

/// The list of the read transactions of one open store.
///
/// The store has it, and each reader that was opened while the store was open. None of them keeps the store open.
#[derive(Debug)]
pub(super) struct Reads {
    /// Those of the store, by which a reader finds its list.
    files: Arc<Files>,
    known: Mutex<Known>,
}

#[derive(Debug)]
struct Known {
    /// More than this is long.
    long: Duration,
    /// The number of the one that began last.
    last: u64,
    /// In the order in which they began.
    open: Vec<Open>,
    /// The long ones that are over, in the order in which they ended.
    over: VecDeque<ReadTime>,
}

#[derive(Debug)]
struct Open {
    number: u64,
    by: &'static str,
    since: Instant,
    /// Whether it is told when it is long.
    is_told: bool,
}

impl Open {
    /// As it is now, if it is to be told.
    fn if_long(&self, long: Duration) -> Option<ReadTime> {
        let time = self.time();
        (self.is_told && time.lasts > long).then_some(time)
    }

    fn time(&self) -> ReadTime {
        ReadTime {
            number: self.number,
            by: self.by,
            lasts: now().saturating_duration_since(self.since),
        }
    }
}

impl Reads {
    pub(super) fn of(files: &Arc<Files>) -> Arc<Self> {
        let known = Known {
            long: LONG,
            last: 0,
            open: Vec::new(),
            over: VecDeque::new(),
        };
        Arc::new(Self {
            files: Arc::clone(files),
            known: Mutex::new(known),
        })
    }

    /// That of the store which this process has open in the file with this number. `None` when it has none, or when that one
    /// has begun to close: a reader can outlast its store, and keeps the list of it.
    ///
    /// A path does not say it: another file can be there by now than the one that the store has open. No other file gets the
    /// number of that one before the store has closed.
    pub(super) fn of_file(number: FileNumber) -> Option<Arc<Self>> {
        let open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        // The store itself is not held for this, also not for a moment. Its last handle could go meanwhile, and it would
        // close here.
        let open = open.iter().filter(|(store, _)| store.strong_count() > 0);
        let mut lists = open.filter_map(|(_, reads)| reads.upgrade());
        lists.find(|reads| reads.files.number_of_database() == number)
    }

    /// Lists a read transaction of `by` that begins now, until what this gives is dropped.
    pub(super) fn begins(&self, by: &'static str, is_told: bool) -> Listed<'_> {
        let mut known = self.known();
        known.last += 1;
        let number = known.last;
        // The time is taken under the lock, so that the numbers are in the order of the times.
        known.open.push(Open {
            number,
            by,
            since: now(),
            is_told,
        });
        let reads = self;
        Listed { reads, number }
    }

    pub(super) fn times(&self) -> ReadTimes {
        let known = self.known();
        let open = known.open.iter();
        let long = open.filter_map(|read| read.if_long(known.long));
        ReadTimes {
            oldest: known.open.first().map(Open::time),
            long: known.over.iter().copied().chain(long).collect(),
        }
    }

    /// From now on a read transaction is long when it is open for longer than this.
    #[cfg(any(test, feature = "fault-injection"))]
    pub(super) fn long_is(&self, long: Duration) {
        self.known().long = long;
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// That a read transaction is in the list. Whoever has this drops it after the transaction, also in a panic.
#[derive(Debug)]
pub(super) struct Listed<'a> {
    reads: &'a Reads,
    number: u64,
}

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        let mut known = self.reads.known();
        let place = known.open.iter().position(|it| it.number == self.number);
        let Some(read) = place.map(|place| known.open.remove(place)) else {
            return;
        };
        if let Some(time) = read.if_long(known.long) {
            known.over.push_back(time);
            if known.over.len() > KEPT {
                known.over.pop_front();
            }
        }
    }
}
