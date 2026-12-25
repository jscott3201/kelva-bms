//! What a fault rule said, and what it says now.

use kelva_base::id::EquipmentId;
use kelva_faults::event::{AnswerEvent, Evaluated, StoredEvent, StoredState, StoredStateCode};
use kelva_faults::recorder::{Now, Status, Unknown};
use kelva_points::sample::Value;
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, Parked, RunStart,
};
use schemars::JsonSchema;
use serde::Serialize;

use super::point::{FlagsAnswer, QualityAnswer};
use super::recording::{EventLog, RecordingAnswer};
use super::{UntrustedText, Utc, millis};
use crate::event_id::EventId;

/// Some events that follow one another, oldest first, and what the rules say now.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct EventPage {
    /// What the rules said *then*. For what holds now see `rules`: the node may have been down since.
    pub(crate) events: Vec<FaultEvent>,
    /// The number of the newest event that there is, and 0 when there is none.
    pub(crate) newest: u64,
    /// Whether there are more events after these. Ask again at once, with the `id` of the last one as `after`.
    pub(crate) more: bool,
    /// Whether the page ends here because the next event cannot be read. When you ask for it, the refusal has
    /// its number. Ask for those after that number to go on.
    pub(crate) ends_before_unreadable: bool,
    /// Whether the events got into the store. Before taking a list without a fault for good news, look at it, at
    /// `ends_before_unreadable`, and at `now` of each rule: while that is `unknown` with the code `ended`, nobody
    /// finds an event of the rule.
    pub(crate) event_log: EventLog,
    /// What each rule says now, and whether its events reach the disk.
    pub(crate) rules: Vec<RuleAnswer>,
}

/// An event: a fault rule said something else than before, or began again, or something is missing before it.
/// It says what was then, and not what is now.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct FaultEvent {
    /// Names this event and no other, also after the store was replaced by an older copy, which gives
    /// numbers a second time. Give it as `after`, or as `Last-Event-ID` to a stream.
    pub(crate) id: String,
    /// The number of the event's entry in the journal of the node. The order of the events is this number and never a
    /// time. Other entries have numbers too, so the next event can have a much higher one with nothing missing between.
    pub(crate) sequence: u64,
    /// Which start of the recording it was. The recording starts with the node, and again when it has failed while the node
    /// ran on.
    session: u64,
    /// The id of the rule in the library, such as `AHU-0039`.
    rule: String,
    /// The id of the equipment that the rule watches.
    equipment: String,
    answer: RuleSays,
    /// What is missing between the event of this rule and equipment before this one, and this one. When it is
    /// not `nothing`, a fault may have come and gone there, also when both events say `clear`.
    missing_before: MissingBefore,
    /// When the inputs were read. It is a label: the clock can be set, so it can be earlier than in the event
    /// before.
    read_at: Utc,
    /// The last time known at which the rule said `fault` or `clear`, with this event counted. Null when none
    /// is known. After a start of the node it is what the entry of the stop before in the journal says, until the
    /// rule says one of them again. When that stop left none, it is what the last event says, and can be older than
    /// the truth.
    last_evaluated_at: Option<Utc>,
    /// Since when it has not. Null when that is not known, which does not say that it gives answers.
    not_evaluated_since: Option<Utc>,
    /// The inputs as the rule saw them. After a panic of the rule only those that it had read by then, and none
    /// when it was parked already.
    inputs: Vec<InputAnswer>,
    /// Every output of the rule. Empty when its program did not run.
    outputs: Vec<OutputAnswer>,
    run: RunAnswer,
    program: ProgramAnswer,
    /// How many times the engine refused to run the program since the event before. It is 0 unless something
    /// is wrong with the node.
    frames_refused: u64,
}

/// What a fault rule says. There are three answers. `not_evaluated` is not `clear`: nobody knows whether there
/// is a fault.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "says", rename_all = "snake_case")]
pub(crate) enum RuleSays {
    /// The rule finds the fault.
    Fault {
        /// Whether this rests on a value that the device says is out of service, and that may have been set
        /// by hand.
        out_of_service_input: bool,
    },
    /// The rule looked and finds no fault.
    Clear {
        /// Whether this rests on a value that the device says is out of service, and that may have been set
        /// by hand. Such a `clear` was not measured: show it with the mark.
        out_of_service_input: bool,
    },
    /// The rule could not judge.
    NotEvaluated {
        reason: NotEvaluatedReason,
        /// Whether the rule ran on a value that the device says is out of service.
        out_of_service_input: bool,
    },
}

/// Why a rule could not judge.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "code", rename_all = "snake_case")]
pub(crate) enum NotEvaluatedReason {
    /// The engine is being built, for the first time or after a panic. While the part of the node that builds it is
    /// down, the rule goes on saying this.
    Loading,
    /// An input has not had a usable value since the rule started.
    Warming { waiting_for: HeldAnswer },
    /// The same for five minutes or more. The node keeps trying.
    UnableToStart { waiting_for: HeldAnswer },
    /// The rule does not run any more until the node starts again.
    Parked {
        because: ParkedAnswer,
        /// What the engine said, or the node where the engine has no words for it. It is there for `clock_out_of_range` and
        /// `engine_not_built`.
        engine_message: Option<UntrustedText>,
    },
    /// An input has no usable value any more.
    InputHeld { held: HeldAnswer },
    /// The rule began again and has not run for long enough. It may hold back a fault that is there.
    Restarted,
    /// The engine refused to run the program.
    EngineRefused { engine_message: UntrustedText },
}

/// Why a rule is parked.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "ParkedReason")]
#[serde(rename_all = "snake_case")]
pub(crate) enum ParkedAnswer {
    /// The times that the node gives the rule are wrong: the engine has no place for one of them, or time went back for the
    /// rule twice within an hour.
    ClockOutOfRange,
    /// The rule panicked twice within an hour. The log has the texts.
    Panicked,
    /// The engine cannot be built from the program.
    EngineNotBuilt,
    /// Building an engine of the program did not come to its end, and the node builds none of it any more.
    EngineBuildStalled,
    /// The store of the node has the program of the rule, and what it has cannot be read. So the rule has not run since the
    /// node started. The log says what cannot be read.
    ProgramUnreadable,
}

/// An input that a rule cannot use.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HeldInput")]
pub(crate) struct HeldAnswer {
    /// The name of the input in the rule.
    input: String,
    cause: HoldAnswer,
}

/// Why an input cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HoldCause")]
#[serde(rename_all = "snake_case")]
pub(crate) enum HoldAnswer {
    NoSuchPoint,
    Disabled,
    Down,
    NeverRead,
    /// The value is older than the point allows. Or it is from before the clock lost time or the subscription lapsed,
    /// so that nobody knows how old it is. The quality of the point can still be `ok` then.
    Stale,
    Bad,
    /// The value is ok for the point, and older than the rule allows.
    TooOld,
    /// The device reports a fault of the point.
    DeviceFault,
    OutOfService,
    WrongKind,
    WrongUnit,
    NotFinite,
    OutOfRange,
}

/// What is missing before an event.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum MissingBefore {
    /// Nothing. The rule went on saying what the event before says until this one.
    Nothing,
    /// At least this much.
    Counted {
        /// How many times the rule was run, or was to run, without a record of what it said.
        frames: u64,
        /// How many events could not be stored.
        events: u64,
    },
    /// Nobody knows. The event is the first of its `session`, or it may be. Before it the node was down, or the recording
    /// had failed while the node ran on.
    NotKnown,
}

/// The run of the program that the event is from. A run begins with nothing remembered, but for a `restored` one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Run")]
pub(crate) struct RunAnswer {
    /// The first run since the start of the node is 1.
    number: u64,
    began_because: RunCause,
    /// What became of the state that the rule had at the last stop of the node: whether it went on from that, or why it
    /// began fresh. The first run in which the program ran has this in each event from then on. It is null before that and
    /// in every later run.
    stored_state: Option<StoredStateAnswer>,
    /// The place in its run of the frame that the event is. The first is 0.
    frame: u64,
    /// Whether the program ran and nothing was lost since the frame before it in the same run.
    continuous: bool,
}

/// Why a run began.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RunCause {
    Load,
    /// The rule had missed nothing in an orderly stop, and goes on with what it remembered.
    Restored,
    InputsBack,
    FrameMissed,
    FrameLate,
    ClockStep,
    /// The rule had no new reading of an input for longer than the input may be silent, or its subscription lapsed.
    InputGap,
    Panicked,
    NotContinuous,
}

/// What became of the state that a rule had at the last stop of the node.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "StoredState")]
pub(crate) struct StoredStateAnswer {
    code: StoredStateWord,
    /// The time from the last run of the rule before the stop to the next moment at which it could go on. A rule that began
    /// fresh can have run before that, at a moment that came too soon to go on at. Null unless the code is `restored` or
    /// `gap_too_long`.
    gap_ms: Option<u64>,
}

/// Why a rule went on from its last state, or began fresh.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "StoredStateCode")]
#[serde(rename_all = "snake_case")]
pub(crate) enum StoredStateWord {
    /// The rule went on with what it remembered.
    Restored,
    /// Every rule of this kind begins fresh, such as one that counts events.
    ClassStartsFresh,
    /// The store has none of the rule: it is new here, its equipment has another id, no stop has been in order yet, or the
    /// last one had nothing of it to store.
    NoSnapshot,
    /// What is stored cannot be read, the store did not give it in time, or somebody or something has altered it.
    Damaged,
    /// What is stored is from an earlier stop, as after a crash, a loss of power or a start that failed.
    NotTheLastStop,
    /// Another version of the engine stored it.
    OtherEngineVersion,
    /// The program of the rule, what one of its points stands for or a setting of its inputs has changed since.
    OtherInstance,
    /// The engine did not take it, or the rule failed with it before it had run once. The log says how.
    RefusedByEngine,
    /// Nobody can tell how long the rule was away, because the clock was not trusted or time may have been lost.
    GapUnknown,
    /// It was so long until the rule could go on that it may have missed something.
    GapTooLong,
}

/// The program that ran.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Program")]
pub(crate) struct ProgramAnswer {
    /// The SHA-256 of its source, as 64 hexadecimal digits.
    key: String,
    /// What the engine calls it.
    content_id: String,
    engine_version: String,
}

/// An input as a rule saw it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Input")]
pub(crate) struct InputAnswer {
    /// The name of the input in the rule.
    name: String,
    /// The quality of its point. Null when the node has no such point.
    quality: Option<QualityAnswer>,
    /// The value. Null when the quality was not `ok`: no older value stands in its place.
    value: Option<RecordedValue>,
    /// What the device said about the value. Null when it did not say, which does not mean that nothing is
    /// wrong.
    flags: Option<FlagsAnswer>,
}

/// An output of a rule.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Output")]
pub(crate) struct OutputAnswer {
    /// The name of the output in the rule.
    name: String,
    value: RecordedValue,
}

/// A value as an event holds it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum RecordedValue {
    Number {
        number: f64,
        unit: RecordedUnit,
    },
    /// Infinite, or not a number. JSON cannot write such a number.
    NotFinite {
        /// `NaN`, `inf` or `-inf`.
        number: String,
    },
    Boolean {
        boolean: bool,
    },
    Multistate {
        /// The number of the state.
        state: u64,
    },
    Text {
        text: UntrustedText,
    },
}

/// The unit of a number in an event.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RecordedUnit {
    /// The event does not hold it. The point has one, or the rule's card says it.
    NotRecorded,
}

/// What a fault rule says now, and how its recording goes.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Rule")]
pub(crate) struct RuleAnswer {
    /// The id of the rule in the library, such as `AHU-0039`.
    rule: String,
    /// The id of the equipment that the rule watches.
    equipment: String,
    /// Which start of the recording runs. An event of another session says nothing about now. Null until the recording
    /// has been able to use the store since it started.
    session: Option<u64>,
    now: NowAnswer,
    /// The last time known at which the rule said `fault` or `clear`. Null when none is known.
    last_evaluated_at: Option<Utc>,
    /// Since when it has not. Null when that is not known.
    not_evaluated_since: Option<Utc>,
    recording: RecordingAnswer,
}

/// What a rule says now.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Now")]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum NowAnswer {
    /// The rule runs, and this is what it said last.
    Known {
        answer: RuleSays,
        /// When it read its inputs for that.
        read_at: Utc,
    },
    /// Nobody knows what the rule would say. It is never `clear`, whatever the last event says.
    Unknown { because: UnknownAnswer },
}

/// Why nobody knows what a rule says.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "UnknownBecause")]
#[serde(tag = "code", rename_all = "snake_case")]
pub(crate) enum UnknownAnswer {
    /// The rule has not run since its recording started.
    NoFrameYet,
    /// The rule does not run any more, though it should.
    Silent {
        /// When it last ran.
        since: Utc,
    },
    /// The rule or its recording ended. The node starts a recording that failed again after a moment. When it fails too
    /// often, it stays down until the node starts again.
    Ended,
    /// The node does not have this rule on this equipment any more, only its events.
    NoSuchRule,
}

impl FaultEvent {
    pub(crate) fn new(stored: &StoredEvent) -> Self {
        let StoredEvent { sequence, event } = stored;
        let AnswerEvent {
            subject,
            session,
            answer,
            run,
            frame,
            read_at,
            continuous,
            out_of_service_input,
            inputs,
            outputs,
            evaluated,
            refused,
            ..
        } = event;
        Self {
            id: EventId::of(stored).to_string(),
            sequence: *sequence,
            session: *session,
            rule: subject.rule.clone(),
            equipment: subject.equipment.to_string(),
            answer: RuleSays::new(answer, *out_of_service_input),
            missing_before: MissingBefore::new(event),
            read_at: Utc(*read_at),
            last_evaluated_at: evaluated.last.map(Utc),
            not_evaluated_since: evaluated.not_since.map(Utc),
            inputs: inputs.iter().map(InputAnswer::from).collect(),
            outputs: outputs.iter().map(OutputAnswer::from).collect(),
            run: RunAnswer {
                number: run.number,
                began_because: run.cause.into(),
                stored_state: run.stored_state.map(StoredStateAnswer::from),
                frame: *frame,
                continuous: *continuous,
            },
            program: ProgramAnswer {
                key: subject.program.key.to_string(),
                content_id: subject.program.content_id.clone(),
                engine_version: subject.program.engine_version.clone(),
            },
            frames_refused: *refused,
        }
    }
}

impl MissingBefore {
    /// The recorder counts nothing as lost before the first event after a start of the node, because it cannot know.
    /// Only the event itself says that it is the first: a session counts its time from the first run that it saw,
    /// so the first frame of that run is due at 0.
    ///
    /// When the first instants were missed and an input was held, the first event is a later frame of that
    /// first run, in which the program has not run yet. Another event of the first run can look the same, and so can the
    /// first one of a recorder that has taken the place of another, which knows what is missing. All of them count as not
    /// known.
    fn new(event: &AnswerEvent) -> Self {
        let AnswerEvent {
            run,
            due,
            continuous,
            lost,
            ..
        } = event;
        let may_be_the_first = run.origin.is_zero() && !continuous;
        if due.is_zero() || (may_be_the_first && lost.frames == 0 && lost.events == 0) {
            Self::NotKnown
        } else if lost.frames > 0 || lost.events > 0 {
            Self::Counted {
                frames: lost.frames,
                events: lost.events,
            }
        } else {
            Self::Nothing
        }
    }
}

impl RuleSays {
    fn new(answer: &Answer, out_of_service_input: bool) -> Self {
        match answer {
            Answer::Fault => Self::Fault {
                out_of_service_input,
            },
            Answer::Clear => Self::Clear {
                out_of_service_input,
            },
            Answer::NotEvaluated(reason) => Self::NotEvaluated {
                reason: reason.into(),
                out_of_service_input,
            },
        }
    }
}

impl From<&NotEvaluated> for NotEvaluatedReason {
    fn from(reason: &NotEvaluated) -> Self {
        match reason {
            NotEvaluated::NotRunning(NotRunning::Loading) => Self::Loading,
            NotEvaluated::NotRunning(NotRunning::Parked(why)) => {
                let (because, message) = match why {
                    Parked::ClockOutOfRange(message) => {
                        (ParkedAnswer::ClockOutOfRange, Some(message))
                    }
                    Parked::Panicked => (ParkedAnswer::Panicked, None),
                    Parked::EngineNotBuilt(message) => {
                        (ParkedAnswer::EngineNotBuilt, Some(message))
                    }
                    Parked::EngineBuildStalled => (ParkedAnswer::EngineBuildStalled, None),
                    Parked::ProgramUnreadable => (ParkedAnswer::ProgramUnreadable, None),
                };
                Self::Parked {
                    because,
                    engine_message: message.map(|text| UntrustedText::recorded(text)),
                }
            }
            NotEvaluated::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue: false,
            }) => Self::Warming {
                waiting_for: waiting_for.into(),
            },
            NotEvaluated::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue: true,
            }) => Self::UnableToStart {
                waiting_for: waiting_for.into(),
            },
            NotEvaluated::InputHeld(held) => Self::InputHeld { held: held.into() },
            NotEvaluated::Restarted => Self::Restarted,
            NotEvaluated::EngineRefused(message) => Self::EngineRefused {
                engine_message: UntrustedText::recorded(message),
            },
        }
    }
}

impl From<&HeldInput> for HeldAnswer {
    fn from(held: &HeldInput) -> Self {
        Self {
            input: held.input.to_string(),
            cause: match held.cause {
                HoldCause::NoSuchPoint => HoldAnswer::NoSuchPoint,
                HoldCause::Disabled => HoldAnswer::Disabled,
                HoldCause::Down => HoldAnswer::Down,
                HoldCause::NeverRead => HoldAnswer::NeverRead,
                HoldCause::Stale => HoldAnswer::Stale,
                HoldCause::Bad => HoldAnswer::Bad,
                HoldCause::TooOld => HoldAnswer::TooOld,
                HoldCause::DeviceFault => HoldAnswer::DeviceFault,
                HoldCause::OutOfService => HoldAnswer::OutOfService,
                HoldCause::WrongKind => HoldAnswer::WrongKind,
                HoldCause::WrongUnit => HoldAnswer::WrongUnit,
                HoldCause::NotFinite => HoldAnswer::NotFinite,
                HoldCause::OutOfRange => HoldAnswer::OutOfRange,
            },
        }
    }
}

impl From<RunStart> for RunCause {
    fn from(cause: RunStart) -> Self {
        match cause {
            RunStart::Load => Self::Load,
            RunStart::Restored => Self::Restored,
            RunStart::InputsBack => Self::InputsBack,
            RunStart::FrameMissed => Self::FrameMissed,
            RunStart::FrameLate => Self::FrameLate,
            RunStart::ClockStep => Self::ClockStep,
            RunStart::InputGap => Self::InputGap,
            RunStart::Panicked => Self::Panicked,
            RunStart::NotContinuous => Self::NotContinuous,
        }
    }
}

impl From<StoredState> for StoredStateAnswer {
    fn from(StoredState { code, gap }: StoredState) -> Self {
        Self {
            code: match code {
                StoredStateCode::Restored => StoredStateWord::Restored,
                StoredStateCode::ClassStartsFresh => StoredStateWord::ClassStartsFresh,
                StoredStateCode::NoSnapshot => StoredStateWord::NoSnapshot,
                StoredStateCode::Damaged => StoredStateWord::Damaged,
                StoredStateCode::NotTheLastStop => StoredStateWord::NotTheLastStop,
                StoredStateCode::OtherEngineVersion => StoredStateWord::OtherEngineVersion,
                StoredStateCode::OtherInstance => StoredStateWord::OtherInstance,
                StoredStateCode::RefusedByEngine => StoredStateWord::RefusedByEngine,
                StoredStateCode::GapUnknown => StoredStateWord::GapUnknown,
                StoredStateCode::GapTooLong => StoredStateWord::GapTooLong,
            },
            gap_ms: gap.map(millis),
        }
    }
}

impl From<&InputRecord> for InputAnswer {
    fn from(input: &InputRecord) -> Self {
        Self {
            name: input.name.to_string(),
            quality: input.quality.map(QualityAnswer::from),
            value: input.value.as_ref().map(RecordedValue::from),
            flags: input.flags.map(FlagsAnswer::from),
        }
    }
}

impl From<&Output> for OutputAnswer {
    fn from(output: &Output) -> Self {
        Self {
            name: output.name.to_string(),
            value: (&output.value).into(),
        }
    }
}

impl From<&Value> for RecordedValue {
    fn from(value: &Value) -> Self {
        match value {
            Value::Number(number) if number.is_finite() => Self::Number {
                number: *number,
                unit: RecordedUnit::NotRecorded,
            },
            Value::Number(number) => Self::NotFinite {
                number: number.to_string(),
            },
            Value::Boolean(boolean) => Self::Boolean { boolean: *boolean },
            Value::Multistate(state) => Self::Multistate { state: *state },
            Value::Text(text) => Self::Text {
                text: UntrustedText::recorded(text.as_str()),
            },
        }
    }
}

impl RuleAnswer {
    pub(crate) fn new(rule: &str, equipment: EquipmentId, status: &Status) -> Self {
        let Evaluated { last, not_since } = status.evaluated;
        Self {
            rule: rule.to_owned(),
            equipment: equipment.to_string(),
            session: status.session,
            now: match &status.now {
                Now::Says {
                    answer,
                    out_of_service_input,
                    read_at,
                } => NowAnswer::Known {
                    answer: RuleSays::new(answer, *out_of_service_input),
                    read_at: Utc(*read_at),
                },
                Now::Unknown(because) => NowAnswer::Unknown {
                    because: match *because {
                        Unknown::NoFrameYet => UnknownAnswer::NoFrameYet,
                        Unknown::Silent { since } => UnknownAnswer::Silent { since: Utc(since) },
                        Unknown::Ended => UnknownAnswer::Ended,
                    },
                },
            },
            last_evaluated_at: last.map(Utc),
            not_evaluated_since: not_since.map(Utc),
            recording: status.into(),
        }
    }

    /// What the rule of an event says now, whatever the event says.
    pub(crate) fn now_of(event: &FaultEvent, rules: &[Self]) -> NowAnswer {
        let of_the_event =
            |rule: &&Self| rule.rule == event.rule && rule.equipment == event.equipment;
        let found = rules.iter().find(of_the_event);
        found.map_or(
            NowAnswer::Unknown {
                because: UnknownAnswer::NoSuchRule,
            },
            |rule| rule.now.clone(),
        )
    }

    pub(super) const fn recording(&self) -> RecordingAnswer {
        self.recording
    }

    /// Whether the two say the same but for the times at which the rule ran, which move with every frame.
    pub(crate) fn says_the_same_as(&self, other: &Self) -> bool {
        let without_times = |rule: &Self| {
            let mut rule = rule.clone();
            rule.last_evaluated_at = None;
            if let NowAnswer::Known { read_at, .. } = &mut rule.now {
                *read_at = Utc(std::time::UNIX_EPOCH);
            }
            rule
        };
        without_times(self) == without_times(other)
    }
}
