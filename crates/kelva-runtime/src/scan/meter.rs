//! What a scan thread counts.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use super::overruns::{Overran, both};
use crate::period::Period;

/// The counters of one scan thread, from its start on, and what it has to tell of its overruns.
///
/// A copy reads the same counters. A reading never waits and never holds up the thread, and it stays
/// possible when the thread is gone. The counters are read one after another, so two of them can be a
/// frame apart.
#[derive(Clone, Debug, Default)]
pub struct ThreadMeter(Arc<Counts>);

#[derive(Debug, Default)]
struct Counts {
    overruns: AtomicU64,
    starts: [AtomicU64; ThreadMeter::BOUNDS.len() + 1],
    /// What nobody has taken yet. Whoever holds the lock copies it and lets go.
    overran: Mutex<Option<Overran>>,
}

impl ThreadMeter {
    /// How late a frame starts is counted by its share of the period. These are the upper bounds of the
    /// shares, in per cent, and each belongs to its share: a frame that is late by exactly a quarter of
    /// its period is one of at most 25 %, as it is for the engine.
    pub const BOUNDS: [u32; 5] = [1, 5, 10, 25, 50];

    /// How many instants were lost while the thread was at work: its [overruns](crate::scan#an-overrun).
    #[must_use]
    pub fn overruns(&self) -> u64 {
        self.0.overruns.load(Ordering::Relaxed)
    }

    /// How many frames started this late, as [`Frame::late_by`](crate::frame::Frame::late_by) tells it:
    /// one count for each of the [`BOUNDS`](Self::BOUNDS), of the frames within it that are over the bound
    /// before, and at the end those over the last. A frame that was skipped never started.
    #[must_use]
    pub fn starts(&self) -> [u64; Self::BOUNDS.len() + 1] {
        self.0
            .starts
            .each_ref()
            .map(|it| it.load(Ordering::Relaxed))
    }

    /// Takes what the thread has told of its [runs of overruns](crate::scan#an-overrun) since it was taken last. `None`
    /// also when the thread is just telling: then it is there the next time. The frames in all that was taken and in
    /// the run that is still open are the [`overruns`](Self::overruns).
    #[must_use]
    pub fn take_overran(&self) -> Option<Overran> {
        self.if_free()?.take()
    }

    /// Leaves this for whoever takes it. Gives false when somebody is just taking.
    pub(super) fn leave(&self, overran: Overran) -> bool {
        let Some(mut left) = self.if_free() else {
            return false;
        };
        *left = both(Some(overran), *left);
        true
    }

    /// The same for a thread that has no other frame. It waits while somebody takes, which is no longer than a copy.
    pub(super) fn leave_at_the_end(&self, overran: Overran) {
        let left = self.0.overran.lock();
        let mut left = left.unwrap_or_else(PoisonError::into_inner);
        *left = both(Some(overran), *left);
    }

    fn if_free(&self) -> Option<MutexGuard<'_, Option<Overran>>> {
        match self.0.overran.try_lock() {
            Ok(free) => Some(free),
            Err(TryLockError::Poisoned(free)) => Some(free.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    pub(super) fn count_start(&self, late_by: Duration, period: Period) {
        // In hundredths of a nanosecond, so that nothing is rounded.
        let late_by = late_by.as_nanos().saturating_mul(100);
        let period = Duration::from_secs(period.seconds()).as_nanos();
        let within = |bound: &&u32| late_by <= period.saturating_mul(u128::from(**bound));
        let bounds = Self::BOUNDS.iter();
        let over = bounds.take_while(|bound| !within(bound)).count();
        self.0.starts[over].fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn count_overruns(&self, lost: u64) {
        self.0.overruns.fetch_add(lost, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
