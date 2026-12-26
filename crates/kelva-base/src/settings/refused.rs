//! Why a value may not be set.

use std::error::Error;
use std::fmt;

use super::Declaration;
use super::value::{FixedFloor, Value, ValueType};

/// Why a value may not be set. It never says what the value was, because whoever sent it knows that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No setting has this key. It does not repeat the key, which may be hostile. Whoever asked still has it, and names it in
    /// the answer, escaped.
    Unknown,
    /// The value is not of the type of the setting: a count where a duration stands, a fraction of a millisecond, a text
    /// that is too long or has other characters.
    WrongType(&'static Declaration),
    /// The setting is never set at such a place.
    ScopeNotAllowed(&'static Declaration),
    /// The value is past the [fixed floor](FixedFloor), which holds for everybody.
    FixedFloor {
        /// The setting.
        setting: &'static Declaration,
        /// The limit.
        floor: FixedFloor<Value<'static>>,
    },
    /// The value is outside of the bounds.
    OutOfBounds {
        /// The setting.
        setting: &'static Declaration,
        /// The part of the node whose own bounds these are, or `None` when they are those of the setting.
        part: Option<&'static str>,
        /// The lowest value that may be set there.
        lowest: Value<'static>,
        /// The highest value that may be set there.
        highest: Value<'static>,
    },
}

impl Refused {
    /// Its one word in an answer of the API and in a record.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unknown => "setting_unknown",
            Self::WrongType(_) => "setting_wrong_type",
            Self::ScopeNotAllowed(_) => "setting_scope_not_allowed",
            Self::FixedFloor { .. } => "setting_fixed_floor",
            Self::OutOfBounds { .. } => "setting_out_of_bounds",
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("there is no setting with this key"),
            Self::WrongType(Declaration { key, value, .. }) => match value {
                ValueType::Duration(_) => write!(f, "{key} is a duration in whole milliseconds"),
                ValueType::Count(_) => write!(f, "{key} is a whole number"),
                ValueType::Text(it) => write!(
                    f,
                    "{key} is a text of at most {} characters: {}",
                    it.longest, it.characters
                ),
            },
            Self::ScopeNotAllowed(Declaration { key, scopes, .. }) => {
                write!(f, "{key} can only be set for ")?;
                for (index, scope) in scopes.iter().enumerate() {
                    let or = if index == 0 { "" } else { " or " };
                    write!(f, "{or}{scope}")?;
                }
                Ok(())
            }
            Self::FixedFloor { setting, floor } => {
                let (key, unit) = (setting.key, Unit(setting));
                match floor {
                    FixedFloor::Lowest(it) => write!(f, "{key} can never be below {it}{unit}")?,
                    FixedFloor::Highest(it) => write!(f, "{key} can never be above {it}{unit}")?,
                }
                f.write_str(", and nobody can change that")
            }
            Self::OutOfBounds {
                setting,
                part,
                lowest,
                highest,
            } => {
                let (key, unit) = (setting.key, Unit(setting));
                write!(f, "{key} has to be from {lowest}{unit} to {highest}{unit}")?;
                part.map_or(Ok(()), |part| write!(f, " for the part {part}"))
            }
        }
    }
}

/// What stands after a figure that has a physical unit. A duration says its unit itself.
struct Unit<'a>(&'a Declaration);

impl fmt::Display for Unit<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.unit.map_or(Ok(()), |unit| write!(f, " {unit}"))
    }
}

impl Error for Refused {}
