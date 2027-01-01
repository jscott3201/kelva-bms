//! What the plant refuses, and the ranges behind it.

use core::error::Error;
use core::fmt;

/// The coldest temperature that the plant takes, °C: there is none below absolute zero.
const COLDEST: f64 = -273.15;

/// The warmest temperature that the plant takes, °C. It is far above every air and water of a building. A number that
/// is finite and has no end would let a balance grow past the largest number there is.
const WARMEST: f64 = 1_000.0;

/// A number that is not in the range that it may have, or is no number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutOfRange {
    /// What the number is.
    pub what: &'static str,
    /// Which one it is when there are several, counted from 0: the zone, or the hour of a table.
    pub place: Option<usize>,
    /// The number.
    pub value: f64,
    /// The least that it may be.
    pub least: f64,
    /// The most that it may be.
    pub most: f64,
}

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.what)?;
        if let Some(place) = self.place {
            write!(f, " {place}")?;
        }
        let Self {
            value, least, most, ..
        } = self;
        write!(f, " is {value}, and may be from {least} to {most}")
    }
}

impl Error for OutOfRange {}

/// Why a plant cannot be made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SetupError {
    /// A parameter breaks a balance.
    Parameter(OutOfRange),
    /// The fan follows its command with a time constant above [`crate::FAN_MOST_S`], so its status would follow later
    /// than in the second inner step.
    FanTooSlow {
        /// The time constant, s.
        seconds: f64,
    },
    /// A value of the tables for the outdoor air and the gains is no number or out of range.
    Day(OutOfRange),
    /// A value that the plant starts from is no number or out of range.
    Start(OutOfRange),
    /// The time of day at the start is not within a day.
    TimeOfDay {
        /// The time that was given, in milliseconds since midnight.
        ms: u64,
    },
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parameter(of) => write!(f, "a parameter of the plant breaks a balance: {of}"),
            Self::FanTooSlow { seconds } => write!(
                f,
                "the time constant of the fan is {seconds} s, and may be {} s at most",
                crate::FAN_MOST_S
            ),
            Self::Day(of) => write!(f, "a table of the day cannot be used: {of}"),
            Self::Start(of) => write!(f, "the plant cannot start: {of}"),
            Self::TimeOfDay { ms } => {
                write!(
                    f,
                    "the plant cannot start {ms} ms after midnight: a day has {} ms",
                    crate::DAY_MS
                )
            }
        }
    }
}

impl Error for SetupError {}

/// Why the plant did not move to the time that it was given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AdvanceError {
    /// The time is before one that the plant was moved to already.
    Earlier {
        /// The time that the plant stands at, in milliseconds from the start.
        stands_at_ms: u64,
        /// The time that was given.
        until_ms: u64,
    },
    /// A command of an inner step is no number or outside 0 to 1.
    Command {
        /// The number of the inner step that was not done.
        step: u64,
        /// The command.
        of: OutOfRange,
    },
    /// A water temperature of an inner step is no number or out of range.
    Water {
        /// The number of the inner step that was not done.
        step: u64,
        /// The temperature.
        of: OutOfRange,
    },
}

impl fmt::Display for AdvanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Earlier {
                stands_at_ms,
                until_ms,
            } => write!(
                f,
                "the plant stands at {stands_at_ms} ms and cannot go back to {until_ms} ms"
            ),
            Self::Command { step, of } => {
                write!(f, "a command of inner step {step} is refused: {of}")
            }
            Self::Water { step, of } => {
                write!(f, "the water of inner step {step} is refused: {of}")
            }
        }
    }
}

impl Error for AdvanceError {}

/// Refuses a number that is not from `least` to `most`. What is no number never is.
pub(crate) fn in_range(
    what: &'static str,
    place: Option<usize>,
    value: f64,
    (least, most): (f64, f64),
) -> Result<(), OutOfRange> {
    if (least..=most).contains(&value) {
        return Ok(());
    }
    Err(OutOfRange {
        what,
        place,
        value,
        least,
        most,
    })
}

/// Refuses what is not open from 0 to 1.
pub(crate) fn opening(
    what: &'static str,
    place: Option<usize>,
    value: f64,
) -> Result<(), OutOfRange> {
    in_range(what, place, value, (0.0, 1.0))
}

/// Refuses what is no temperature that the plant takes.
pub(crate) fn temperature(
    what: &'static str,
    place: Option<usize>,
    value: f64,
) -> Result<(), OutOfRange> {
    in_range(what, place, value, (COLDEST, WARMEST))
}
