//! Which point feeds which input of a rule, and what the input demands of it.
//!
//! An [`InputBinding`] is a record that a person or a file can write. [`FaultRule::bind`] checks the
//! records against the rule and the points, and gives a [`BoundRule`]. What does not fit is refused
//! there, with the name of the input, and not when the rule runs.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::digest::Digest;
use kelva_base::id::PointId;
use kelva_points::point::{Accepts, Kind, Point, PointUnit};
use kelva_points::table::LatestValues;
use kelva_points::text::FieldText;
use oce_cadence::MaxGap;

use crate::author::Author;
use crate::continuity::{Grid, longest_silence};
use crate::rule::{FaultRule, Port, Program, RestartClass};

/// One input of a rule and the point that feeds it.
///
/// An input that does not pass the checks holds the frame: the program does not run and nothing is
/// put in the place of the value.
#[derive(Clone, Debug, PartialEq)]
pub struct InputBinding {
    /// The name of the input in the rule's program.
    pub input: String,
    /// The point that feeds it.
    pub point: PointId,
    /// What the program takes the input's numbers to be in. `None` for a number without a unit, and
    /// for an input that is on or off. It must be what the point's numbers are in: nothing is
    /// converted yet (AIO-179).
    pub unit: Option<PointUnit>,
    /// How old a value may be, when the program needs a younger one than the point promises. A value
    /// is usable while its age is less than this. It can shorten the point's stale-after and never
    /// lengthen it. `None` leaves the point's own.
    pub max_age: Option<Duration>,
    /// The numbers the program may see, both ends included. It can narrow the point's declared range
    /// and never widen it. `None` leaves the point's own.
    pub range: Option<RangeInclusive<f64>>,
    /// What happens when the device reports a fault of the point.
    pub device_fault: DeviceFault,
    /// What happens when the device says that the point is out of service.
    pub out_of_service: OutOfService,
}

impl InputBinding {
    /// Binds `input` to `point` with nothing but the defaults: no unit, the point's own age limit and
    /// range, a device fault holds, and an input out of service passes.
    #[must_use]
    pub fn new(input: impl Into<String>, point: PointId) -> Self {
        Self {
            input: input.into(),
            point,
            unit: None,
            max_age: None,
            range: None,
            device_fault: DeviceFault::default(),
            out_of_service: OutOfService::default(),
        }
    }
}

/// What an input does when the device reports a fault of its point.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum DeviceFault {
    /// The input holds the frame.
    #[default]
    Hold,
    /// The value goes to the program. It is for a rule that judges the sensor itself.
    Pass {
        /// Why, in the words of whoever decided it. Without a letter or a digit it is refused.
        reason: FieldText,
        /// Who approved it.
        approved_by: Author,
    },
}

/// What an input does when the device says that its point is out of service, so that the value may
/// have been set by hand and not measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutOfService {
    /// The value goes to the program, and the frame is marked.
    #[default]
    Pass,
    /// The input holds the frame.
    Hold,
}

/// A rule with a point for each of its inputs, ready to run. It never changes.
#[derive(Clone, Debug)]
pub struct BoundRule {
    /// The id of the rule, for the log and for the instance's [offset](crate::offset).
    pub(crate) id: String,
    pub(crate) program: Arc<Program>,
    /// When its frames are due.
    pub(crate) grid: Grid,
    /// See [`FaultRule::settling`].
    pub(crate) settling: Duration,
    /// Whether it may go on after a start of the node.
    pub(crate) restart_class: RestartClass,
    /// In the order of the program's inputs.
    pub(crate) inputs: Vec<BoundInput>,
}

/// One input of a bound rule.
#[derive(Clone, Debug)]
pub(crate) struct BoundInput {
    pub(crate) name: Arc<str>,
    pub(crate) kind: Kind,
    pub(crate) binding: InputBinding,
    /// What the point is bound to. `None` until somebody [says it](BoundRule::with_basis).
    pub(crate) basis: Option<Digest>,
    /// The age limit that is in force: the binding's own, or the point's.
    pub(crate) age_limit: Duration,
    /// The same for the range. `None` when neither has one.
    pub(crate) range: Option<RangeInclusive<f64>>,
    /// How long the input may be silent, when that is longer than a period of the rule.
    pub(crate) longest_silence: Option<MaxGap>,
}

impl FaultRule {
    /// Binds the rule to the points of one piece of equipment. `points` is the table that the rule
    /// will read.
    ///
    /// # Errors
    ///
    /// [`BindingError`] for the first input that does not fit, with what is wrong with it.
    pub fn bind(
        &self,
        inputs: impl IntoIterator<Item = InputBinding>,
        points: &LatestValues,
    ) -> Result<BoundRule, BindingError> {
        let program = self.program();
        let mut bindings: Vec<InputBinding> = inputs.into_iter().collect();
        let mut named = BTreeSet::new();
        for binding in &bindings {
            let refuse = |cause| Err(BindingError::new(&binding.input, cause));
            if !program
                .inputs
                .iter()
                .any(|port| *port.name == binding.input)
            {
                return refuse(BindingCause::NoSuchInput);
            }
            if !named.insert(binding.input.as_str()) {
                return refuse(BindingCause::BoundTwice);
            }
        }
        // The order of the inputs is settled here, once.
        let mut inputs: Vec<BoundInput> = Vec::with_capacity(program.inputs.len());
        for port in &program.inputs {
            let refuse = |cause| BindingError::new(&port.name, cause);
            let at = bindings
                .iter()
                .position(|binding| binding.input == *port.name)
                .ok_or_else(|| refuse(BindingCause::NotBound))?;
            let binding = bindings.swap_remove(at);
            let reading = points
                .read(binding.point)
                .map_err(|_| refuse(BindingCause::NoSuchPoint(binding.point)))?;
            check(port, &binding, reading.point()).map_err(refuse)?;
            // The binding's own is never the longer one.
            let age_limit = binding.max_age.unwrap_or(reading.point().stale_after);
            let longest_silence = longest_silence(age_limit, self.grid().period())
                .map_err(|_| refuse(BindingCause::AgeLimit))?;
            let mut before = inputs.iter();
            if let Some(other) = before.find(|other| other.binding.point == binding.point) {
                return Err(refuse(BindingCause::SamePoint {
                    other: other.name.to_string(),
                    point: binding.point,
                }));
            }
            let range = binding.range.clone().or_else(|| declared(reading.point()));
            inputs.push(BoundInput {
                name: Arc::clone(&port.name),
                kind: port.kind,
                binding,
                basis: None,
                age_limit,
                range,
                longest_silence,
            });
        }
        Ok(BoundRule {
            id: self.id().to_owned(),
            program: Arc::clone(program),
            grid: self.grid(),
            settling: self.settling(),
            restart_class: self.restart_class(),
            inputs,
        })
    }
}

impl BoundRule {
    /// The id of the rule in the library, such as `AHU-0039`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The rule's inputs, in the order of the program: the order of
    /// [`Frame::inputs`](crate::frame::Frame::inputs).
    pub fn inputs(&self) -> impl Iterator<Item = &InputBinding> {
        self.inputs.iter().map(|input| &input.binding)
    }

    /// The same rule, which knows what each of its points is bound to: the thing that the values come from. `basis` gives
    /// one digest of that for a point, and nobody here looks into it.
    ///
    /// It is part of the [name](crate::snapshot::InstanceName) of the instance, and of no record. So the rule starts fresh
    /// when one of its points was bound to another thing at the last stop. It always does when `basis` gives `None` for one
    /// of them, and when nobody calls this.
    #[must_use]
    pub fn with_basis(mut self, basis: impl Fn(PointId) -> Option<Digest>) -> Self {
        for input in &mut self.inputs {
            input.basis = basis(input.binding.point);
        }
        self
    }
}

/// The range that the point declares.
fn declared(point: &Point) -> Option<RangeInclusive<f64>> {
    match &point.accepts {
        Accepts::Number { range, .. } => range.clone(),
        _ => None,
    }
}

fn check(port: &Port, binding: &InputBinding, point: &Point) -> Result<(), BindingCause> {
    if point.kind() != port.kind {
        return Err(BindingCause::WrongKind {
            input: port.kind,
            point: point.kind(),
        });
    }
    if point.unit() != binding.unit {
        return Err(BindingCause::WrongUnit {
            input: binding.unit,
            point: point.unit(),
        });
    }
    if let Some(max_age) = binding.max_age
        && (max_age.is_zero() || max_age > point.stale_after)
    {
        return Err(BindingCause::AgeLimit);
    }
    if let Some(range) = &binding.range {
        let Accepts::Number { range: widest, .. } = &point.accepts else {
            return Err(BindingCause::Range);
        };
        let has_ends = range.start().is_finite() && range.end().is_finite() && !range.is_empty();
        let fits = widest
            .as_ref()
            .is_none_or(|widest| widest.contains(range.start()) && widest.contains(range.end()));
        if !has_ends || !fits {
            return Err(BindingCause::Range);
        }
    }
    if let DeviceFault::Pass { reason, .. } = &binding.device_fault
        && !says_something(reason)
    {
        return Err(BindingCause::NoReason);
    }
    Ok(())
}

/// Whether a reason has a letter or a digit.
pub(crate) fn says_something(reason: &FieldText) -> bool {
    reason.as_str().contains(char::is_alphanumeric)
}

/// Why a rule cannot be bound as asked.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingError {
    /// The name of the input.
    pub input: String,
    /// What is wrong with it.
    pub cause: BindingCause,
}

impl BindingError {
    fn new(input: &str, cause: BindingCause) -> Self {
        Self {
            input: input.to_owned(),
            cause,
        }
    }
}

/// What is wrong with the binding of one input.
#[derive(Clone, Debug, PartialEq)]
pub enum BindingCause {
    /// The rule has no input with this name.
    NoSuchInput,
    /// The input is bound more than once.
    BoundTwice,
    /// Nothing feeds the input, and every input of a rule is needed.
    NotBound,
    /// The table has no such point.
    NoSuchPoint(PointId),
    /// The point feeds another input of the rule as well. A rule that compares a point with itself finds
    /// no difference, and would say that all is well for ever.
    SamePoint {
        /// The name of the other input.
        other: String,
        /// The point that feeds both.
        point: PointId,
    },
    /// The point's values are of another kind than the input's.
    WrongKind {
        /// The kind the program takes.
        input: Kind,
        /// The kind of the point's values.
        point: Kind,
    },
    /// The point's numbers are in another unit than the input's, or one of the two is an absolute
    /// reading and the other a difference.
    WrongUnit {
        /// What the binding says the program takes.
        input: Option<PointUnit>,
        /// What the point's numbers are in.
        point: Option<PointUnit>,
    },
    /// The age limit is zero, or longer than the point's stale-after.
    AgeLimit,
    /// The range is empty, has an end that is not a finite number, reaches outside the point's
    /// declared range, or stands on an input that is not a number.
    Range,
    /// The input passes a device fault and no reason is given.
    NoReason,
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the input {:?} cannot be bound: ", self.input)?;
        match &self.cause {
            BindingCause::NoSuchInput => write!(f, "the rule has no such input"),
            BindingCause::BoundTwice => write!(f, "it is bound more than once"),
            BindingCause::NotBound => write!(f, "no point feeds it"),
            BindingCause::NoSuchPoint(point) => write!(f, "the table has no point {point}"),
            BindingCause::SamePoint { other, point } => {
                write!(f, "the point {point} feeds the input {other:?} as well")
            }
            BindingCause::WrongKind { input, point } => {
                write!(f, "it takes {input:?} and the point gives {point:?}")
            }
            BindingCause::WrongUnit { input, point } => {
                write!(f, "it takes {input:?} and the point gives {point:?}")
            }
            BindingCause::AgeLimit => write!(
                f,
                "its age limit is zero or longer than the point's stale-after"
            ),
            BindingCause::Range => write!(
                f,
                "its range is not one of finite numbers inside the point's declared range"
            ),
            BindingCause::NoReason => write!(f, "it passes a device fault without a reason"),
        }
    }
}

impl Error for BindingError {}

#[cfg(test)]
mod tests;
