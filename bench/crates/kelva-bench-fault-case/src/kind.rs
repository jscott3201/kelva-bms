//! The kinds of fault: what each acts on, and the size that it has.

use std::ops::RangeInclusive;

use crate::units::Unit;

/// What a kind of fault acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActsOn {
    /// The position departs from the command.
    Actuator,
    /// The reading departs from the truth.
    Sensor,
    /// It gives less than it should.
    Component,
    /// The command is wrong.
    Control,
    /// The water has the wrong temperature.
    Supply,
}

/// The size of a kind: how its unit follows from the part, and its range.
pub(crate) type Size = (SizeUnit, RangeInclusive<f64>);

/// How the unit of a size follows from the part.
#[derive(Clone, Copy)]
pub(crate) enum SizeUnit {
    /// It is always this one.
    Always(Unit),
    /// It is that of the part.
    OfThePart,
    /// It is that of a difference between two values of the part.
    Difference,
    /// It is that of such a difference for each hour.
    Rate,
}

impl SizeUnit {
    /// The units of a size on a part whose values have one of `units`.
    pub(crate) fn on(self, units: &[Unit]) -> Vec<Unit> {
        let differences = units.iter().filter_map(|unit| unit.of_a_difference());
        match self {
            Self::Always(unit) => vec![unit],
            Self::OfThePart => units.to_vec(),
            Self::Difference => differences.collect(),
            Self::Rate => differences.filter_map(Unit::for_each_hour).collect(),
        }
    }
}

const ANY: RangeInclusive<f64> = -1e9..=1e9;
const FROM_ZERO: RangeInclusive<f64> = 0.0..=1e9;
const NO_SIZE: Option<Size> = None;
/// A position, or the share that is left.
const SHARE: Option<Size> = Some((SizeUnit::Always(Unit::PERCENT), 0.0..=100.0));

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident = $word:literal on $acts_on:ident: $size:expr;)*) => {
        /// What goes wrong. What each does from step to step is in the format's table of kinds.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kind {
            $($(#[$doc])* $name,)*
        }

        impl Kind {
            /// Every kind, each with its spelling in the format.
            pub const ALL: &[(&'static str, Self)] = &[$(($word, Self::$name)),*];

            /// Its spelling in the format, such as `stuck`.
            #[must_use]
            pub const fn word(self) -> &'static str {
                match self {
                    $(Self::$name => $word,)*
                }
            }

            /// What it acts on.
            #[must_use]
            pub const fn acts_on(self) -> ActsOn {
                match self {
                    $(Self::$name => ActsOn::$acts_on,)*
                }
            }

            /// Its size, if it has one.
            pub(crate) const fn size(self) -> Option<Size> {
                match self {
                    $(Self::$name => $size,)*
                }
            }
        }
    };
}

kinds! {
    /// It holds the position of the size.
    Stuck = "stuck" on Actuator: SHARE;
    /// It never goes above the position of the size.
    Limited = "limited" on Actuator: SHARE;
    /// It never goes below the position of the size.
    Leaking = "leaking" on Actuator: SHARE;
    /// It takes the time of the size for its full travel.
    Slow = "slow" on Actuator: Some((SizeUnit::Always(Unit::SECONDS), FROM_ZERO));
    /// It reads too much by the size.
    Bias = "bias" on Sensor: Some((SizeUnit::Difference, ANY));
    /// It has an error that grows from 0 by the size in each hour.
    Drift = "drift" on Sensor: Some((SizeUnit::Rate, ANY));
    /// It repeats its last reading.
    Frozen = "frozen" on Sensor: NO_SIZE;
    /// It has noise with the standard deviation of the size.
    Noise = "noise" on Sensor: Some((SizeUnit::Difference, FROM_ZERO));
    /// It gives no usable reading.
    Dropout = "dropout" on Sensor: NO_SIZE;
    /// It reports the state of the size, whatever is true.
    WrongState = "wrong_state" on Sensor: Some((SizeUnit::Always(Unit::BOOL), ANY));
    /// The size is the share of its clean heat transfer or flow that is left.
    Fouled = "fouled" on Component: SHARE;
    /// The size is the share of its full output that is left.
    LostCapacity = "lost_capacity" on Component: SHARE;
    /// It stands still, whatever the command is.
    Stopped = "stopped" on Component: NO_SIZE;
    /// It is held at the size.
    Overridden = "overridden" on Control: Some((SizeUnit::OfThePart, ANY));
    /// It runs its part as if the building was occupied.
    WrongSchedule = "wrong_schedule" on Control: NO_SIZE;
    /// The setpoint is off by the size.
    WrongSetpoint = "wrong_setpoint" on Control: Some((SizeUnit::Difference, ANY));
    /// The gain of the loop is multiplied by the size.
    Hunting = "hunting" on Control: Some((SizeUnit::Always(Unit::ONE), FROM_ZERO));
    /// The water is off by the size from the temperature that was asked for.
    WrongTemperature = "wrong_temperature" on Supply: Some((SizeUnit::Always(Unit::KELVIN), ANY));
}
