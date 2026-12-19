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
    /// point where it is zero.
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
    pub const fn unit(&self) -> Option<Unit> {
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
            // The beginning of a text is another text, and nothing in it says that more was sent.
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
        unit: Option<Unit>,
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
    /// Text of at most [`FieldText::MAX_LEN`] bytes.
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

/// A unit of measure. The list is closed: a unit that is not in it cannot be recorded.
///
/// It holds only the units that a point of the node has today. The rest of the list and the
/// conversions between units come with AIO-179.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Degrees Celsius, for a temperature. A difference between two temperatures is not in this
    /// unit: it converts by another rule.
    DegreesCelsius,
}

impl Unit {
    /// Every unit.
    pub const ALL: &[Self] = &[Self::DegreesCelsius];

    /// The unit's one spelling in a file or an answer of the API, such as `degC`.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::DegreesCelsius => "degC",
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
    use super::*;

    #[test]
    fn every_unit_is_found_by_its_own_code_and_by_no_other() {
        for &unit in Unit::ALL {
            assert_eq!(Unit::from_code(unit.code()), Some(unit));
        }
        for other in ["", "degc", "degC ", "°C", "degF"] {
            assert_eq!(Unit::from_code(other), None, "{other:?}");
        }
    }
}
