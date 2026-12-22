//! A fault rule as the library ships it.
//!
//! [`FaultRule::load`] takes a bundle of the library and gives a rule that is ready to be bound to
//! points. The program, the period, the severity and the timers all come from that one bundle, so
//! they belong together. The node adds no logic and no threshold of its own.

mod card;
mod identity;
mod span;

use std::error::Error;
use std::fmt;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kelva_points::point::Kind;
use oce_api::{Engine, FrameSlots, RunSeed, ValueType};
use open_control_library::Bundle;
use serde::Deserialize;

use self::card::Card;
pub use self::identity::{ProgramIdentity, ProgramKey, engine_version};
use crate::continuity::Grid;
use crate::period::Period;

/// The output that every fault rule has, and that its answer comes from.
const FAULT: &str = "yFault";

/// The rules this host may run, each with its outputs beside `yFault`, which only describe a fault.
///
/// A person reads the card before a rule goes in here, because two things that decide how it may run
/// stand in the card as prose and in no field:
///
/// - Whether an output says that the rule cannot judge yet, such as `yWindowValid`. A false `yFault`
///   is then not a clear answer. No output listed here is of that sort.
/// - Whether the program needs the calendar, or only measures how long things last. This host counts
///   every program's time from zero, which only suits the second sort.
const ADMITTED: &[(&str, &[&str])] = &[("AHU-0039", &["yFailToStart", "yUnexpectedRun"])];

/// A fault rule, loaded once and checked. Bind it with [`bind`](Self::bind) to run it.
///
/// Everything in it is fixed. Any number of instances can come from one rule; they share the program
/// and no state.
#[derive(Debug)]
pub struct FaultRule {
    id: String,
    identity: ProgramIdentity,
    program: Arc<Program>,
    grid: Grid,
    settling: Duration,
    severity: Severity,
    timers: Vec<Timer>,
}

/// The program of a rule, checked by the engine, with the names and kinds of what goes in and out.
#[derive(Debug)]
pub(crate) struct Program {
    seed: RunSeed,
    /// In the order in which the engine takes the values.
    pub(crate) inputs: Vec<Port>,
    /// In the order in which the engine gives the values.
    pub(crate) outputs: Vec<Port>,
    /// Where `yFault` is in `outputs`.
    pub(crate) fault: usize,
    /// Set by a test to see what an instance does when it can get no engine.
    #[cfg(test)]
    pub(crate) gives_no_engine: AtomicBool,
}

/// One input or output of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Port {
    pub(crate) name: Arc<str>,
    pub(crate) kind: Kind,
}

/// How serious a rule's card says its fault is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    /// 1 on the card.
    Critical,
    /// 2 on the card.
    High,
    /// 3 on the card.
    Warning,
    /// 4 on the card.
    Info,
}

/// A time that the program of a rule waits for, such as how long a fan may take to prove that it
/// runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timer {
    /// Its name on the card, such as `start_proof_time`.
    pub name: String,
    /// How long it is.
    pub length: Duration,
}

impl FaultRule {
    /// Loads a rule from its bundle: the engine builds and checks the program, the period comes from
    /// the vectors, and the severity and the timers from the card.
    ///
    /// It takes milliseconds and allocates, so it does not belong on a scan thread.
    ///
    /// # Errors
    ///
    /// [`RuleError`] when this host may not run the rule, or when a part of the bundle is not what
    /// the host needs.
    pub fn load(bundle: &Bundle) -> Result<Self, RuleError> {
        let (_, diagnostics) = ADMITTED
            .iter()
            .find(|(id, _)| *id == bundle.id())
            .ok_or_else(|| RuleError::NotAdmitted(bundle.id().to_owned()))?;
        Self::from_parts(
            bundle.id(),
            bundle.graph(),
            bundle.vectors(),
            bundle.card(),
            diagnostics,
        )
    }

    pub(crate) fn from_parts(
        id: &str,
        graph: &[u8],
        vectors: &[u8],
        card: &str,
        diagnostics: &[&str],
    ) -> Result<Self, RuleError> {
        Self::at_period(id, graph, period_of(vectors)?, card, diagnostics)
    }

    /// The rule of these parts, with its frames due at `period`.
    fn at_period(
        id: &str,
        graph: &[u8],
        period: Period,
        card: &str,
        diagnostics: &[&str],
    ) -> Result<Self, RuleError> {
        let grid = Grid::new(period).map_err(|error| RuleError::Cadence(Box::new(error)))?;
        let card = Card::read(card)?;

        let mut engine = Engine::new();
        let (report, _) = engine
            .load_cxf(graph)
            .map_err(|error| RuleError::Program(Box::new(error)))?;
        let prefix = format!("{}.", report.model_id.as_str());

        let timers = card.timers(|parameter| {
            let value = engine.get_param(&format!("{prefix}{parameter}")).ok()?;
            value.as_real().ok()
        })?;
        let content_id = engine
            .content_id()
            .map_err(|error| RuleError::Program(Box::new(error)))?;
        let topology = engine.topology();
        let program = Program::of(engine, &prefix, diagnostics)?;
        let settling = span::of(&topology, &prefix, period)?;
        Ok(Self {
            id: id.to_owned(),
            identity: ProgramIdentity::new(graph, &content_id),
            program: Arc::new(program),
            grid,
            settling,
            severity: card.severity,
            timers,
        })
    }

    /// The id of the rule's bundle, such as `AHU-0039`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What names the rule's program, for a record of what ran.
    #[must_use]
    pub const fn identity(&self) -> &ProgramIdentity {
        &self.identity
    }

    /// The period the rule runs at: the step its vectors were verified at, and no other.
    #[must_use]
    pub const fn period(&self) -> Period {
        self.grid.period()
    }

    /// The severity on the rule's card.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// The rule's times, from its card and in the order of their names. The program holds the same
    /// ones: a card that says otherwise is refused at load.
    #[must_use]
    pub fn timers(&self) -> &[Timer] {
        &self.timers
    }

    /// How long the program in a fresh state must have run before its answer counts: the longest sum of
    /// delays along any one path to `yFault`. Until then a delay may hold back a fault that is there. It
    /// is a whole number of periods, and worked out from the program itself.
    #[must_use]
    pub const fn settling(&self) -> Duration {
        self.settling
    }

    /// The names of the rule's inputs. Each of them needs a point.
    pub fn inputs(&self) -> impl Iterator<Item = &str> {
        self.program.inputs.iter().map(|input| &*input.name)
    }

    pub(crate) const fn grid(&self) -> Grid {
        self.grid
    }

    pub(crate) fn program(&self) -> &Arc<Program> {
        &self.program
    }
}

impl Program {
    /// Takes the loaded program out of `engine`. `prefix` is what every name in it begins with.
    fn of(engine: Engine, prefix: &str, diagnostics: &[&str]) -> Result<Self, RuleError> {
        let name = |path: &str| -> Arc<str> { path.strip_prefix(prefix).unwrap_or(path).into() };
        // The engine gives its seed only once no map of its slots is left.
        let (inputs, outputs) = {
            let slots = engine
                .frame_slots()
                .map_err(|error| RuleError::Program(Box::new(error)))?;
            let inputs = slots
                .inputs()
                .iter()
                .map(|input| port(name(&input.path), input.value_type))
                .collect::<Result<Vec<_>, _>>()?;
            let outputs = slots
                .outputs()
                .iter()
                .zip(slots.output_types())
                .map(|(path, &value_type)| port(name(path), value_type))
                .collect::<Result<Vec<_>, _>>()?;
            (inputs, outputs)
        };
        for output in &outputs {
            if &*output.name != FAULT && !diagnostics.contains(&&*output.name) {
                return Err(RuleError::UnknownOutput(output.name.to_string()));
            }
        }
        let fault = outputs
            .iter()
            .position(|output| &*output.name == FAULT && output.kind == Kind::Boolean)
            .ok_or(RuleError::NoFaultOutput)?;
        let seed = engine
            .into_run_seed()
            .map_err(|(_, error)| RuleError::Program(Box::new(error)))?;
        Ok(Self {
            seed,
            inputs,
            outputs,
            fault,
            #[cfg(test)]
            gives_no_engine: AtomicBool::new(false),
        })
    }

    /// A new engine for this program, in its first state, and the order of its inputs and outputs.
    pub(crate) fn fresh_engine(&self) -> Result<(Engine, FrameSlots), oce_api::OcError> {
        #[cfg(test)]
        if self.gives_no_engine.load(Ordering::Relaxed) {
            // The engine's own refusal of a program that is no program.
            Engine::new().load_cxf(b"")?;
        }
        let engine = self.seed.fresh_engine()?;
        let slots = engine.frame_slots()?;
        Ok((engine, slots))
    }
}

fn port(name: Arc<str>, value_type: ValueType) -> Result<Port, RuleError> {
    let kind = match value_type {
        ValueType::Real => Kind::Number,
        ValueType::Boolean => Kind::Boolean,
        _ => return Err(RuleError::UnsupportedType(name.to_string())),
    };
    Ok(Port { name, kind })
}

/// Reads the step at which the rule's vectors were verified. The rest of the file is the library's.
fn period_of(vectors: &[u8]) -> Result<Period, RuleError> {
    #[derive(Deserialize)]
    struct Vectors {
        clock: VectorClock,
    }
    #[derive(Deserialize)]
    struct VectorClock {
        step_s: f64,
    }
    let vectors: Vectors =
        serde_json::from_slice(vectors).map_err(|error| RuleError::Vectors(Box::new(error)))?;
    let step = vectors.clock.step_s;
    Period::for_fault_rule(step).ok_or(RuleError::NoSuchPeriod(step))
}

/// Why a bundle does not give a rule that this host can run.
#[derive(Debug)]
pub enum RuleError {
    /// Nobody has checked yet that this host runs the rule as its card asks. The id is the bundle's.
    NotAdmitted(String),
    /// The engine refuses the program.
    Program(Box<dyn Error + Send + Sync>),
    /// The program has an input or output that is neither a number nor on and off.
    UnsupportedType(String),
    /// The program has an output that the host does not know the meaning of. It may say that the rule
    /// cannot judge, and then no answer of the rule would be safe to read.
    UnknownOutput(String),
    /// The program has no `yFault` that is on or off.
    NoFaultOutput,
    /// This block or port stands on a path to `yFault`, and nobody can say for how long it holds back a
    /// fault in a fresh program: it averages, samples, counts, is in a loop, or nothing is known to feed
    /// it. The host would not know from when on a clear answer may be believed.
    NoKnownSpan(String),
    /// The vector file does not say at what step it was verified.
    Vectors(Box<dyn Error + Send + Sync>),
    /// The vectors were verified at a step, in seconds, that the host does not run.
    NoSuchPeriod(f64),
    /// The engine can build no cadence of the rule's period, so that nothing could say whether its frames
    /// follow one another. No period that the host runs is one of those.
    Cadence(Box<dyn Error + Send + Sync>),
    /// The card cannot be read. The text says what is wrong with it.
    Card(String),
    /// The card gives this timer a length that the program does not have.
    CardDisagrees(String),
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAdmitted(id) => write!(f, "this host has not been checked to run {id}"),
            Self::Program(_) => write!(f, "the engine refuses the rule's program"),
            Self::UnsupportedType(name) => {
                write!(f, "{name} of the rule is neither a number nor on and off")
            }
            Self::UnknownOutput(name) => {
                write!(
                    f,
                    "the host does not know what the rule's output {name} means"
                )
            }
            Self::NoFaultOutput => write!(f, "the rule has no output {FAULT} that is on or off"),
            Self::NoKnownSpan(name) => write!(
                f,
                "nobody can say for how long the rule holds back a fault at {name}"
            ),
            Self::Vectors(_) => write!(f, "the rule's vector file cannot be read"),
            Self::NoSuchPeriod(step) => write!(
                f,
                "the rule was verified at a step of {step} s, which the host does not run"
            ),
            Self::Cadence(_) => write!(f, "the engine has no cadence for the rule's period"),
            Self::Card(wrong) => write!(f, "the rule's card cannot be read: {wrong}"),
            Self::CardDisagrees(timer) => write!(
                f,
                "the rule's card and its program do not give {timer} the same length"
            ),
        }
    }
}

impl Error for RuleError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Program(source) | Self::Vectors(source) | Self::Cadence(source) => {
                Some(&**source)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod other_bundles;
#[cfg(test)]
mod tests;
