//! An engine that was made from a program, and whether it is the program's.

#[cfg(test)]
use std::sync::Arc;

use kelva_points::point::Kind;
use oce_api::{Engine, FrameSlots, OcError, ValueType};

use super::{Port, Program, kind_of};
use crate::boundary;
#[cfg(test)]
use crate::tests::faults::{Faults, Place};

/// An engine with the state of one run, and the order of its inputs and outputs.
///
/// Its drop is work for its instance and can panic, so it has to be [inside](crate::boundary).
pub(crate) struct Made {
    pub(crate) engine: Engine,
    pub(crate) slots: FrameSlots,
    #[cfg(test)]
    pub(super) faults: Arc<Faults>,
}

#[cfg(test)]
impl Drop for Made {
    fn drop(&mut self) {
        self.faults.meet(Place::Drop);
    }
}

/// Why there is no engine of a program that was checked. It would be so each time.
#[derive(Debug)]
pub(crate) enum NoEngine {
    /// The engine refuses.
    Refused(OcError),
    /// Its outputs are not the program's. The text names the first that is not.
    OtherOutputs(String),
}

impl std::fmt::Display for NoEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(error) => write!(f, "{error}"),
            Self::OtherOutputs(difference) => {
                write!(f, "its outputs are not the program's: {difference}")
            }
        }
    }
}

impl Program {
    /// Makes an engine for an instance, in its first state. It reads nothing and loads nothing: the program was checked
    /// before. It is quick enough for a scan thread (`rule/tests/measures.rs`).
    ///
    /// # Errors
    ///
    /// [`NoEngine`], and it is of no use to try again.
    pub(crate) fn make(&self) -> Result<Made, NoEngine> {
        #[cfg(test)]
        self.faults.meet(Place::Make);
        let (engine, slots) = self.fresh_engine()?;
        Ok(Made {
            engine,
            slots,
            #[cfg(test)]
            faults: Arc::clone(&self.faults),
        })
    }

    /// A new engine for this program, and the order of its inputs and outputs.
    pub(crate) fn fresh_engine(&self) -> Result<(Engine, FrameSlots), NoEngine> {
        #[cfg(test)]
        self.faults.refuse().map_err(NoEngine::Refused)?;
        let engine = self.seed.fresh_engine().map_err(NoEngine::Refused)?;
        let (engine, slots) = boundary::keep(engine, |engine| {
            let slots = engine.frame_slots().map_err(NoEngine::Refused)?;
            match self.other_output(&slots) {
                Some(difference) => Err(NoEngine::OtherOutputs(difference)),
                None => Ok(slots),
            }
        });
        Ok((engine, slots?))
    }

    /// The first output of `slots` that is not this program's in name, type or place, or `None` when all are.
    ///
    /// The outputs of a frame are read by their place, so nothing else would tell when two of one type had changed
    /// places.
    pub(super) fn other_output(&self, slots: &FrameSlots) -> Option<String> {
        let (given, own) = (slots.outputs(), &self.outputs);
        if given.len() != own.len() {
            return Some(format!("there are {}, and not {}", given.len(), own.len()));
        }
        let given = given.iter().zip(slots.output_types());
        let mut pairs = own.iter().zip(given);
        pairs.find_map(|(Port { name, kind }, (path, value_type))| {
            let given = path.strip_prefix(&self.prefix).unwrap_or(path);
            let is_own = given == &**name && kind_of(*value_type) == Some(*kind);
            (!is_own).then(|| {
                let (came, own) = (type_word(*value_type), kind_word(*kind));
                format!("{given}, {came}, is in the place of {name}, {own}")
            })
        })
    }
}

/// What a value of this type is, for a person to read.
pub(crate) const fn type_word(value_type: ValueType) -> &'static str {
    match value_type {
        ValueType::Real => "a number",
        ValueType::Integer => "an integer",
        ValueType::Boolean => "on or off",
        ValueType::String => "text",
        ValueType::Enum(_) => "one of several states",
    }
}

/// The same for the kind that the host knows it as.
pub(crate) const fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Number => "a number",
        Kind::Boolean => "on or off",
        Kind::Multistate => "one of several states",
        Kind::Text => "text",
    }
}
