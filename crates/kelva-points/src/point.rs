//! What a point is: its id, the values it takes, and the unit that they are in.

use std::ops::RangeInclusive;
use std::time::Duration;

use kelva_base::id::PointId;

use crate::sample::{BadCause, Value};
use crate::text::FieldText;

mod conversion;
mod unit;

pub use self::conversion::{Conversion, NoConversion, TooLarge};
pub use self::unit::{PointUnit, QuantityKind, Scale, Unit};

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

    /// Whether a person states that the device gives the point's values in the point's [unit](Self::unit), for a device that
    /// does not say so itself. False for a point without a unit.
    ///
    /// The [collector](crate::collection) says what the statement is good for. It is never the device's word, and no write
    /// goes by it.
    #[must_use]
    pub const fn unit_is_stated(&self) -> bool {
        match self.accepts {
            Accepts::Number { unit_is_stated, .. } => unit_is_stated,
            Accepts::Boolean | Accepts::Multistate { .. } | Accepts::Text => false,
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
        /// Whether a person [states](Point::unit_is_stated) that the device gives its values in `unit`. The table refuses a
        /// point that has this and no unit. Nobody has to state the unit of a point that a service of the node publishes.
        unit_is_stated: bool,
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
