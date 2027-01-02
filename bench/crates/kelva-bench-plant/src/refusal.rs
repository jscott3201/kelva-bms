//! What the plant refuses, and the ranges behind it.

use core::error::Error;
use core::fmt;

use crate::Setpoints;

/// The coldest temperature that the plant takes, °C: there is none below absolute zero.
const COLDEST: f64 = -273.15;

/// The warmest temperature that the plant takes, °C. It is far above every air and water of a building. A number that
/// is finite and has no end would let a balance grow past the largest number there is.
const WARMEST: f64 = 1_000.0;

/// The range of a number that only has to be finite.
pub(crate) const FINITE: (f64, f64) = (f64::MIN, f64::MAX);

/// A number that is not in the range that it may have, or is no number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutOfRange {
    /// What the number is.
    pub what: &'static str,
    /// Which one it is when there are several, counted from 0: the zone, or the hour of a table.
    pub place: Option<usize>,
    /// The number.
    pub value: f64,
    /// The least that it may be. It is [`f64::MIN`] for a number that only has to be finite.
    pub least: f64,
    /// The most that it may be. It is [`f64::MAX`] for a number that only has to be finite.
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
        if (*least, *most) == FINITE {
            return write!(f, " is {value}, and has to be finite");
        }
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

/// Why the loops cannot be made from a tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TuningError {
    /// A number is none, or out of the range that it may have by itself.
    Number(OutOfRange),
    /// The fan would start after the occupancy begins.
    MorningStartAfterOccupancy {
        /// When the fan starts, in milliseconds since midnight.
        morning_start_ms: u64,
        /// When the occupancy begins, in milliseconds since midnight.
        occupied_from_ms: u64,
    },
    /// The occupancy ends before it begins, or after the day does.
    EndOfOccupancy {
        /// When it begins, in milliseconds since midnight.
        occupied_from_ms: u64,
        /// When it ends, in milliseconds since midnight.
        occupied_until_ms: u64,
    },
    /// The heating setpoint of a pair is not below its cooling setpoint.
    HeatingNotBelowCooling(Setpoints),
    /// A setpoint of the night is not outside the pair of the occupancy.
    NightInsideOccupied {
        /// The pair of the night.
        night: Setpoints,
        /// The pair of the occupancy.
        occupied: Setpoints,
    },
    /// The least airflow is above that with the heating loop at its end, both as parts of the design airflow.
    LeastAirflowAboveHeating {
        /// The least airflow.
        least: f64,
        /// The airflow with the heating loop at its end.
        heating: f64,
    },
    /// The idle band is so long that no part has room between two of them.
    NoRoomBetweenIdleBands(f64),
    /// Both ends of the supply air reset are at the same outdoor air, so there is no line between them.
    ResetWithoutLength {
        /// The outdoor air of both ends, °C.
        outdoor_air: f64,
    },
}

impl fmt::Display for TuningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(of) => write!(f, "the loops cannot run with this number: {of}"),
            Self::MorningStartAfterOccupancy {
                morning_start_ms,
                occupied_from_ms,
            } => write!(
                f,
                "the morning start is {morning_start_ms} ms after midnight, and the occupancy begins earlier, at \
                 {occupied_from_ms} ms"
            ),
            Self::EndOfOccupancy {
                occupied_from_ms,
                occupied_until_ms,
            } => write!(
                f,
                "the occupancy ends {occupied_until_ms} ms after midnight, and may end from its beginning at \
                 {occupied_from_ms} ms to the end of the day at {} ms",
                crate::DAY_MS
            ),
            Self::HeatingNotBelowCooling(Setpoints { heating, cooling }) => write!(
                f,
                "the heating setpoint of {heating} °C is not below the cooling setpoint of {cooling} °C"
            ),
            Self::NightInsideOccupied { night, occupied } => write!(
                f,
                "the setpoints of the night, {} and {} °C, are not outside those of the occupancy, {} and {} °C",
                night.heating, night.cooling, occupied.heating, occupied.cooling
            ),
            Self::LeastAirflowAboveHeating { least, heating } => write!(
                f,
                "the least airflow is {least} of the design airflow, above the {heating} for heating"
            ),
            Self::NoRoomBetweenIdleBands(band) => write!(
                f,
                "idle bands of {band} leave no room for a part of 1 between two of them"
            ),
            Self::ResetWithoutLength { outdoor_air } => write!(
                f,
                "both ends of the supply air reset are at an outdoor air of {outdoor_air} °C"
            ),
        }
    }
}

impl Error for TuningError {}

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
