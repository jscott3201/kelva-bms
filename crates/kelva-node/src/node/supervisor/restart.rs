//! What follows when a part has failed: it is started again after a wait, it is parked, or the node stops.
//!
//! A part has failed when it has ended without being asked, when it was given up because it hung, or when a start of it
//! did not succeed. What follows is read from its [specification](ChildSpec) and from nothing else. The restarts count,
//! and not the failures: a part that was started again as often as it may be is parked by its next failure. A start that
//! fails was a restart too.
//!
//! One restart does not count for that: the one after a run that was given up while it was [at the
//! store](kelva_base::supervision::Place). The disk held that run up, and a part that is parked for a slow disk would stay
//! down when the disk is well again. It counts for the wait, which goes on doubling. But when the threads of as many such
//! runs as may hang are there at the same time, the part is parked for them as for any others.
//!
//! A part whose change held the store for too long by [its own doing](kelva_base::store::Trips) has failed as well. The
//! second one inside of the window parks it at once, whichever of its runs the two were in. A change that the disk held up
//! counts for nothing here.
//!
//! All of this is plain values, and the times are those of the looks.

use std::collections::VecDeque;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::supervision::{ChildSpec, RestartRule, WINDOW};

use super::Cause;

/// What follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// The part is started again at this time or later.
    StartAt(MonotonicTime),
    /// The part stays down, because of this.
    Park(Cause),
    /// The part is not started again in place, so the node stops.
    StopTheNode,
}

/// The restarts of a part, as far as they count.
#[derive(Debug, Default)]
pub(super) struct Restarts {
    /// When the last ones were that count for the limit, the oldest first. There are no more than may be in a window.
    times: VecDeque<MonotonicTime>,
    /// When the last one was, for the wait.
    last: Option<MonotonicTime>,
    /// Whether the last failure was the disk's. The restart after it does not count for the limit.
    is_the_disks: bool,
    /// How many there were since the last window without one.
    in_a_row: u32,
    /// When its own changes held the store for too long, the last two times. The older one is first.
    holds: [Option<MonotonicTime>; 2],
}

/// Whether a part may be started while so many of its threads hang.
pub(super) const fn has_room(spec: &ChildSpec, hanging: usize) -> bool {
    hanging < spec.hanging_limit
}

impl Restarts {
    /// Takes in that a run which fails at `now` has held the store for too long so many times. This comes before the
    /// [decision](Self::after_a_failure).
    pub(super) fn has_held_the_store(&mut self, times: u64, now: MonotonicTime) {
        for _ in 0..times.min(2) {
            self.holds = [self.holds[1], Some(now)];
        }
    }

    /// Decides what follows on a failure at `now`. `hanging` is how many threads of the part hang, with the one that was
    /// given up for this failure. `is_the_disks` says that this one hung at the store.
    pub(super) fn after_a_failure(
        &mut self,
        spec: &ChildSpec,
        hanging: usize,
        is_the_disks: bool,
        now: MonotonicTime,
    ) -> Next {
        self.is_the_disks = is_the_disks;
        if spec.restart_rule == RestartRule::Never {
            return Next::StopTheNode;
        }
        if let Some(limit) = spec.restart_limit {
            if self.holds[0].is_some_and(|first| is_within(limit.window, first, now)) {
                return Next::Park(Cause::HeldTheStoreTwice);
            }
            if !has_room(spec, hanging) {
                return Next::Park(Cause::TooManyHang);
            }
            let times = self.times.iter();
            let in_the_window = times
                .filter(|at| is_within(limit.window, **at, now))
                .count();
            if !is_the_disks && in_the_window >= many(limit.restarts) {
                return Next::Park(Cause::TooManyFailures);
            }
        }
        let back_off = spec.back_off;
        let doubled = 2_u32.saturating_pow(self.in_a_row(spec, now));
        let wait = back_off.first.saturating_mul(doubled);
        Next::StartAt(now.saturating_add(wait.min(back_off.longest)))
    }

    /// Counts a restart that begins at `now`.
    pub(super) fn count(&mut self, spec: &ChildSpec, now: MonotonicTime) {
        self.in_a_row = self.in_a_row(spec, now).saturating_add(1);
        self.last = Some(now);
        if self.is_the_disks {
            return;
        }
        self.times.push_back(now);
        let room = spec.restart_limit.map_or(0, |limit| many(limit.restarts));
        while self.times.len() > room {
            self.times.pop_front();
        }
    }

    /// How many there were in a row, when there was one in the window before `now`.
    fn in_a_row(&self, spec: &ChildSpec, now: MonotonicTime) -> u32 {
        let window = spec.restart_limit.map_or(WINDOW, |limit| limit.window);
        if self.last.is_some_and(|last| is_within(window, last, now)) {
            self.in_a_row
        } else {
            0
        }
    }
}

/// Whether `at` is in the window that ends at `now`.
fn is_within(window: Duration, at: MonotonicTime, now: MonotonicTime) -> bool {
    // The clock never goes back. If it did, the restart would count.
    now.checked_duration_since(at).unwrap_or_default() < window
}

fn many(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests;
