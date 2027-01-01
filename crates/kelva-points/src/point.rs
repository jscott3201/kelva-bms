//! What a point is.

use std::ops::RangeInclusive;
use std::time::Duration;

use kelva_base::id::PointId;

use crate::sample::{BadCause, Value};
use crate::text::FieldText;

/// The record of one point: one value on a device, or one the node makes.
///
/// Everything else names a point by its id. Its address on a device is the driver's and is not
/// here, so a point can move to another address and keep everything that refers to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// The stable id, given when the point was imported and never reused.
    pub id: PointId,
    /// What people call it. It may have come from the device.
    pub name: FieldText,
    /// The values the point takes: its kind, with the unit and the declared range.
    pub accepts: Accepts,
    /// How long a sample lasts. A value is usable while its age is less than this.
    ///
    /// It follows from how the point is collected, such as three missed refreshes of a polled
    /// point. Nothing but this time tells a dead driver from a steady value. The table refuses a
    /// point where it is zero. For a [published](crate::table::publishing) point it is the age that
    /// its service declares, which has narrower bounds.
    pub stale_after: Duration,
    /// Whether the point is collected. A disabled point keeps its id and holds no sample.
    pub enabled: bool,
}

impl Point {
    /// The kind of the point's values.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self.accepts {
            Accepts::Number { .. } => Kind::Number,
            Accepts::Boolean => Kind::Boolean,
            Accepts::Multistate { .. } => Kind::Multistate,
            Accepts::Text => Kind::Text,
        }
    }

    /// The unit of the point's values, or `None` when they have none.
    #[must_use]
    pub const fn unit(&self) -> Option<PointUnit> {
        match self.accepts {
            Accepts::Number { unit, .. } => unit,
            Accepts::Boolean | Accepts::Multistate { .. } | Accepts::Text => None,
        }
    }

    /// Gives `value` back when the point takes it, or says why it does not.
    pub(crate) fn check(&self, value: Value) -> Result<Value, BadCause> {
        match (&self.accepts, &value) {
            (Accepts::Number { range, .. }, Value::Number(number)) => {
                if !number.is_finite() {
                    return Err(BadCause::NotFinite);
                }
                within(range.as_ref(), number)?;
            }
            (Accepts::Multistate { range }, Value::Multistate(state)) => {
                within(range.as_ref(), state)?;
            }
            // The beginning of a text is another text.
            (Accepts::Text, Value::Text(text)) if text.is_cut() => {
                return Err(BadCause::TextTooLong);
            }
            (Accepts::Boolean, Value::Boolean(_)) | (Accepts::Text, Value::Text(_)) => {}
            (_, value) => {
                return Err(BadCause::WrongKind {
                    found: value.kind(),
                });
            }
        }
        Ok(value)
    }
}

/// `Ok` when there is no declared range or `value` is in it.
fn within<T: PartialOrd>(range: Option<&RangeInclusive<T>>, value: &T) -> Result<(), BadCause> {
    match range {
        Some(range) if !range.contains(value) => Err(BadCause::OutOfRange),
        _ => Ok(()),
    }
}

/// The values a point takes. A sample of anything else is bad.
///
/// A declared range includes both of its ends. The table refuses a point with a range that is empty
/// or has an end that is not a finite number.
#[derive(Clone, Debug, PartialEq)]
pub enum Accepts {
    /// A finite number.
    Number {
        /// The unit of every value of this point, and of `range`. `None` for a number without one.
        unit: Option<PointUnit>,
        /// The lowest and the highest value that can be true. `None` leaves a misread number, such
        /// as one with its words swapped, with nothing to catch it.
        range: Option<RangeInclusive<f64>>,
    },
    /// On or off.
    Boolean,
    /// One of several numbered states.
    Multistate {
        /// The first and the last state the point has.
        range: Option<RangeInclusive<u64>>,
    },
    /// Text of at most [`FieldText::MAX_LEN`] bytes, cleaned as [`FieldText`] says.
    Text,
}

/// The kind of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A number.
    Number,
    /// On or off.
    Boolean,
    /// One of several numbered states.
    Multistate,
    /// Text.
    Text,
}

/// What a point's numbers are in: a unit, and whether they are readings or differences.
///
/// The two belong together. 10 degrees Celsius is 50 degrees Fahrenheit as a temperature and 18 as a
/// difference between two temperatures, and no unit says by itself which of them is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointUnit {
    /// The unit.
    pub unit: Unit,
    /// Whether the numbers are readings on the unit's scale or differences between two of them.
    pub scale: Scale,
}

/// Whether a number is a reading on its unit's scale or a difference between two readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scale {
    /// A reading, such as a supply air temperature. Use it too where the two convert alike, as for a
    /// flow.
    Absolute,
    /// A difference between two readings, such as how much a coil cools the air.
    Difference,
}

impl Scale {
    /// Its one spelling in a table of the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Absolute => "absolute",
            Self::Difference => "difference",
        }
    }

    /// The scale that is spelled `code`, or `None` when none is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let mut scales = [Self::Absolute, Self::Difference].into_iter();
        scales.find(|scale| scale.code() == code)
    }
}

/// A unit of measure. The list is closed: a unit that is not in it cannot be recorded.
///
/// It holds only the units that a point of the node has today. The register of units and the
/// conversions between them come with AIO-179.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Degrees Celsius.
    DegreesCelsius,
}

impl Unit {
    /// Every unit.
    pub const ALL: &[Self] = &[Self::DegreesCelsius];

    /// The unit's name in QUDT, such as `DEG_C`: its one spelling in a file or an answer of the API.
    ///
    /// QUDT has no unit for a difference of temperatures, so the name goes with a [`Scale`].
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::DegreesCelsius => "DEG_C",
        }
    }

    /// The unit that is spelled `code`, or `None` when no unit is.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|unit| unit.code() == code)
    }
}

#[cfg(test)]
mod tests {
    use kelva_base::settings::{
        self, Changed, Declaration, Figure, Group, SaferDirection, Scope, TakesEffect, ValueType,
    };

    use super::*;

    #[test]
    fn every_unit_is_found_by_its_own_code_and_by_no_other() {
        for &unit in Unit::ALL {
            assert_eq!(Unit::from_code(unit.code()), Some(unit));
        }
        for other in ["", "deg_c", "DEG_C ", "degC", "°C", "DEG_F"] {
            assert_eq!(Unit::from_code(other), None, "{other:?}");
        }
    }

    /// The settings register is in the bottom crate, which knows no unit. So it names one by its code, and this looks each
    /// one up. No setting has a physical unit yet, so there is one more that is made up.
    #[test]
    fn every_unit_that_a_setting_names_is_in_the_register_of_units() {
        const MADE_UP: Declaration = Declaration {
            key: "example.warmest",
            value: ValueType::Count(Figure {
                default: 26,
                lowest: 20,
                highest: 30,
                fixed_floor: None,
                narrower: &[],
            }),
            unit: Some("DEG_C"),
            safer_direction: SaferDirection::Lower,
            widens_remote_reach: false,
            always_an_authority_change: false,
            scopes: &[Scope::Site],
            personal: false,
            group: Group::Commissioning,
            changed: Changed::Configured,
            takes_effect: TakesEffect::AtOnce,
            owning_note: "docs/design/settings-and-rights.md",
        };
        let is_unknown =
            |it: &&Declaration| it.unit.is_some_and(|it| Unit::from_code(it).is_none());
        let unknown = |all: &[&'static Declaration]| -> Vec<_> {
            all.iter()
                .copied()
                .filter(is_unknown)
                .map(|it| it.key)
                .collect()
        };
        assert_eq!(unknown(settings::ALL), [""; 0]);
        assert_eq!(unknown(&[&MADE_UP]), [""; 0]);
        let in_furlongs = Declaration {
            unit: Some("furlong"),
            ..MADE_UP
        };
        assert!(is_unknown(&&in_furlongs));
    }

    #[test]
    fn each_scale_is_found_by_its_own_code_and_by_no_other() {
        for (scale, code) in [
            (Scale::Absolute, "absolute"),
            (Scale::Difference, "difference"),
        ] {
            // It is in the ledger of every node, so it stays as it is.
            assert_eq!((scale.code(), Scale::from_code(code)), (code, Some(scale)));
        }
        for other in ["", "Absolute", "difference "] {
            assert_eq!(Scale::from_code(other), None, "{other:?}");
        }
    }
}
