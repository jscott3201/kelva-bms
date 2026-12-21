//! The outputs of a frame that the engine accepted, read only when they fit the program.
//!
//! The engine promises one value for each output of the program, in the order of its slots, each of the
//! type that the output had at load. The instance does not take that on trust: an answer of another shape
//! would otherwise be read in part, or end the scan thread with a panic, and in v0.1 a part that ends
//! stops the node. So the answer is checked whole before anything of it is read. One that does not fit
//! is refused like a frame that the engine refused.

use std::fmt;
use std::sync::Arc;

use kelva_points::point::Kind;
use kelva_points::sample::Value;
use oce_api::ValueType;

use crate::frame::Output;
use crate::rule::Port;

/// The outputs of an accepted frame, by the program's names and in its order, and the value of `yFault`.
#[derive(Debug, PartialEq)]
pub(super) struct Read {
    pub(super) outputs: Vec<Output>,
    pub(super) fault: bool,
}

/// How an answer of the engine does not fit the program that it ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Misfit {
    /// The engine gave fewer values than the program has outputs. `missing` is the first output, in the
    /// program's order, that has none.
    TooFew {
        missing: Arc<str>,
        given: usize,
        declared: usize,
    },
    /// The engine gave more values than the program has outputs. `last` is the program's last output.
    TooMany {
        last: Option<Arc<str>>,
        given: usize,
        declared: usize,
    },
    /// The value given for `output` is not of the type that the output had at load.
    OtherType {
        output: Arc<str>,
        came: ValueType,
        declared: Kind,
    },
    /// The program's `yFault` is not among its outputs, or is not on or off. Load refuses such a program,
    /// so this says that the host's record of the program is wrong.
    NoFault,
}

/// Reads an answer of the engine for a program with these `ports`, in which `yFault` is `ports[fault]`.
///
/// `given` is how many values the engine gave, and `value(slot)` the value of a slot: `None` past the
/// end. The count is checked first and then the type of each value, and nothing is read before both
/// hold.
///
/// # Errors
///
/// [`Misfit`] for the first thing that does not fit, with the output it concerns.
pub(super) fn read<'v>(
    ports: &[Port],
    fault: usize,
    given: usize,
    value: impl Fn(usize) -> Option<&'v oce_api::Value>,
) -> Result<Read, Misfit> {
    let declared = ports.len();
    if let Some(missing) = ports.get(given) {
        return Err(Misfit::TooFew {
            missing: Arc::clone(&missing.name),
            given,
            declared,
        });
    }
    if given > declared {
        return Err(Misfit::TooMany {
            last: ports.last().map(|port| Arc::clone(&port.name)),
            given,
            declared,
        });
    }
    let mut outputs = Vec::with_capacity(declared);
    for (slot, port) in ports.iter().enumerate() {
        let value = match (port.kind, value(slot)) {
            (Kind::Boolean, Some(oce_api::Value::Boolean(on))) => Value::Boolean(*on),
            (Kind::Number, Some(oce_api::Value::Real(number))) => Value::Number(*number),
            (declared, Some(came)) => {
                return Err(Misfit::OtherType {
                    output: Arc::clone(&port.name),
                    came: came.value_type(),
                    declared,
                });
            }
            // The engine counted a slot that it has no value for.
            (_, None) => {
                return Err(Misfit::TooFew {
                    missing: Arc::clone(&port.name),
                    given: slot,
                    declared,
                });
            }
        };
        outputs.push(Output {
            name: Arc::clone(&port.name),
            value,
        });
    }
    let fault = match outputs.get(fault).map(|output| &output.value) {
        Some(Value::Boolean(on)) => *on,
        _ => return Err(Misfit::NoFault),
    };
    Ok(Read { outputs, fault })
}

impl fmt::Display for Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // It follows "the engine refused the frame" in the record of the frame.
        f.write_str("its answer does not fit the program: ")?;
        match self {
            Self::TooFew {
                missing,
                given,
                declared,
            } => write!(
                f,
                "{} came for its {}, and none for {missing}",
                Count(*given, "value"),
                Count(*declared, "output")
            ),
            Self::TooMany {
                last: Some(last),
                given,
                declared,
            } => write!(
                f,
                "{} came for its {}, the last of them {last}",
                Count(*given, "value"),
                Count(*declared, "output")
            ),
            Self::TooMany {
                last: None, given, ..
            } => write!(f, "{} came, and it has no output", Count(*given, "value")),
            Self::OtherType {
                output,
                came,
                declared,
            } => write!(
                f,
                "{output} came as {}, and it was {} at load",
                value_type(*came),
                kind(*declared)
            ),
            Self::NoFault => f.write_str("no yFault came that is on or off"),
        }
    }
}

/// A number of things, with the word for one of them: "1 value", "2 values".
struct Count(usize, &'static str);

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(count, word) = *self;
        let plural = if count == 1 { "" } else { "s" };
        write!(f, "{count} {word}{plural}")
    }
}

fn value_type(value_type: ValueType) -> &'static str {
    match value_type {
        ValueType::Real => "a number",
        ValueType::Integer => "an integer",
        ValueType::Boolean => "on or off",
        ValueType::String => "text",
        ValueType::Enum(_) => "one of several states",
    }
}

fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "a number",
        Kind::Boolean => "on or off",
        Kind::Multistate => "one of several states",
        Kind::Text => "text",
    }
}

#[cfg(test)]
mod tests;
