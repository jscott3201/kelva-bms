//! Why a case that could be read cannot be run.

use std::error::Error;
use std::fmt;

use super::PLANT;
use crate::{Fault, Kind, Part};

/// Why the gate plant does not run a case, and for which item of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// What is wrong.
    pub name: RefusalName,
    /// The JSON Pointer of the item: `/source`, `/clock`, one of `/equipment` or `/faults`, or `/readings`.
    pub pointer: String,
    /// The line on which the item begins, from 1.
    pub line: usize,
    /// Why, in words for a person. A text of the file in it is one line, because the reader took it.
    pub reason: String,
    /// The fault, when it is about one.
    pub fault: Option<Box<FaultOfACase>>,
}

/// What the format wants to be told of a fault that is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaultOfACase {
    /// Its id in the case.
    pub id: String,
    /// Its part as the file has it, so `all_points` for a whole device.
    pub part: String,
    /// What goes wrong with the part.
    pub kind: Kind,
    /// The name of the plant that cannot apply it.
    pub plant: &'static str,
}

impl Refusal {
    pub(super) fn new(
        name: RefusalName,
        pointer: impl Into<String>,
        line: usize,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            name,
            pointer: pointer.into(),
            line,
            reason: reason.into(),
            fault: None,
        }
    }

    /// For fault `number` of the case, which the plant cannot apply.
    pub(super) fn of_a_fault(number: usize, fault: &Fault, reason: String) -> Self {
        let pointer = format!("/faults/{number}");
        let part = match &fault.part {
            Part::AllPoints => "all_points",
            Part::Named(name) => name,
        };
        Self {
            fault: Some(Box::new(FaultOfACase {
                id: fault.id.clone(),
                part: part.to_owned(),
                kind: fault.kind,
                plant: PLANT,
            })),
            ..Self::new(RefusalName::CannotApply, pointer, fault.line, reason)
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}, {}: {}: ", self.line, self.pointer, self.name)?;
        if let Some(fault) = &self.fault {
            let (id, part, kind) = (&fault.id, &fault.part, fault.kind.word());
            write!(f, "fault {id}, {kind} on {part}, on {}: ", fault.plant)?;
        }
        f.write_str(&self.reason)
    }
}

impl Error for Refusal {}

/// What is wrong with a case for a plant, by the names that the format has for a runner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusalName {
    /// The case is for another plant, version, weather or equipment, or is a recorded one.
    PlantMismatch,
    /// The plant has no values at the times of the case.
    CannotRunClock,
    /// The plant has no input for a fault or a changed reading, or does not take its size or its time.
    CannotApply,
}

impl RefusalName {
    /// Its spelling in the format, such as `cannot-apply`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::PlantMismatch => "plant-mismatch",
            Self::CannotRunClock => "cannot-run-clock",
            Self::CannotApply => "cannot-apply",
        }
    }
}

impl fmt::Display for RefusalName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}
