//! What a scan thread counts.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::period::Period;

/// The counters of one scan thread, from its start on.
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
