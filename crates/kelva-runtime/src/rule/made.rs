//! An engine that was made from a program, and whether it is the program's.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::trust::Reading;
use kelva_points::point::Kind;
use oce_api::{Engine, EngineStateSnapshot, FrameSlots, OcError, ValueType};

use super::{Port, Program, kind_of};
use crate::boundary::{contain, drop_inside, keep};
use crate::snapshot::{Checked, Refusal};
#[cfg(test)]
use crate::tests::faults::{Faults, Place};

/// An engine that is the program's, and the order of its inputs and outputs.
pub(crate) struct Made {
    pub(crate) engine: RunEngine,
    pub(crate) slots: FrameSlots,
}

/// An engine with the state of one run.
///
/// Its drop is work for its instance and can panic, so it has to be [inside](crate::boundary). A test can make it panic
/// from the moment that there is an engine.
pub(crate) struct RunEngine {
    engine: Engine,
    /// The last frame that it accepted for its instance. It goes with the engine, so nobody finds that of another run. One
    /// that was [restored](Program::restore) has none until it has run a frame itself.
    pub(crate) accepted: Option<Accepted>,
    /// That there is this one more. It goes with the engine, also when dropping the engine panics.
    _counts: Arc<()>,
    #[cfg(test)]
    faults: Arc<Faults>,
}

/// A frame that an engine accepted.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Accepted {
    /// The instant of the grid that it ran for.
    pub(crate) instant: u64,
    /// The time that the program was told.
    pub(crate) engine_time: Duration,
    /// The first reading of the clock that the frame took, before it copied its inputs.
    pub(crate) looked: Reading,
}

impl Deref for RunEngine {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.engine
    }
}

impl DerefMut for RunEngine {
    fn deref_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }
}

#[cfg(test)]
impl Drop for RunEngine {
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
        #[cfg(test)]
        self.faults.refuse().map_err(NoEngine::Refused)?;
        let engine = RunEngine {
            engine: self.seed.fresh_engine().map_err(NoEngine::Refused)?,
            accepted: None,
            _counts: Arc::clone(&self.engines),
            #[cfg(test)]
            faults: Arc::clone(&self.faults),
        };
        // From here on there is an engine, and no panic may drop it while it unwinds.
        let (engine, slots) = keep(engine, |engine| {
            let slots = engine.frame_slots().map_err(NoEngine::Refused)?;
            #[cfg(test)]
            self.faults.meet(Place::Compare);
            match self.other_output(&slots) {
                Some(difference) => Err(NoEngine::OtherOutputs(difference)),
                None => Ok(slots),
            }
        });
        let slots = slots?;
        Ok(Made { engine, slots })
    }

    /// Makes an engine that goes on from `snapshot`. Its next frame has to be told a later time than
    /// [that](Checked::engine_time) of the snapshot.
    ///
    /// All of it is inside a [boundary](crate::boundary), and a panic is a refusal too. After one nothing is left of the
    /// engine, so whoever wants to go on [makes](Self::make) a fresh one.
    ///
    /// # Errors
    ///
    /// [`Refusal::RefusedByEngine`], and it is of no use to try the same snapshot again.
    pub(crate) fn restore(&self, snapshot: Checked) -> Result<Made, Refusal> {
        const PANICKED: &str = "it panicked";
        let refused = |why: String| Refusal::RefusedByEngine(why);
        let made = contain(|| self.make()).map_err(|_| refused(PANICKED.to_owned()))?;
        let mut made = made.map_err(|why| refused(why.to_string()))?;
        let restored = contain(|| {
            #[cfg(test)]
            self.faults.meet(Place::Restore);
            let state = EngineStateSnapshot::from_bytes(&snapshot.state);
            let state = state.map_err(|error| error.to_string())?;
            let restored = made.engine.restore_state(&state);
            restored.map_err(|error| error.to_string())?;
            let last = made.engine.last_frame_time();
            if last == Some(snapshot.engine_time().as_secs_f64()) {
                Ok(())
            } else {
                Err(format!("its last frame is another one, at {last:?}"))
            }
        });
        match restored.unwrap_or_else(|_| Err(PANICKED.to_owned())) {
            Ok(()) => Ok(made),
            Err(why) => {
                let _ = drop_inside(made);
                Err(refused(why))
            }
        }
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
