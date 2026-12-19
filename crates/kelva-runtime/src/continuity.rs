//! Whether a frame follows the one before it, with nothing lost between them.
//!
//! A program that measures how long something lasts takes the time between two frames as one step. When
//! a frame was missed, nobody knows what happened in that step, and a delay would count it all the same.
//! So each run of a program has a tracker beside it that gives a [`Verdict`] before each frame, and the
//! [instance](crate::instance) does not go on from a verdict that is not continuous.
//!
//! The engine will ship a crate for this. [`Cadence`], [`FrameContinuity`], [`Break`] and [`Verdict`]
//! have the names and the meaning they have in its design note, and the runtime uses the tracker through
//! the trait only, so that the crate can take its place when the engine pin moves (AIO-195).

use std::time::Duration;

use crate::period::Period;

/// The grid on which frames are due: instant `k` is `k` periods after an origin.
///
/// It counts from the origin, and whoever uses it keeps the origin. Times are the monotonic clock's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cadence(Period);

impl Cadence {
    /// The grid of this period.
    #[must_use]
    pub const fn new(period: Period) -> Self {
        Self(period)
    }

    /// How long after the origin instant `index` is. It is one multiplication, so that no error adds up
    /// from frame to frame. Past what the type can hold it is the longest time that it can.
    #[must_use]
    pub const fn instant(self, index: u64) -> Duration {
        Duration::from_secs(self.0.seconds().saturating_mul(index))
    }

    /// The last instant that had come at `since_origin`: its index, and how long ago it was. That is
    /// always less than a period.
    #[must_use]
    pub const fn locate(self, since_origin: Duration) -> (u64, Duration) {
        let index = since_origin.as_secs() / self.0.seconds();
        (index, since_origin.saturating_sub(self.instant(index)))
    }

    /// How late a frame may be and still count as the observation of its instant: a quarter of the
    /// period.
    #[must_use]
    pub const fn tolerance(self) -> Duration {
        Duration::from_millis(self.0.seconds() * 250)
    }

    /// Whether a frame that is `late_by` counts as the observation of its instant.
    #[must_use]
    pub fn is_on_time(self, late_by: Duration) -> bool {
        late_by <= self.tolerance()
    }

    /// The time, from the origin, of a frame of instant `index`: the instant itself when the frame is on
    /// time, and the time at which it really ran when it is later than the tolerance.
    #[must_use]
    pub fn stamp(self, index: u64, late_by: Duration) -> Duration {
        let instant = self.instant(index);
        if self.is_on_time(late_by) {
            instant
        } else {
            instant.saturating_add(late_by)
        }
    }
}

/// The continuity of the frames of one run of a program.
///
/// Make a new one for every fresh engine. It is never saved: what it knows ends with the run.
pub trait FrameContinuity {
    /// A tracker for an engine that has run no frame, whose frames are due on `cadence`.
    fn new(cadence: Cadence) -> Self
    where
        Self: Sized;

    /// Tells of a loss that the times of the frames do not show. Every verdict from now on is not
    /// continuous, until a frame is accepted.
    fn report(&mut self, cause: Break);

    /// The verdict for the frame of instant `index`, taken `late_by` after it was due and before it
    /// runs.
    fn verdict(&self, index: u64, late_by: Duration) -> Verdict;

    /// The engine accepted the frame of instant `index`, and the frame was on time. Do not call it for a
    /// frame that was refused or that was too late: the instant then stays missed.
    fn accept(&mut self, index: u64);
}

/// A loss that only the host can see. Nothing in the node reports one yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Break {
    /// The clock that the frames are due on lost time, as when the machine under the node was paused
    /// (AIO-405).
    ClockStep,
}

/// What a tracker says of a frame before it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Whether nothing was lost since the frame before this one. A run's first frame is continuous when it
    /// is that of instant 0: nothing was there to be lost.
    pub continuous: bool,
    /// Why.
    pub reason: Reason,
}

/// Why a verdict is as it is. When several apply, the first counts, in the order here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// Nothing was lost.
    Continuous,
    /// The host reported this loss.
    Pending(Break),
    /// At least one instant since the last accepted frame has no accepted frame.
    Missed,
    /// The frame is later than the tolerance, so that it is no observation of its instant.
    Unplaced,
}

/// The node's own tracker, until the engine ships one.
#[derive(Clone, Copy, Debug)]
pub struct CadenceTracker {
    cadence: Cadence,
    last_accepted: Option<u64>,
    pending: Option<Break>,
}

impl FrameContinuity for CadenceTracker {
    fn new(cadence: Cadence) -> Self {
        Self {
            cadence,
            last_accepted: None,
            pending: None,
        }
    }

    fn report(&mut self, cause: Break) {
        self.pending = Some(cause);
    }

    fn verdict(&self, index: u64, late_by: Duration) -> Verdict {
        let expected = match self.last_accepted {
            None => Some(0),
            Some(last) => last.checked_add(1),
        };
        let reason = if let Some(cause) = self.pending {
            Reason::Pending(cause)
        } else if expected != Some(index) {
            Reason::Missed
        } else if !self.cadence.is_on_time(late_by) {
            Reason::Unplaced
        } else {
            Reason::Continuous
        };
        Verdict {
            continuous: reason == Reason::Continuous,
            reason,
        }
    }

    fn accept(&mut self, index: u64) {
        self.last_accepted = Some(index);
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON_TIME: Duration = Duration::ZERO;
    const QUARTER: Duration = Duration::from_millis(1250);

    fn cadence() -> Cadence {
        Cadence::new(Period::for_fault_rule(5.0).expect("5 s is a period"))
    }

    /// A tracker that has accepted the frames up to this one.
    fn ran_to(index: u64) -> CadenceTracker {
        let mut tracker = CadenceTracker::new(cadence());
        tracker.accept(index);
        tracker
    }

    #[test]
    fn an_instant_is_a_multiple_of_the_period_however_far_on_it_is() {
        let a_century = 100 * 365 * 24 * 3600 / 5;
        for index in [0, 1, 2, 720, a_century] {
            let instant = cadence().instant(index);
            assert_eq!(instant, Duration::from_secs(index * 5));
            assert_eq!(cadence().locate(instant), (index, Duration::ZERO));
            let just_before_the_next = Duration::from_secs(5) - Duration::from_nanos(1);
            assert_eq!(
                cadence().locate(instant + just_before_the_next),
                (index, just_before_the_next)
            );
        }
        // Past the end of the type there is an answer too, and no panic.
        let (index, late_by) = cadence().locate(Duration::MAX);
        assert!(late_by < Duration::from_secs(5) && index == u64::MAX / 5);
        assert_eq!(cadence().instant(u64::MAX), Duration::from_secs(u64::MAX));
    }

    #[test]
    fn the_next_instant_is_continuous_up_to_a_quarter_of_the_period_late() {
        assert_eq!(cadence().tolerance(), QUARTER);
        let verdict = |late_by| ran_to(7).verdict(8, late_by).reason;
        assert_eq!(verdict(ON_TIME), Reason::Continuous);
        assert_eq!(verdict(QUARTER), Reason::Continuous);
        assert_eq!(verdict(QUARTER + Duration::from_nanos(1)), Reason::Unplaced);
    }

    #[test]
    fn a_frame_on_time_is_stamped_with_its_instant_and_a_later_one_with_its_own_time() {
        let stamp = |late_by| cadence().stamp(3, late_by);
        assert_eq!(stamp(ON_TIME), Duration::from_secs(15));
        assert_eq!(stamp(QUARTER), Duration::from_secs(15));
        let later = QUARTER + Duration::from_nanos(1);
        assert_eq!(stamp(later), Duration::from_secs(15) + later);
    }

    #[test]
    fn any_other_instant_than_the_next_is_not_continuous() {
        for index in [0, 6, 7, 9, 10, u64::MAX] {
            let verdict = ran_to(7).verdict(index, ON_TIME);
            assert_eq!(verdict.reason, Reason::Missed, "{index}");
            assert!(!verdict.continuous);
        }
        // No instant follows the last one that there is.
        assert!(!ran_to(u64::MAX).verdict(0, ON_TIME).continuous);
    }

    #[test]
    fn a_first_frame_is_continuous_at_instant_0_only() {
        let tracker = CadenceTracker::new(cadence());
        assert!(tracker.verdict(0, ON_TIME).continuous);
        assert_eq!(tracker.verdict(1, ON_TIME).reason, Reason::Missed);
        let late = QUARTER + Duration::from_nanos(1);
        assert_eq!(tracker.verdict(0, late).reason, Reason::Unplaced);
    }

    #[test]
    fn a_frame_that_is_not_accepted_breaks_the_next_verdict() {
        let mut tracker = ran_to(7);
        assert!(tracker.verdict(8, ON_TIME).continuous);
        // The engine refused frame 8.
        assert_eq!(tracker.verdict(9, ON_TIME).reason, Reason::Missed);
        tracker.accept(9);
        assert!(tracker.verdict(10, ON_TIME).continuous);
    }

    #[test]
    fn a_reported_loss_breaks_every_verdict_until_a_frame_is_accepted() {
        let mut tracker = ran_to(7);
        tracker.report(Break::ClockStep);
        for index in [8, 9] {
            assert_eq!(
                tracker.verdict(index, ON_TIME).reason,
                Reason::Pending(Break::ClockStep)
            );
        }
        tracker.accept(9);
        assert!(tracker.verdict(10, ON_TIME).continuous);
    }
}
