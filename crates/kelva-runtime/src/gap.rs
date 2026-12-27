//! How long an instance was away: from the last frame that its engine accepted to the one that it would run next.
//!
//! The state of a program is worth something for a short time only. Whoever wants to go on from a saved one asks here
//! first how long the gap is. This module measures it. How long is too long is not said here, and nothing is saved or
//! restored.
//!
//! A [`Mark`] says when the last accepted frame was: by the boot clock and in which run of it, by the time of day, and
//! whether that was trusted. [`Mark::gap_until`] measures from there to the next frame. It gives a [`Gap`], which is a
//! time or unknown. After an unknown gap an instance starts fresh.
//!
//! # Which clock measures
//!
//! | The mark is from | What measures | Unknown when |
//! | --- | --- | --- |
//! | this run of the boot clock | the boot clock, whatever the time of day says | it reads earlier than at the mark |
//! | another one | the time of day | it was not trusted at both ends, or it reads earlier than at the mark |
//!
//! The boot clock counts on while the system is suspended, and nobody can set it. It does not see a pause of the whole
//! machine by its hypervisor. So a confirmed [loss](LostTime) is added to what it measures. It is not added to what the
//! time of day measures, which has the pause in it already.
//!
//! # A loss that nobody has told of
//!
//! Whoever goes on only when no reading was missed cannot do with a gap that may be too short. For a fault rule there is
//! [`Mark::certain_gap_until`]. In the same run of the boot clock it holds both clocks of the mark against both of now.
//! When the time of day went ahead of the other by more than 2 s, that can be a pause or somebody who set the clock, and
//! nobody can tell. The gap is then unknown. This finds a step between two processes too, of which no report tells the
//! second. It asks for no trust: a step counts whether the clock is trusted or not.
//!
//! # A clock that is behind
//!
//! A machine without a time server takes the time from its clock chip when it starts, and that can have fallen behind
//! while the machine was off. When it reads earlier than at the mark it measures nothing, however well it is trusted.
//! That is asked of the reading at the moment of the check, before the time to the next frame is added: a clock 3 s
//! behind and a frame due in 10 s are no gap of 7 s. A chip that fell behind by less than the machine was off cannot be
//! found out. The gap is then too short by as much, and the design accepts that.
//!
//! # Each check has its own reading
//!
//! There are two for an instance that wants to go on: one when it is loaded, and one at its first frame, which comes
//! later when an input is late. Each takes a new [`Reading`] from [`ClockTrust::read`], and nothing of the first is kept
//! for the second. A clock that was set back to before the mark, or is not trusted any more, makes the gap unknown.
//!
//! A smaller step back leaves the gap known and makes it short by as much. After one of more than 2 s the node's next
//! look at the clock ends the trust, unless a time service has made the step. And a trusted clock can be off itself: by
//! up to 5 s when it is synchronised, and by more when it runs free or was set from a clock chip
//! (`docs/design/units-locale-time.md`, "When the clock is trusted").
//!
//! # Which reading of a frame
//!
//! A frame reads the clock before it copies its inputs and once more after that, and its thread can be held up anywhere.
//! The mark has the earliest reading of its frame, and the check at the first frame the latest one of that frame. So the
//! gap is never shorter than the time between the two copies.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md` (AIO-7), "Gaps".
//!
//! [`ClockTrust::read`]: kelva_base::clock::trust::ClockTrust::read

use std::error::Error;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::Reading;
use kelva_base::clock::{BootId, Moment, MonotonicTime};

use crate::losses::LARGEST_STEP;

const NANOS_PER_MICRO: i128 = 1000;

/// When the last frame was that the engine of an instance accepted.
///
/// It goes into a row as a [`MarkRow`] and comes back from it the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The run of the boot clock that `monotonic` belongs to.
    boot: BootId,
    monotonic: MonotonicTime,
    /// Whole microseconds since 1970, rounded down. So they make a gap too long by less than one, and never too short.
    at_utc_us: i64,
    /// Never for a time that `at_utc_us` cannot hold.
    clock_trusted: bool,
}

impl Mark {
    /// The mark of an accepted frame, in the run of the boot clock named `boot`.
    ///
    /// `earliest` is the first reading that the frame took, before it copied its inputs. It is not the one from after the
    /// copy, not one from after the frame, and not one of the moment when a state is saved. The gap is the time without
    /// an observation, and with a later reading the time for which the thread was held up would be missing from it.
    ///
    /// A time of day that is further from 1970 than a row can hold, 292,000 years, is marked as not trusted.
    #[must_use]
    pub fn of(boot: &BootId, earliest: Reading) -> Self {
        let micros = nanos_since_1970(earliest.moment.civil()).div_euclid(NANOS_PER_MICRO);
        let nearest = micros.clamp(i64::MIN.into(), i64::MAX.into());
        Self {
            boot: boot.clone(),
            monotonic: earliest.moment.monotonic(),
            at_utc_us: nearest as i64,
            clock_trusted: earliest.is_trusted && nearest == micros,
        }
    }

    /// The mark of the same frame for a state that is saved at `now`, in the same run of the boot clock.
    ///
    /// When the time of day was set back by more than 2 s since the frame, it is marked as not trusted. A reboot would
    /// read the gap too short by as much otherwise. A step forward only makes the gap longer, so nothing is done for one.
    /// When the boot clock reads earlier than at the frame nobody knows what happened, and that counts as a step back.
    #[must_use]
    pub(crate) fn saved_at(boot: &BootId, earliest: Reading, now: Moment) -> Self {
        let mut mark = Self::of(boot, earliest);
        mark.clock_trusted &= !was_set_back(earliest.moment, now);
        mark
    }

    /// How long it is from this frame to the one that is due at `next_due`, or to now when that has passed: the instance
    /// then runs the frame now.
    ///
    /// `now` is read for this check and for no other. At a first frame it is the latest reading that the frame took, after
    /// it copied its inputs. `boot` names the run of the boot clock that `now` and `next_due` belong to. `lost` is what was
    /// lost since the mark. A sum that is too long for the type is the longest that it holds.
    pub fn gap_until(
        &self,
        next_due: MonotonicTime,
        boot: &BootId,
        now: Reading,
        lost: LostTime,
    ) -> Gap {
        let on_boot_clock = now.moment.monotonic();
        let passed = if *boot == self.boot {
            let counted = on_boot_clock.checked_duration_since(self.monotonic);
            counted
                .map(|counted| counted.saturating_add(lost.confirmed))
                .ok_or(WhyUnknown::BootClockReadsEarlier)
        } else {
            self.passed_by_the_time_of_day(now)
        };
        // `None` is an instant that has passed, and there is nothing left to wait.
        let until_due = next_due.checked_duration_since(on_boot_clock);
        match passed {
            Ok(passed) => Gap::Known(passed.saturating_add(until_due.unwrap_or_default())),
            Err(why) => Gap::Unknown(why),
        }
    }

    /// The same for whoever goes on only when nothing was missed, as a fault rule does: unknown as well when time
    /// [may have been lost](self#a-loss-that-nobody-has-told-of) since the mark and it is not known how much. After a
    /// reboot nothing is compared, because the time of day has every loss in it.
    pub fn certain_gap_until(
        &self,
        next_due: MonotonicTime,
        boot: &BootId,
        now: Reading,
        lost: LostTime,
    ) -> Gap {
        match self.gap_until(next_due, boot, now, lost) {
            Gap::Known(_) if *boot == self.boot && self.may_be_before_a_loss(now.moment, lost) => {
                Gap::Unknown(WhyUnknown::TimeMayBeLost)
            }
            gap => gap,
        }
    }

    /// Whether the time of day went further since the mark than the boot clock and the confirmed losses together, by more
    /// than a clock may be off. A possible loss that was told of counts too, because the clock can have been set back since.
    /// `now` is in the same run of the boot clock, and not from before the mark.
    fn may_be_before_a_loss(&self, now: Moment, lost: LostTime) -> bool {
        let counted = now.monotonic().checked_duration_since(self.monotonic);
        let counted = counted.unwrap_or_default().saturating_add(lost.confirmed);
        let furthest = counted.saturating_add(LARGEST_STEP).as_nanos();
        let then = i128::from(self.at_utc_us) * NANOS_PER_MICRO;
        let went = nanos_since_1970(now.civil()) - then;
        !lost.possible.is_zero() || went > furthest.cast_signed()
    }

    /// The time between the mark and `now` by the time of day.
    fn passed_by_the_time_of_day(&self, now: Reading) -> Result<Duration, WhyUnknown> {
        // The trust comes first: a time that was not trusted is not earlier or later than another.
        match (self.clock_trusted, now.is_trusted) {
            (true, true) => {}
            (false, true) => return Err(WhyUnknown::ClockNotTrustedThen),
            (true, false) => return Err(WhyUnknown::ClockNotTrustedNow),
            (false, false) => return Err(WhyUnknown::ClockNeverTrusted),
        }
        let then = i128::from(self.at_utc_us) * NANOS_PER_MICRO;
        let passed = nanos_since_1970(now.moment.civil()) - then;
        // The longest is that between the first time of an `i64` and the last of the system. A `Duration` holds that.
        u128::try_from(passed)
            .map(Duration::from_nanos_u128)
            .map_err(|_| WhyUnknown::ClockReadsEarlier)
    }
}

/// Whether the time of day went back between two readings, against the boot clock, by more than a clock may be off.
fn was_set_back(before: Moment, after: Moment) -> bool {
    let passed = { after.monotonic() }.checked_duration_since(before.monotonic());
    passed.is_none_or(|passed| {
        let expected = nanos_since_1970(before.civil()) + passed.as_nanos().cast_signed();
        nanos_since_1970(after.civil()) + LARGEST_STEP.as_nanos().cast_signed() < expected
    })
}

/// Negative before 1970. A clock that was never set can be there.
fn nanos_since_1970(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_nanos().cast_signed(),
        Err(before) => -before.duration().as_nanos().cast_signed(),
    }
}

/// Time that was lost since a [`Mark`]: it passed, and the boot clock did not count it.
///
/// Each kind has a field of its own, so whoever fills this in says which one it is. There is no default, so that whoever
/// has looked for no loss has to say so, with [`NOTHING`](Self::NOTHING).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LostTime {
    /// What was certainly lost, all together. It is added to a gap that the boot clock measures.
    pub confirmed: Duration,
    /// By how much the time of day went ahead where that may have been a loss, or somebody who set the clock. How much
    /// of it was lost is unknown, so it is never added.
    pub possible: Duration,
}

impl LostTime {
    /// No loss is known of. A pause of the machine that nobody has found is not in the gap then.
    pub const NOTHING: Self = Self {
        confirmed: Duration::ZERO,
        possible: Duration::ZERO,
    };
}

/// How long an instance was away, or that nobody can tell.
///
/// Unknown is no number: it is not zero, and it is within no limit. So this has no order, no default and nothing that
/// gives a time for both. Whoever holds a gap against a limit takes [`Known`](Self::Known) apart, and starts the instance
/// fresh otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use = "an instance goes on from a saved state only when its gap is known and short enough"]
pub enum Gap {
    /// The time from the last accepted frame to the next one.
    Known(Duration),
    /// No clock measured it.
    Unknown(WhyUnknown),
}

/// Why a [`Gap`] is unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyUnknown {
    /// The machine started again since the mark, and the time of day was not trusted at the mark.
    ClockNotTrustedThen,
    /// The machine started again since the mark, and the time of day is not trusted now.
    ClockNotTrustedNow,
    /// The machine started again since the mark, and the time of day was trusted neither then nor now.
    ClockNeverTrusted,
    /// The machine started again since the mark, and the time of day is trusted and reads earlier than at the mark.
    ClockReadsEarlier,
    /// The boot clock reads earlier than at the mark, in the same run. It never goes back, so the mark is wrong.
    BootClockReadsEarlier,
    /// Time may have been lost since the mark, in the same run of the boot clock: the time of day went further than that
    /// clock, or such a loss was told of and the two agree again. Only [`Mark::certain_gap_until`] asks for that.
    TimeMayBeLost,
}

impl WhyUnknown {
    /// Every cause.
    pub const ALL: [Self; 6] = [
        Self::ClockNotTrustedThen,
        Self::ClockNotTrustedNow,
        Self::ClockNeverTrusted,
        Self::ClockReadsEarlier,
        Self::BootClockReadsEarlier,
        Self::TimeMayBeLost,
    ];

    /// Its one spelling, for the entries of the journal, which stay for good.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ClockNotTrustedThen => "clock_not_trusted_then",
            Self::ClockNotTrustedNow => "clock_not_trusted_now",
            Self::ClockNeverTrusted => "clock_never_trusted",
            Self::ClockReadsEarlier => "clock_reads_earlier",
            Self::BootClockReadsEarlier => "boot_clock_reads_earlier",
            Self::TimeMayBeLost => "time_may_be_lost",
        }
    }
}

/// A [`Mark`] as a row holds it, each field in the column of its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkRow {
    /// The name of the run of the boot clock.
    pub boot: String,
    /// The reading of the boot clock, in nanoseconds since its origin. It is never negative.
    pub boot_ns: i64,
    /// The time of day, in microseconds since 1970. It is negative before that.
    pub at_utc_us: i64,
    /// Whether the time of day was trusted: 1 or 0.
    pub clock_trusted: i64,
}

impl From<&Mark> for MarkRow {
    fn from(mark: &Mark) -> Self {
        let since_origin = mark.monotonic.since_origin().as_nanos();
        Self {
            boot: mark.boot.as_str().to_owned(),
            // The column holds 292 years.
            boot_ns: i64::try_from(since_origin).unwrap_or(i64::MAX),
            at_utc_us: mark.at_utc_us,
            clock_trusted: mark.clock_trusted.into(),
        }
    }
}

/// Reads a row back, which somebody may have altered. It says whether the row can be a mark, not whether it is the one
/// that was written.
impl TryFrom<MarkRow> for Mark {
    type Error = NotAMark;

    fn try_from(row: MarkRow) -> Result<Self, NotAMark> {
        let since_origin = u64::try_from(row.boot_ns).map_err(|_| NotAMark::BootClock)?;
        Ok(Self {
            boot: BootId::new(&row.boot).map_err(|_| NotAMark::Boot)?,
            monotonic: MonotonicTime::from_origin(Duration::from_nanos(since_origin)),
            at_utc_us: row.at_utc_us,
            clock_trusted: match row.clock_trusted {
                0 => false,
                1 => true,
                _ => return Err(NotAMark::Trust),
            },
        })
    }
}

/// Why a row is the mark of no frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAMark {
    /// Its `boot` names no run of a boot clock.
    Boot,
    /// Its `boot_ns` is negative.
    BootClock,
    /// Its `clock_trusted` is neither 0 nor 1.
    Trust,
}

impl fmt::Display for NotAMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boot => "the mark of a frame has a boot id that is none",
            Self::BootClock => "the mark of a frame has a negative reading of the boot clock",
            Self::Trust => {
                "the mark of a frame says neither 0 nor 1 for whether the clock was trusted"
            }
        })
    }
}

impl Error for NotAMark {}

#[cfg(test)]
mod tests;
