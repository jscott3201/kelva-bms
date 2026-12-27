//! Where in its period an instance runs.
//!
//! A node starts all its instances within a moment. Were each due at once, every rule of 5 minutes would run in
//! the same second, and nothing in the 299 after it. So each instance has an [`Offset`]: a fixed place in its
//! period, at which all its frames are due. Those of one period are spread over it.
//!
//! The offset follows from which rule runs on which equipment, and from nothing else. So an instance keeps its
//! place through a restart of the node, a new revision of its program and a change of its points, and whoever
//! replays its frames can work the place out again.
//!
//! The grid that the offset is a place in is that of the boot clock: its whole periods since the machine started.
//! It is never the calendar's, which a person can set. So a first frame is due up to a period after the start of
//! its instance. The program's own time is zero in that frame, whatever the offset is.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::digest::Digest;
use kelva_base::id::EquipmentId;

use crate::period::Period;

/// How far into each period of the boot clock the frames of one instance are due. It is a whole number of
/// milliseconds and shorter than the period.
///
/// [`Offset::of`] is the only way to one. Nothing in a node can choose it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Offset {
    period: Period,
    millis: u64,
}

impl Offset {
    /// The offset of the instance that runs `rule`, the id of the rule's bundle, on `equipment` once each `period`.
    ///
    /// It is the same in every build and on every machine. Another one would move the instants of every instance
    /// that runs, so how it is worked out does not change.
    #[must_use]
    pub fn of(rule: &str, equipment: EquipmentId, period: Period) -> Self {
        // The id of the equipment comes last and has no line break, so no other pair gives the same text.
        let digest = Digest::of(format!("{rule}\n{equipment}").as_bytes());
        let [a, b, c, d, e, f, g, h, ..] = *digest.as_bytes();
        let number = u64::from_be_bytes([a, b, c, d, e, f, g, h]);
        Self {
            period,
            millis: number % (period.seconds() * 1000),
        }
    }

    /// The offset as a time. It is shorter than the period.
    #[must_use]
    pub const fn as_duration(self) -> Duration {
        Duration::from_millis(self.millis)
    }

    /// The first instant at or after `now`: the first frame of an instance that starts at `now` is due then. It is
    /// less than a period away.
    #[must_use]
    pub fn first_instant(self, now: MonotonicTime) -> MonotonicTime {
        let since_boot = now.since_origin();
        let seconds = self.period.seconds();
        let into_period = Duration::new(since_boot.as_secs() % seconds, since_boot.subsec_nanos());
        let offset = self.as_duration();
        let wait = offset.checked_sub(into_period).unwrap_or_else(|| {
            let left = Duration::from_secs(seconds).saturating_sub(into_period);
            left.saturating_add(offset)
        });
        now.saturating_add(wait)
    }

    /// The offset with which a frame is due at `first`, or in the first whole millisecond after it. For tests that
    /// need their frames at known instants.
    #[cfg(test)]
    pub(crate) fn due_at(first: MonotonicTime, period: Period) -> Self {
        let millis = first.since_origin().as_nanos().div_ceil(1_000_000);
        let millis = u64::try_from(millis).unwrap_or(u64::MAX) % (period.seconds() * 1000);
        Self { period, millis }
    }
}

#[cfg(test)]
mod tests;
