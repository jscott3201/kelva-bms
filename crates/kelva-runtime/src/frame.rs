//! What one frame of an instance gives.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;

use crate::offset::Offset;
use crate::restart::Decided;

/// The record of one frame: its answer, when it was, and what it ran on.
///
/// There is one for each frame that came due and was looked at, whether the program ran or not. A
/// frame that was missed has none: the next record counts it in [`skipped`](Self::skipped). An instant that comes
/// [too soon](crate::restart) for a program that goes on from a stored state is no frame at all. It has none and is not
/// missed, and the next record counts it in [`left_out`](Self::left_out).
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The run of the program that the frame belongs to.
    pub run: Run,
    /// The place of the frame in its run. The first is 0.
    ///
    /// While an input is held there is no new run yet, and the frames count on in the old one. Those of
    /// an instance that has not run yet count from its first instant.
    pub number: u64,
    /// The time that the program was told, or would have been if it had run. It is zero at
    /// [`Run::origin`] and says nothing about the time of day.
    ///
    /// For a frame that is no more than a quarter of the period late it is exactly `number` periods. A
    /// later one is no observation of its instant, and it is told when it really ran: `number` periods
    /// and [`late_by`](Self::late_by). In a held frame it counts on in the old run, as `number` does,
    /// and no program was told it.
    ///
    /// A [restored](RunStart::Restored) run goes on in the time of its state. All of its frames have as many periods more as
    /// the program had by then, with one for the first of them.
    pub engine_time: Duration,
    /// When the frame was due, on the monotonic clock.
    pub due: MonotonicTime,
    /// The reading of the clock right after the inputs were copied: they show nothing later. Its
    /// monotonic time is at or after [`due`](Self::due), and its civil time is the label for a record
    /// that a person reads. A person or a time sync can set the civil clock, so no other time here
    /// follows from it.
    pub read_at: Moment,
    /// How many frames came due and were missed since the last that was looked at. They are never made
    /// up for.
    pub skipped: u64,
    /// How many instants since the last frame, or since the start, came too soon for a stored state. So whoever compares when
    /// two frames were due does not take them for missed.
    pub left_out: u64,
    /// The answer.
    pub answer: Answer,
    /// Whether the program ran and nothing was lost since the frame before it in the same run. It is what
    /// the engine's [tracker](crate::continuity) said of the frame. The first frame of a run has none
    /// before it, so it is continuous when it is on time; [`Run::cause`] says what ended the run before.
    pub continuous: bool,
    /// Whether the program ran on a value that the device says is out of service, and that may have
    /// been set by hand. False when the program did not run.
    pub out_of_service_input: bool,
    /// Every input as the frame saw it, in the order of the program. When the gate panicked these are the ones that it had
    /// read by then, and a parked instance reads none.
    pub inputs: Vec<InputRecord>,
    /// Every output the program gave, `yFault` among them. Empty when the program did not run, and when
    /// its answer did not fit the program: no frame has only some of them.
    pub outputs: Vec<Output>,
}

impl Frame {
    /// How long after the frame was due its inputs had been copied. It can be more than a period, when
    /// the thread was held up while it copied them.
    #[must_use]
    pub fn late_by(&self) -> Duration {
        let read_at = self.read_at.monotonic();
        read_at.checked_duration_since(self.due).unwrap_or_default()
    }

    /// The value of the output with this name. `None` when the program did not run, or has no such
    /// output.
    #[must_use]
    pub fn output(&self, name: &str) -> Option<&Value> {
        self.outputs
            .iter()
            .find(|output| &*output.name == name)
            .map(|output| &output.value)
    }
}

/// One run of a program, from a fresh state on or from a stored one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// The first run of an instance is 1. A number higher than in the record before means that another run began: the
    /// program started fresh, or it went on from a stored state after frames that could not run.
    pub number: u64,
    /// Why the run began.
    pub cause: RunStart,
    /// Where in its period the instance runs. It is the same in every run of an instance, and in every instance
    /// of the same rule on the same equipment. No time of the program has it in it.
    pub offset: Offset,
    /// When its first frame was due. The time of the program counts from here, on from that of its state when it is a
    /// [restored](RunStart::Restored) one.
    pub origin: MonotonicTime,
    /// The reading of the clock at which it began. The first run begins with its instance, so up to a period
    /// before [`origin`](Self::origin). Every other one begins in its first frame, and so does a restored one.
    pub began: Moment,
    /// What the start of the node [decided](crate::restart) about the state that the stop before it had stored. The first run
    /// with a frame that the engine accepted has it from that frame on. It is `None` before that, and in every later run.
    pub decided: Option<Decided>,
}

/// Why a run of a program began. In every one but a restored one the program is in a fresh state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStart {
    /// The instance started.
    Load,
    /// The instance started after an orderly stop in which it had missed nothing, and the program goes on from the state that
    /// it had then.
    Restored,
    /// The inputs passed the gate again after they had not, or for the first time.
    InputsBack,
    /// At least one instant since the last accepted frame has no accepted frame: it was missed, or its
    /// frame was refused.
    FrameMissed,
    /// The frame came more than a quarter of the period late, or the one before it did, and none was missed
    /// between them. A late frame runs by itself, and no run goes on from it.
    FrameLate,
    /// The clock that the frames are due on lost time, as when the machine under the node was paused. It
    /// was reported, and is given here also when an input was held since. Or the instance found itself that time went back,
    /// which nobody had reported. The log has an error for that.
    ClockStep,
    /// The rule had no new reading of an input for longer than the input may be silent, or its subscription lapsed. It is
    /// given here also when the rule had to wait for a new reading since. An input that the gate held because its value
    /// was stale is no gap: the run that begins when it is back says [`InputsBack`](Self::InputsBack).
    InputGap,
    /// The run before it ended in a panic, or an engine did while it was made. It is given here also when an input was
    /// held since. The text of the panic is in the log.
    Panicked,
    /// Something else was lost, which has no word of its own here.
    NotContinuous,
}

impl RunStart {
    /// The one of two causes that a run gives when both hold.
    pub(crate) const fn or_before(self, other: Self) -> Self {
        if other.place() < self.place() {
            other
        } else {
            self
        }
    }

    /// The order in which causes are given, the lowest first.
    const fn place(self) -> u8 {
        match self {
            // It has to be told, however long the inputs stay away.
            Self::Panicked => 0,
            Self::ClockStep => 1,
            Self::InputGap => 2,
            // Whatever ended the run before, nothing could run until now because of the inputs.
            Self::InputsBack => 3,
            // Never both: the trackers say which it was.
            Self::FrameMissed | Self::FrameLate => 4,
            Self::NotContinuous => 5,
            // An instance that has not run yet lost nothing.
            Self::Load | Self::Restored => 6,
        }
    }
}

/// What a fault rule says in one frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The program ran, for long enough to be sure, and `yFault` is on.
    Fault,
    /// The program ran, for long enough to be sure, and `yFault` is off.
    Clear,
    /// Nobody knows. It is never to be shown or counted as clear.
    NotEvaluated(NotEvaluated),
}

/// Why a frame has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotEvaluated {
    /// The instance is not running yet.
    NotRunning(NotRunning),
    /// An input did not pass the gate. The instance is holding, and tries again at the next frame. What
    /// the program remembered is gone: it starts fresh once the inputs are back. A frame that found a step of the clock
    /// which nobody reported says this too, although every input passed: each has to be read again, and this is the first.
    InputHeld(HeldInput),
    /// The program ran, and since it started fresh it has not run for as long as its delays can take
    /// [together](crate::rule::FaultRule::settling). It may hold back a fault that is there. A frame that
    /// was too late to count for its instant says this too, and so does the first one after a
    /// [restore](RunStart::Restored), however long the program had run. The record has the outputs.
    Restarted,
    /// The engine refused the frame and changed nothing, or it gave an answer that does not fit the
    /// program: more or fewer values than the program has outputs, or one of another type than its output
    /// had at load. Nothing of such an answer is read. Either way the frame was not accepted: the instance
    /// is holding, and starts fresh at the next frame that has its inputs. The text is the engine's error,
    /// or it names the output that did not fit and what came.
    EngineRefused(String),
}

/// Why an instance does not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRunning {
    /// Its engine is not there yet, the first one or the one after a panic. The [loader](crate::loader) makes it.
    /// The frame that panicked says this too.
    Loading,
    /// Not every input has passed the gate once since the instance started.
    Warming {
        /// The first input that has not.
        waiting_for: HeldInput,
        /// Whether it has taken five minutes or more since the first instant, and is to be reported as unable
        /// to start. It keeps trying.
        overdue: bool,
    },
    /// It is parked, and runs nothing.
    Parked(Parked),
}

/// Why an instance is parked.
///
/// None of these ends by itself: the instance runs again when the node starts again, and then as a new one. After
/// [`EngineBuildStalled`](Self::EngineBuildStalled) that one is parked again when its program hangs the loader again, and
/// after [`ProgramUnreadable`](Self::ProgramUnreadable) for as long as the store is as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parked {
    /// The times of the instance are wrong. The engine has no place for the time of a frame, so the clock is wrong or the
    /// first instant of the run is. Or time went back for the instance a second time within an hour, and nobody had
    /// reported a step of the clock. The text is the engine's, or the node's where the engine has none.
    ClockOutOfRange(String),
    /// It panicked for a second time within an hour. The texts of the panics are in the log.
    Panicked,
    /// The engine refuses to be made from the program, which had been checked, or its outputs are not the program's. The
    /// text is the engine's, or it names the first output that is another.
    EngineNotBuilt(String),
    /// The loader hung or ended while it made an engine of this revision of the program, for this instance or for another.
    /// No engine of it is made any more, by a loader or on a scan thread. An instance that has its engine goes on until it
    /// needs another.
    EngineBuildStalled,
    /// The store has the program, and what it has cannot be read: the program, its revision, or what belongs to that. So
    /// nobody could say later what ran. The instance is parked from its start, and the log of the node says what cannot be
    /// read.
    ProgramUnreadable,
}

/// The input that held a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldInput {
    /// Its name in the rule's program. When several inputs are held it is the first of them.
    pub input: Arc<str>,
    /// Why it did not pass.
    pub cause: HoldCause,
}

/// Why an input did not pass the gate. The first that applies is given, in the order here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HoldCause {
    /// The table has no such point.
    NoSuchPoint,
    /// The point is disabled.
    Disabled,
    /// The point's device does not answer.
    Down,
    /// No sample has come yet.
    NeverRead,
    /// The point's last sample is older than the point allows, or it arrived before a [loss](crate::losses) that concerns
    /// the point, so that nobody knows how old it is.
    Stale,
    /// The point's last sample was refused when it came in.
    Bad,
    /// The value is ok for the point, and older than this input allows.
    TooOld,
    /// The device reports a fault of the point.
    DeviceFault,
    /// The device says that the point is out of service, and this input does not take such a value.
    OutOfService,
    /// The value is not of the kind that the program takes.
    WrongKind,
    /// The point's numbers are no longer in the unit that the input was bound with.
    WrongUnit,
    /// The number is infinite or not a number.
    NotFinite,
    /// The number is outside the input's range.
    OutOfRange,
}

/// One input as a frame saw it.
#[derive(Clone, Debug, PartialEq)]
pub struct InputRecord {
    /// The name of the input in the rule's program.
    pub name: Arc<str>,
    /// The point's value, in the point's unit. `None` when its quality was not ok: an older value is
    /// not put in its place. It may still have held the frame, which the answer says.
    pub value: Option<Value>,
    /// The point's quality. `None` when the table has no such point.
    pub quality: Option<Quality>,
    /// What the device said about the point with its last sample. `None` when it said nothing, which is
    /// not a fault, or when there is no sample.
    pub flags: Option<DeviceFlags>,
}

/// One output of the program.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    /// Its name in the rule's program.
    pub name: Arc<str>,
    /// What the program gave.
    pub value: Value,
}

impl fmt::Display for NotEvaluated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning(NotRunning::Loading) => write!(f, "not running: loading"),
            Self::NotRunning(NotRunning::Parked(why)) => write!(f, "not running: parked, {why}"),
            Self::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue,
            }) => {
                let state = if *overdue {
                    "unable to start"
                } else {
                    "warming"
                };
                write!(f, "not running: {state}, waiting for {waiting_for}")
            }
            Self::InputHeld(held) => write!(f, "input held: {held}"),
            Self::Restarted => write!(f, "restarted"),
            Self::EngineRefused(error) => write!(f, "the engine refused the frame: {error}"),
        }
    }
}

impl fmt::Display for Parked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClockOutOfRange(what) => write!(f, "its times are wrong: {what}"),
            Self::Panicked => write!(f, "it panicked twice within an hour"),
            Self::EngineNotBuilt(error) => write!(f, "its engine cannot be made: {error}"),
            Self::EngineBuildStalled => {
                write!(
                    f,
                    "the loader did not get done with an engine of its program"
                )
            }
            Self::ProgramUnreadable => {
                write!(f, "what the store has of its program cannot be read")
            }
        }
    }
}

impl fmt::Display for HeldInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.input, self.cause)
    }
}

impl fmt::Display for HoldCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoSuchPoint => "no such point",
            Self::Disabled => "disabled",
            Self::Down => "down",
            Self::NeverRead => "never read",
            Self::Stale => "stale",
            Self::Bad => "bad",
            Self::TooOld => "older than the input allows",
            Self::DeviceFault => "device reports fault",
            Self::OutOfService => "out of service",
            Self::WrongKind => "wrong kind of value",
            Self::WrongUnit => "wrong unit",
            Self::NotFinite => "not a finite number",
            Self::OutOfRange => "out of range",
        })
    }
}
