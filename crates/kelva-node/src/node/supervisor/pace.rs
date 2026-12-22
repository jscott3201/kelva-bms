//! At most one entry a minute in the journal for a part that keeps changing.
//!
//! The journal keeps every entry for good, and a part that hangs and goes on again and again would fill it. A change that
//! comes within a minute of the last entry of its part is held back. When the minute is over, one entry has the state that
//! holds then, and how many changes were held back. The one that it tells of can be one of them. The log has each.

use std::mem::take;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::supervision::ChildState;

use super::Change;

/// The shortest time between two entries of one part, unless something happens that is never held back. The boot clock
/// counts it, also while the machine sleeps.
const MINUTE: Duration = Duration::from_secs(60);

/// What was held back of the changes of one part.
#[derive(Default)]
pub(super) struct Pace {
    /// The state after the last entry, and when that was.
    last: Option<(ChildState, MonotonicTime)>,
    newest: Option<Change>,
    held_back: u64,
}

impl Pace {
    /// Takes what a look at `now` has found, which can be no change at all. Gives the change that is to have an entry, if
    /// one is due, and how many were held back since the last one. It is among them when it was itself.
    ///
    /// The entry goes on from the state that the last one has, also when that holds again: it is there for the count.
    /// The minute begins with it. Whoever gets it does not say whether the store took it, so a store that refuses every
    /// entry is asked no more often.
    pub(super) fn look(
        &mut self,
        change: Option<Change>,
        now: MonotonicTime,
    ) -> Option<(Change, u64)> {
        let has_passed = |at| now.checked_duration_since(at) >= Some(MINUTE);
        if self.last.is_some_and(|(_, at)| !has_passed(at)) {
            self.held_back += u64::from(change.is_some());
            self.newest = change.or(self.newest);
            return None;
        }
        let newest = change.or(self.newest)?;
        let before = self.last.map_or(newest.before, |(state, _)| state);
        let held_back = self.at_once(newest, now);
        Some((Change { before, ..newest }, held_back))
    }

    /// Takes a change that has its entry now, whenever the last one was. Gives how many before it were held back. The
    /// minute begins with it as well.
    ///
    /// It is for a part that ended without being asked. One that is parked, or that a person stops, is never held back
    /// either, and there is none yet.
    pub(super) fn at_once(&mut self, change: Change, now: MonotonicTime) -> u64 {
        self.last = Some((change.after, now));
        self.newest = None;
        take(&mut self.held_back)
    }

    /// How many changes have no entry yet.
    pub(super) const fn held_back(&self) -> u64 {
        self.held_back
    }
}
