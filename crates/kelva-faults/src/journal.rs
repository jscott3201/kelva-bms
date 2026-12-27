//! What this crate writes into the [journal](kelva_base::journal): the events of the rules, how long the longest one of a
//! rule can be, and how things stand with a rule when its recorder stops.

pub(crate) mod code;
pub(crate) mod size;
pub(crate) mod stopped;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::digest::Digest;
use kelva_base::journal::{Actor, NodeService, StoredEntry, Who, journal_kinds};
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, Parked, RunStart,
};
use kelva_runtime::rule::{ProgramIdentity, ProgramKey};
use serde::{Deserialize, Serialize};

use self::code::{Code, Halt, Reason, Said, Word};
pub use self::size::{EventTooLong, longest_event_fits};
use self::stopped::RuleStopped;
use crate::event::{
    AnswerEvent, Evaluated, Lost, RunRecord, StoredEvent, StoredState, StoredStateCode, Subject,
};

journal_kinds! {
    RuleAnswered = "faults.rule.answered";
    RuleStopped = "faults.rule.stopped";
}

/// A fault rule said something else of a piece of equipment than in the frame before, or frames of it are lost before
/// this one, or it is the first frame since its recorder started. The entry is about the equipment.
///
/// Times that end in `_utc_us` are of the civil clock, in microseconds since 1970. They are labels, because that clock can
/// be set. The entry itself has the time at which the recorder found the event, which can be later than that of the frame.
///
/// A value of a point is its kind and itself in one text: `number:21.5`, `boolean:true`, `state:3` or `text:Off`. What is
/// infinite is `number:inf` or `number:-inf`, and what is no number is `bits:` and its 64 bits in hexadecimal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(crate) struct RuleAnswered {
    /// The id of the rule in the library, such as AHU-0039.
    rule: String,
    /// The SHA-256 of the source of the program that ran, in hexadecimal.
    program_key: String,
    /// What the engine of that version calls the program.
    content_id: String,
    /// The version of the engine.
    engine_version: String,
    /// Which start of the recorder for this rule and equipment it was. The first is 1. A node can start a recorder more than
    /// once, so it is not the start in the entry.
    #[cfg_attr(test, schemars(range(min = 1)))]
    session: u64,
    /// What the rule said.
    answer: Word<Said>,
    /// Why the rule said nothing. It is there for `not_evaluated` and for nothing else.
    reason: Option<Word<Reason>>,
    /// Why the program did not run. It is there for `not_running` and for nothing else. After the first three words the rule
    /// is parked: it does not run again until the node starts.
    not_running: Option<Word<Halt>>,
    /// The input that the program waits for.
    held_input: Option<String>,
    /// Why that input cannot be used.
    held_cause: Option<Word<HoldCause>>,
    /// What the engine said, or the node where the engine has no words for it. It is text from outside.
    engine_message: Option<String>,
    /// The run of the program that the frame belongs to. The first run since the rule was loaded is 1.
    run_number: u64,
    /// Why the program began that run. In every one but a restored one it is in a fresh state.
    run_cause: Word<RunStart>,
    /// What the start of the node made of the state that the stop before it had stored: `restored` when the rule went on from
    /// it, and else why it started fresh. The first run in which the engine accepted a frame has it from that frame on. No
    /// later run has it.
    stored_state: Option<Word<StoredStateCode>>,
    /// The time from the last frame that the engine accepted before the stop to the next one that could go on from that. A rule
    /// that starts fresh can run before then, at an instant that came too soon to go on at. It is there for `restored` and
    /// `gap_too_long` and for nothing else.
    stored_state_gap_ns: Option<u64>,
    /// Where in its period the rule runs, in milliseconds.
    run_offset_ms: u64,
    /// When the first frame of the run was due, counted like `due_ns`.
    run_origin_ns: u64,
    /// The place of the frame in its run. The first is 0.
    frame_number: u64,
    /// The time that the program was told. It counts from the start of the run, or on from the stored state in a restored
    /// one.
    engine_time_ns: u64,
    /// When the frame was due, from the first run that the session saw. Compare it inside one session only.
    due_ns: u64,
    /// When the inputs of the frame were read.
    read_utc_us: i64,
    /// Whether the program ran, and nothing was lost since the frame before it in the same run.
    continuous: bool,
    /// Whether the program ran on a value that the device says is out of service. Such an answer is not a measured one.
    out_of_service_input: bool,
    /// Every input as the frame saw it.
    inputs: Vec<InputSeen>,
    /// Every output that the program gave. There is none when it did not run.
    outputs: Vec<OutputGiven>,
    /// The last frame known to have had an answer, which is a fault or clear.
    last_evaluated_utc_us: Option<i64>,
    /// The first frame after it that is known to have had none.
    not_evaluated_since_utc_us: Option<i64>,
    /// How many frames the engine refused since the event before, with this one.
    frames_refused: u64,
    /// How many frames came due since the event before and were recorded nowhere. A fault may have come and gone in them. In
    /// the first event of a session 0 says that nobody knows.
    frames_lost: u64,
    /// How many events before this one were given up, because the store failed for too long or because they were longer than an
    /// entry may be.
    events_lost: u64,
}

/// An input as a frame saw it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct InputSeen {
    /// Its name in the program.
    name: String,
    /// The value of its point, or nothing when it had none.
    value: Option<String>,
    /// How good the value was. Nothing when there is no such point.
    quality: Option<Word<Quality>>,
    /// What the device said of the value. Nothing when it did not say.
    flags: Option<FlagsSeen>,
}

/// What a device says about its own value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct FlagsSeen {
    /// The value is one for an alarm.
    in_alarm: bool,
    /// Something is wrong with the point.
    fault: bool,
    /// Somebody has set the value at the device.
    overridden: bool,
    /// The value does not follow what it measures.
    out_of_service: bool,
}

/// An output of the program.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct OutputGiven {
    /// Its name in the program.
    name: String,
    /// Its value.
    value: String,
}

/// The word for an answer in the journal and in the log. For one that says nothing it does not say why.
pub(crate) fn answer_code(answer: &Answer) -> &'static str {
    Because::of(answer).said.code()
}

/// The event that an entry of the kind [`RuleAnswered`] tells of.
///
/// Whatever the node would not have written is an error, also a combination of fields that says two things: an answer is
/// never guessed. The error is what of the entry cannot be read.
pub(crate) fn read(entry: &StoredEntry) -> Result<StoredEvent, &'static str> {
    if !is_of_the_recorder(entry) {
        return Err("entry");
    }
    let equipment = entry.subject.id().parse().map_err(|_| "subject")?;
    let body: RuleAnswered = serde_json::from_str(&entry.body).map_err(|_| "body")?;
    let subject = Subject {
        rule: body.rule.clone(),
        program: body.program().ok_or("body")?,
        equipment,
    };
    let event = body.event(subject).ok_or("body")?;
    // The one spelling of this event. So nothing in the body was passed over: no field that is missing, no second one of a
    // name, no reason beside an answer.
    let written = serde_json::to_string(&RuleAnswered::from(&event));
    if !written.is_ok_and(|written| *written == *entry.body) {
        return Err("body");
    }
    Ok(StoredEvent {
        sequence: entry.sequence,
        event,
    })
}

/// Whether the recorder can have written what is beside the subject and the body. It acts by itself while the node runs: nobody
/// calls it, nothing comes of it, and no device says when.
const fn is_of_the_recorder(entry: &StoredEntry) -> bool {
    let is_by_it = matches!(
        entry.actor,
        Actor {
            who: Who::Service {
                service: NodeService::EventRecorder,
                ..
            },
            session: None,
            origin: None,
        }
    );
    is_by_it
        && entry.start.is_some()
        && entry.source.is_none()
        && entry.operation.is_none()
        && entry.others.is_empty()
        && entry.outcome.is_none()
}

impl From<&AnswerEvent> for RuleAnswered {
    fn from(event: &AnswerEvent) -> Self {
        let AnswerEvent {
            subject,
            session,
            answer,
            run,
            frame,
            engine_time,
            due,
            read_at,
            continuous,
            out_of_service_input,
            inputs,
            outputs,
            evaluated,
            refused,
            lost,
        } = event;
        let because = Because::of(answer);
        Self {
            rule: subject.rule.clone(),
            program_key: subject.program.key.to_string(),
            content_id: subject.program.content_id.clone(),
            engine_version: subject.program.engine_version.clone(),
            session: *session,
            answer: Word(because.said),
            reason: because.reason.map(Word),
            not_running: because.halt.map(Word),
            held_input: because.held.map(|held| held.input.to_string()),
            held_cause: because.held.map(|held| Word(held.cause)),
            engine_message: because.message.map(str::to_owned),
            run_number: run.number,
            run_cause: Word(run.cause),
            stored_state: run.stored_state.map(|state| Word(state.code)),
            stored_state_gap_ns: run.stored_state.and_then(|state| state.gap).map(nanos),
            run_offset_ms: u64::try_from(run.offset.as_millis()).unwrap_or(u64::MAX),
            run_origin_ns: nanos(run.origin),
            frame_number: *frame,
            engine_time_ns: nanos(*engine_time),
            due_ns: nanos(*due),
            read_utc_us: micros(*read_at),
            continuous: *continuous,
            out_of_service_input: *out_of_service_input,
            inputs: inputs.iter().map(InputSeen::from).collect(),
            outputs: outputs.iter().map(OutputGiven::from).collect(),
            last_evaluated_utc_us: evaluated.last.map(micros),
            not_evaluated_since_utc_us: evaluated.not_since.map(micros),
            frames_refused: *refused,
            frames_lost: lost.frames,
            events_lost: lost.events,
        }
    }
}

impl RuleAnswered {
    fn program(&self) -> Option<ProgramIdentity> {
        let key: Digest = self.program_key.parse().ok()?;
        Some(ProgramIdentity {
            key: ProgramKey::from_bytes(*key.as_bytes()),
            content_id: self.content_id.clone(),
            engine_version: self.engine_version.clone(),
        })
    }

    /// `None` when a field says what none can. One that says too much is not looked for here.
    fn event(self, subject: Subject) -> Option<AnswerEvent> {
        Some(AnswerEvent {
            subject,
            session: Some(self.session).filter(|session| *session > 0)?,
            answer: self.answer()?,
            run: RunRecord {
                number: self.run_number,
                cause: self.run_cause.0,
                stored_state: self.stored_state()?,
                offset: Duration::from_millis(self.run_offset_ms),
                origin: Duration::from_nanos(self.run_origin_ns),
            },
            frame: self.frame_number,
            engine_time: Duration::from_nanos(self.engine_time_ns),
            due: Duration::from_nanos(self.due_ns),
            read_at: time_from_micros(self.read_utc_us)?,
            continuous: self.continuous,
            out_of_service_input: self.out_of_service_input,
            evaluated: Evaluated {
                last: time(self.last_evaluated_utc_us)?,
                not_since: time(self.not_evaluated_since_utc_us)?,
            },
            refused: self.frames_refused,
            lost: Lost {
                frames: self.frames_lost,
                events: self.events_lost,
            },
            inputs: { self.inputs.into_iter().map(InputSeen::record) }.collect::<Option<_>>()?,
            outputs: { self.outputs.into_iter().map(OutputGiven::output) }
                .collect::<Option<_>>()?,
        })
    }

    /// The same for what the start of the node decided, which may be missing.
    fn stored_state(&self) -> Option<Option<StoredState>> {
        let Some(Word(code)) = self.stored_state else {
            return Some(None);
        };
        let gap = self.stored_state_gap_ns.map(Duration::from_nanos);
        StoredState::new(code, gap).map(Some)
    }

    /// `None` when something is missing that the answer needs.
    fn answer(&self) -> Option<Answer> {
        let held = || {
            Some(HeldInput {
                input: self.held_input.as_deref()?.into(),
                cause: self.held_cause?.0,
            })
        };
        let message = || self.engine_message.clone();
        let warming = |overdue| {
            Some(NotRunning::Warming {
                waiting_for: held()?,
                overdue,
            })
        };
        let reason = match self.answer.0 {
            Said::Fault => return Some(Answer::Fault),
            Said::Clear => return Some(Answer::Clear),
            Said::NotEvaluated => self.reason?.0,
        };
        let halt = || {
            Some(match self.not_running?.0 {
                Halt::Loading => NotRunning::Loading,
                Halt::Warming => warming(false)?,
                Halt::UnableToStart => warming(true)?,
                Halt::ClockOutOfRange => NotRunning::Parked(Parked::ClockOutOfRange(message()?)),
                Halt::Panicked => NotRunning::Parked(Parked::Panicked),
                Halt::EngineNotBuilt => NotRunning::Parked(Parked::EngineNotBuilt(message()?)),
                Halt::EngineBuildStalled => NotRunning::Parked(Parked::EngineBuildStalled),
                Halt::ProgramUnreadable => NotRunning::Parked(Parked::ProgramUnreadable),
            })
        };
        Some(Answer::NotEvaluated(match reason {
            Reason::NotRunning => NotEvaluated::NotRunning(halt()?),
            Reason::InputHeld => NotEvaluated::InputHeld(held()?),
            Reason::EngineRefused => NotEvaluated::EngineRefused(message()?),
            Reason::Restarted => NotEvaluated::Restarted,
        }))
    }
}

/// An answer in the fields that hold it.
#[derive(Clone, Copy)]
struct Because<'a> {
    said: Said,
    reason: Option<Reason>,
    halt: Option<Halt>,
    held: Option<&'a HeldInput>,
    message: Option<&'a str>,
}

impl<'a> Because<'a> {
    fn of(answer: &'a Answer) -> Self {
        let only = |said| Self {
            said,
            reason: None,
            halt: None,
            held: None,
            message: None,
        };
        let because = |reason| Self {
            reason: Some(reason),
            ..only(Said::NotEvaluated)
        };
        let halted = |halt| Self {
            halt: Some(halt),
            ..because(Reason::NotRunning)
        };
        let said_by_the_engine = |message: &'a String, said| Self {
            message: Some(message),
            ..said
        };
        let reason = match answer {
            Answer::Fault => return only(Said::Fault),
            Answer::Clear => return only(Said::Clear),
            Answer::NotEvaluated(reason) => reason,
        };
        match reason {
            NotEvaluated::Restarted => because(Reason::Restarted),
            NotEvaluated::EngineRefused(message) => {
                said_by_the_engine(message, because(Reason::EngineRefused))
            }
            NotEvaluated::InputHeld(held) => Self {
                held: Some(held),
                ..because(Reason::InputHeld)
            },
            NotEvaluated::NotRunning(NotRunning::Loading) => halted(Halt::Loading),
            NotEvaluated::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue,
            }) => Self {
                held: Some(waiting_for),
                ..halted(match overdue {
                    false => Halt::Warming,
                    true => Halt::UnableToStart,
                })
            },
            NotEvaluated::NotRunning(NotRunning::Parked(why)) => match why {
                Parked::ClockOutOfRange(message) => {
                    said_by_the_engine(message, halted(Halt::ClockOutOfRange))
                }
                Parked::Panicked => halted(Halt::Panicked),
                Parked::EngineNotBuilt(message) => {
                    said_by_the_engine(message, halted(Halt::EngineNotBuilt))
                }
                Parked::EngineBuildStalled => halted(Halt::EngineBuildStalled),
                Parked::ProgramUnreadable => halted(Halt::ProgramUnreadable),
            },
        }
    }
}

impl From<&InputRecord> for InputSeen {
    fn from(input: &InputRecord) -> Self {
        Self {
            name: input.name.to_string(),
            value: input.value.as_ref().map(Value::to_stored),
            quality: input.quality.map(Word),
            flags: input.flags.map(|flags| FlagsSeen {
                in_alarm: flags.in_alarm,
                fault: flags.fault,
                overridden: flags.overridden,
                out_of_service: flags.out_of_service,
            }),
        }
    }
}

impl InputSeen {
    fn record(self) -> Option<InputRecord> {
        Some(InputRecord {
            name: self.name.into(),
            value: match self.value {
                None => None,
                Some(value) => Some(Value::from_stored(&value)?),
            },
            quality: self.quality.map(|quality| quality.0),
            flags: self.flags.map(|flags| DeviceFlags {
                in_alarm: flags.in_alarm,
                fault: flags.fault,
                overridden: flags.overridden,
                out_of_service: flags.out_of_service,
            }),
        })
    }
}

impl From<&Output> for OutputGiven {
    fn from(output: &Output) -> Self {
        Self {
            name: output.name.to_string(),
            value: output.value.to_stored(),
        }
    }
}

impl OutputGiven {
    fn output(self) -> Option<Output> {
        Some(Output {
            value: Value::from_stored(&self.value)?,
            name: self.name.into(),
        })
    }
}

/// Text from outside as it may be stored: short, and with nothing in it that cannot be seen.
pub(crate) fn bounded(text: &str) -> String {
    FieldText::new(text).as_str().to_owned()
}

/// As many as an integer of the store holds, which is 292 years. So the row of state and the body say the same.
pub(crate) fn nanos(duration: Duration) -> u64 {
    let most = i64::MAX.unsigned_abs();
    u64::try_from(duration.as_nanos()).map_or(most, |nanos| nanos.min(most))
}

/// Microseconds since 1970, rounded down, and negative before it: the clock of a machine that was never
/// set can be anywhere. A time that does not fit becomes the nearest one that does.
pub(crate) fn micros(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_micros()).unwrap_or(i64::MAX),
        Err(before) => {
            let micros = before.duration().as_nanos().div_ceil(1000);
            i64::try_from(micros).map_or(i64::MIN, |micros| -micros)
        }
    }
}

/// `None` for a time that this system cannot hold.
pub(crate) fn time_from_micros(micros: i64) -> Option<SystemTime> {
    let distance = Duration::from_micros(micros.unsigned_abs());
    if micros < 0 {
        UNIX_EPOCH.checked_sub(distance)
    } else {
        UNIX_EPOCH.checked_add(distance)
    }
}

/// The same for one that may be missing, which is no error.
fn time(micros: Option<i64>) -> Option<Option<SystemTime>> {
    match micros {
        None => Some(None),
        Some(micros) => time_from_micros(micros).map(Some),
    }
}

/// The time as an entry holds it, so that an event is the same before it is stored and after.
pub(crate) fn to_the_microsecond(time: SystemTime) -> SystemTime {
    time_from_micros(micros(time)).unwrap_or(time)
}

#[cfg(test)]
mod tests;
