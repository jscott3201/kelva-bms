//! Whether a fault rule goes on from its stored state when the node is back, or starts fresh.
//!
//! A rule that starts fresh waits for its delays to run again. One that goes on from the state of its last frame does not,
//! and that is right only when it missed nothing in between. A state that is wrongly taken gives a false alarm or hides a
//! true one. So in any doubt the rule starts fresh.
//!
//! `decide` is the one place that says which. It reads no clock and no store, so the same question always has the same
//! answer. Nothing in the node asks it yet: every rule starts fresh (AIO-685).
//!
//! # The order of the checks
//!
//! The first one that fails counts, and gives the [code](Decision::code) of the start:
//!
//! 1. The [class](RestartClass) of the rule. One that counts events never goes on, and a daily one does not yet.
//! 2. The snapshot, whose own checks are in [`snapshot`](crate::snapshot).
//! 3. The [gap](crate::gap). When no clock can measure it, or time may have been lost in it, it is unknown.
//! 4. The length of the gap, as below.
//!
//! The engine has the last word when it takes the state, and a [refusal](Refusal::RefusedByEngine) then is a decision too.
//!
//! # How long a gap may be
//!
//! The first frame after a restore counts as one period. So the gap is at most a period and a quarter, which is as late as
//! the next frame may come and still be on time. And it is at most the [silence](LastFrame::silence_left) that the inputs
//! had left: two readings of an input that are further apart than its age limit would have started the rule fresh while it
//! ran.
//!
//! # An instant that comes too soon
//!
//! It must not be much less than a period either. After a reboot the boot clock begins again, and the instants of the rule
//! lie elsewhere. A rule that runs every 300 s can then be due 40 s after its last frame, and would count 300 s for them. So
//! an instant that comes less than three quarters of a period after the last accepted frame is left out, and the gap runs
//! to the first later one. When that one comes too late, the rule starts fresh, and does so at the first of all.
//!
//! The instant counts here, and not the moment at which a frame runs that is late for it: the frame after it is due a
//! period after the instant.
//!
//! # It is asked more than once
//!
//! The first time is before there is an engine, for the first instant that comes. The answer is only an offer then. An input
//! can be late, and the state waits for it. So the question is asked again in each frame until one is accepted, with the
//! clocks as that frame reads them after it copied its inputs.
//!
//! An offer holds only for as long as each look repeats it. But a no stands: the state is gone then, and no later look brings
//! it back. A clock that was ahead shows that time may have been lost, and somebody can set it back before the next look,
//! which then finds nothing.
//!
//! One answer is neither. After a reboot the node is often up before the time service has set the clock. That the clock is
//! not trusted yet leaves the question open until the first frame that has every input. That frame decides, because a rule
//! never waits for the clock.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md` (AIO-7), "State snapshot and restart" and "Gaps".

use std::time::Duration;

use kelva_base::clock::trust::Reading;
use kelva_base::clock::{BootId, MonotonicTime};

use crate::gap::{Gap, LostTime, WhyUnknown};
use crate::period::Period;
use crate::rule::RestartClass;
use crate::snapshot::{LastFrame, Refusal};

/// What a start does with a fault rule, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "a rule goes on from its state only when this says so"]
pub enum Decision {
    /// It goes on from the state of its last frame.
    Restored {
        /// The time from its last accepted frame to the next one.
        gap: Duration,
        /// The instant of that next frame, on the boot clock. When it is a later one than was asked about, that one
        /// [comes too soon](self#an-instant-that-comes-too-soon) and has no frame. It can be in the past when somebody asks
        /// late: that frame runs at once then, and `gap` ends now.
        at: MonotonicTime,
    },
    /// It starts fresh, because every rule of its class does.
    ClassStartsFresh,
    /// It starts fresh, because there is no snapshot that it could go on from.
    Refused(Refusal),
    /// It starts fresh, because nobody can tell how long the gap is.
    GapUnknown(WhyUnknown),
    /// It starts fresh, because the gap is this long, and a reading may have been missed in it.
    GapTooLong(Duration),
}

impl Decision {
    /// Its one spelling, for the entries of the journal, which stay for good.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Restored { .. } => "restored",
            Self::ClassStartsFresh => "class_starts_fresh",
            Self::Refused(why) => why.code(),
            Self::GapUnknown(_) => "gap_unknown",
            Self::GapTooLong(_) => "gap_too_long",
        }
    }

    /// The length of the gap, when it was measured and held against the limit.
    #[must_use]
    pub const fn gap(&self) -> Option<Duration> {
        match self {
            Self::Restored { gap, .. } | Self::GapTooLong(gap) => Some(*gap),
            Self::ClassStartsFresh | Self::Refused(_) | Self::GapUnknown(_) => None,
        }
    }

    /// Whether the state is gone once a look has said this, [whatever a later one would say](self#it-is-asked-more-than-once).
    /// This is the one place that says which unknown gaps leave the question open.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "an instance asks this with the next part of AIO-685"
        )
    )]
    pub(crate) const fn drops_the_state(&self) -> bool {
        match self {
            Self::Restored { .. } => false,
            Self::ClassStartsFresh | Self::Refused(_) | Self::GapTooLong(_) => true,
            Self::GapUnknown(why) => match why {
                // Nothing that a clock says later makes up for these.
                WhyUnknown::TimeMayBeLost
                | WhyUnknown::BootClockReadsEarlier
                | WhyUnknown::ClockReadsEarlier
                | WhyUnknown::ClockNotTrustedThen
                | WhyUnknown::ClockNeverTrusted => true,
                WhyUnknown::ClockNotTrustedNow => false,
            },
        }
    }
}

/// What a start has decided, as the [first run that it has](crate::frame::Run::decided) carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decided {
    /// See [`Decision::code`].
    pub code: &'static str,
    /// See [`Decision::gap`].
    pub gap: Option<Duration>,
}

impl From<&Decision> for Decided {
    fn from(decision: &Decision) -> Self {
        Self {
            code: decision.code(),
            gap: decision.gap(),
        }
    }
}

/// The frame that would go on from the last one, and what the clocks say when somebody asks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NextFrame<'a> {
    /// The time from one frame of the rule to the next.
    pub(crate) period: Period,
    /// The instant that it is for: the first that comes, or in a frame the one that this frame runs for.
    pub(crate) due: MonotonicTime,
    /// The run of the boot clock that `due` and `now` belong to.
    pub(crate) boot: &'a BootId,
    /// It is read for this question alone. A frame takes the reading from after it has copied its inputs.
    pub(crate) now: Reading,
    /// What was lost since the last accepted frame, as far as anybody has told.
    pub(crate) lost: LostTime,
}

/// Whether a rule of this class goes on in `next` from the snapshot that was found for it.
///
/// `found` is the last frame of that snapshot, or why there is none. For a class that
/// [never goes on](RestartClass::may_go_on) it does not matter what it is.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "an instance asks this with the next part of AIO-685"
    )
)]
pub(crate) fn decide(
    class: RestartClass,
    found: Result<&LastFrame, Refusal>,
    next: &NextFrame<'_>,
) -> Decision {
    if !class.may_go_on() {
        return Decision::ClassStartsFresh;
    }
    let LastFrame { mark, silence_left } = match found {
        Ok(last) => last,
        Err(why) => return Decision::Refused(why),
    };
    let NextFrame { due, now, .. } = *next;
    let to_the_first = match mark.certain_gap_until(due, next.boot, now, next.lost) {
        Gap::Known(gap) => gap,
        Gap::Unknown(why) => return Decision::GapUnknown(why),
    };

    let period = Duration::from_secs(next.period.seconds());
    let quarter = period / 4;
    let now = now.moment.monotonic();
    // A gap to a late frame ends when it runs, so its instant was so much earlier.
    let late_by = now.checked_duration_since(due).unwrap_or_default();
    let too_soon_by = { (period - quarter).saturating_add(late_by) }.saturating_sub(to_the_first);
    let left_out = too_soon_by.as_nanos().div_ceil(period.as_nanos());
    let left_out = u32::try_from(left_out).unwrap_or(u32::MAX);
    let at = due.saturating_add(period.saturating_mul(left_out));
    let still_to_wait = at.checked_duration_since(due.max(now)).unwrap_or_default();
    let gap = to_the_first.saturating_add(still_to_wait);

    let longest = period + quarter;
    if gap > silence_left.map_or(longest, |left| left.min(longest)) {
        return Decision::GapTooLong(gap);
    }
    Decision::Restored { gap, at }
}

#[cfg(test)]
mod tests;
