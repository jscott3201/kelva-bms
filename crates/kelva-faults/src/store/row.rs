//! One event as a row, and back.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::store::{Prepared, Statement};
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, Parked, RunStart,
};
use kelva_runtime::rule::{ProgramIdentity, ProgramKey};
use rusqlite::types::{FromSql, Value as Sql};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::code::Code;
use super::{StoreError, why};
use crate::event::{AnswerEvent, Evaluated, Lost, RunRecord, StoredEvent, Subject};

/// What [`read`] needs in a row.
pub(crate) const COLUMNS: &str = "sequence, session, rule, equipment, program_key, content_id, \
    engine_version, answer, reason, not_running, held_input, held_cause, engine_message, run_number, \
    run_cause, run_offset_ms, run_origin_ns, frame_number, engine_time_ns, due_ns, read_utc_us, \
    continuous, out_of_service_input, inputs, outputs, last_evaluated_utc_us, not_evaluated_since_utc_us, \
    frames_refused, frames_lost, events_lost";

/// The word for an answer in the file and in the log. For one that says nothing it does not say why.
pub(crate) fn answer_code(answer: &Answer) -> &'static str {
    Said::from(answer).answer
}

/// The change that stores one event, unless it is the newest one of its rule and equipment already. So it can be tried
/// again when nobody knows whether it was stored. It gives the number that the event gets from SQLite.
pub(crate) fn insertion(event: &AnswerEvent) -> Result<Prepared, StoreError> {
    const INSERT: &str =
        "INSERT INTO faults_event (
            session, rule, equipment, program_key, content_id, engine_version, answer, reason,
            not_running, held_input, held_cause, engine_message, run_number, run_cause,
            run_offset_ms, run_origin_ns, frame_number, engine_time_ns, due_ns, read_utc_us,
            continuous, out_of_service_input, inputs, outputs, last_evaluated_utc_us,
            not_evaluated_since_utc_us, frames_refused, frames_lost, events_lost
        ) SELECT
            :session, :rule, :equipment, :program_key, :content_id, :engine_version, :answer, :reason,
            :not_running, :held_input, :held_cause, :engine_message, :run_number, :run_cause,
            :run_offset_ms, :run_origin_ns, :frame_number, :engine_time_ns, :due_ns, :read_utc_us,
            :continuous, :out_of_service_input, :inputs, :outputs, :last_evaluated_utc_us,
            :not_evaluated_since_utc_us, :frames_refused, :frames_lost, :events_lost
        WHERE (
            SELECT session = :session AND due_ns = :due_ns FROM faults_event
            WHERE rule = :rule AND equipment = :equipment ORDER BY sequence DESC LIMIT 1
        ) IS NOT TRUE RETURNING sequence";
    let text = |words: &str| Sql::from(words.to_owned());
    let said = Said::from(&event.answer);
    let inputs: Vec<StoredInput> = event.inputs.iter().map(StoredInput::from).collect();
    let outputs: Vec<StoredOutput> = event.outputs.iter().map(StoredOutput::from).collect();
    let values = vec![
        (":session", count(event.session).into()),
        (":rule", event.subject.rule.clone().into()),
        (":equipment", event.subject.equipment.to_string().into()),
        (
            ":program_key",
            event.subject.program.key.as_bytes().to_vec().into(),
        ),
        (
            ":content_id",
            event.subject.program.content_id.clone().into(),
        ),
        (
            ":engine_version",
            event.subject.program.engine_version.clone().into(),
        ),
        (":answer", text(said.answer)),
        (":reason", said.reason.map(text).into()),
        (":not_running", said.not_running.map(text).into()),
        (":held_input", said.held_input.map(text).into()),
        (":held_cause", said.held_cause.map(text).into()),
        (":engine_message", said.engine_message.map(text).into()),
        (":run_number", count(event.run.number).into()),
        (":run_cause", text(event.run.cause.code())),
        (":run_offset_ms", millis(event.run.offset).into()),
        (":run_origin_ns", nanos(event.run.origin).into()),
        (":frame_number", count(event.frame).into()),
        (":engine_time_ns", nanos(event.engine_time).into()),
        (":due_ns", nanos(event.due).into()),
        (":read_utc_us", micros(event.read_at).into()),
        (":continuous", event.continuous.into()),
        (":out_of_service_input", event.out_of_service_input.into()),
        (":inputs", json(&inputs)?.into()),
        (":outputs", json(&outputs)?.into()),
        (
            ":last_evaluated_utc_us",
            event.evaluated.last.map(micros).into(),
        ),
        (
            ":not_evaluated_since_utc_us",
            event.evaluated.not_since.map(micros).into(),
        ),
        (":frames_refused", count(event.refused).into()),
        (":frames_lost", count(event.lost.frames).into()),
        (":events_lost", count(event.lost.events).into()),
    ];
    let insert = Statement::new(INSERT, values);
    Ok(Prepared::of(Some(insert), Vec::new())?)
}

/// The number of this event, if it is the last one of its rule and equipment. No two events of a session were due at
/// the same time.
pub(crate) fn number_of(
    connection: &Connection,
    event: &AnswerEvent,
) -> Result<Option<u64>, StoreError> {
    let last: Option<(i64, i64, i64)> = connection
        .query_row(
            "SELECT sequence, session, due_ns FROM faults_event \
             WHERE rule = ? AND equipment = ? ORDER BY sequence DESC LIMIT 1",
            params![event.subject.rule, event.subject.equipment.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|error| why(connection, error))?;
    let this = (count(event.session), nanos(event.due));
    let last = last.filter(|(_, session, due)| (*session, *due) == this);
    Ok(last.map(|(sequence, ..)| sequence.unsigned_abs()))
}

/// The event in a row that has the [`COLUMNS`].
///
/// Whatever the node would not have written is an error, also a combination of columns that says two
/// things: an answer is never guessed.
pub(crate) fn read(row: &Row) -> Result<StoredEvent, StoreError> {
    // SQLite gives the numbers itself, from 1 on.
    let sequence = row.get::<_, i64>("sequence")?.unsigned_abs();
    let event = event(row).map_err(|column| StoreError::Unreadable { sequence, column })?;
    Ok(StoredEvent { sequence, event })
}

/// The error is the name of the column that cannot be read.
fn event(row: &Row) -> Result<AnswerEvent, &'static str> {
    let key: [u8; 32] = get(row, "program_key")?;
    let equipment: String = get(row, "equipment")?;
    let run_cause: String = get(row, "run_cause")?;
    Ok(AnswerEvent {
        subject: Subject {
            rule: get(row, "rule")?,
            program: ProgramIdentity {
                key: ProgramKey::from_bytes(key),
                content_id: get(row, "content_id")?,
                engine_version: get(row, "engine_version")?,
            },
            equipment: equipment.parse().map_err(|_| "equipment")?,
        },
        session: get_count(row, "session")?,
        answer: answer(row)?,
        run: RunRecord {
            number: get_count(row, "run_number")?,
            cause: RunStart::from_code(&run_cause).ok_or("run_cause")?,
            offset: Duration::from_millis(get_count(row, "run_offset_ms")?),
            origin: get_nanos(row, "run_origin_ns")?,
        },
        frame: get_count(row, "frame_number")?,
        engine_time: get_nanos(row, "engine_time_ns")?,
        due: get_nanos(row, "due_ns")?,
        read_at: time_from_micros(get(row, "read_utc_us")?).ok_or("read_utc_us")?,
        continuous: get_mark(row, "continuous")?,
        out_of_service_input: get_mark(row, "out_of_service_input")?,
        inputs: list::<StoredInput, _>(row, "inputs")?,
        outputs: list::<StoredOutput, _>(row, "outputs")?,
        evaluated: Evaluated {
            last: get_time(row, "last_evaluated_utc_us")?,
            not_since: get_time(row, "not_evaluated_since_utc_us")?,
        },
        refused: get_count(row, "frames_refused")?,
        lost: Lost {
            frames: get_count(row, "frames_lost")?,
            events: get_count(row, "events_lost")?,
        },
    })
}

/// An answer in the columns that hold it.
#[derive(Clone, Copy, Default)]
struct Said<'a> {
    answer: &'static str,
    reason: Option<&'static str>,
    not_running: Option<&'static str>,
    held_input: Option<&'a str>,
    held_cause: Option<&'static str>,
    engine_message: Option<&'a str>,
}

impl<'a> From<&'a Answer> for Said<'a> {
    fn from(answer: &'a Answer) -> Self {
        let reason = match answer {
            Answer::Fault => {
                return Self {
                    answer: "fault",
                    ..Self::default()
                };
            }
            Answer::Clear => {
                return Self {
                    answer: "clear",
                    ..Self::default()
                };
            }
            Answer::NotEvaluated(reason) => reason,
        };
        let because = |reason| Self {
            answer: "not_evaluated",
            reason: Some(reason),
            ..Self::default()
        };
        let held = |held: &'a HeldInput, said| Self {
            held_input: Some(&*held.input),
            held_cause: Some(held.cause.code()),
            ..said
        };
        match reason {
            NotEvaluated::NotRunning(NotRunning::Loading) => Self {
                not_running: Some("loading"),
                ..because("not_running")
            },
            NotEvaluated::NotRunning(NotRunning::Parked(why)) => {
                let (word, message) = match why {
                    Parked::ClockOutOfRange(message) => ("clock_out_of_range", Some(message)),
                    Parked::Panicked => ("panicked", None),
                    Parked::EngineNotBuilt(message) => ("engine_not_built", Some(message)),
                    Parked::EngineBuildStalled => ("engine_build_stalled", None),
                };
                Self {
                    not_running: Some(word),
                    engine_message: message.map(String::as_str),
                    ..because("not_running")
                }
            }
            NotEvaluated::NotRunning(NotRunning::Warming {
                waiting_for,
                overdue,
            }) => Self {
                not_running: Some(if *overdue {
                    "unable_to_start"
                } else {
                    "warming"
                }),
                ..held(waiting_for, because("not_running"))
            },
            NotEvaluated::InputHeld(input) => held(input, because("input_held")),
            NotEvaluated::Restarted => because("restarted"),
            NotEvaluated::EngineRefused(message) => Self {
                engine_message: Some(message),
                ..because("engine_refused")
            },
        }
    }
}

/// Only a row that says one thing in all these columns is an answer.
fn answer(row: &Row) -> Result<Answer, &'static str> {
    let answer: String = get(row, "answer")?;
    let reason: Option<String> = get(row, "reason")?;
    let not_running: Option<String> = get(row, "not_running")?;
    let held_input: Option<String> = get(row, "held_input")?;
    let held_cause: Option<String> = get(row, "held_cause")?;
    let held = match (held_input, held_cause) {
        (Some(input), Some(cause)) => Some(HeldInput {
            input: input.into(),
            cause: HoldCause::from_code(&cause).ok_or("held_cause")?,
        }),
        (None, None) => None,
        _ => return Err("held_cause"),
    };
    let message: Option<String> = get(row, "engine_message")?;

    let reason = match (answer.as_str(), reason) {
        ("not_evaluated", Some(reason)) => reason,
        (_, None) if not_running.is_some() || held.is_some() || message.is_some() => {
            return Err("reason");
        }
        ("fault", None) => return Ok(Answer::Fault),
        ("clear", None) => return Ok(Answer::Clear),
        _ => return Err("answer"),
    };
    let warming = |waiting_for, overdue| {
        NotEvaluated::NotRunning(NotRunning::Warming {
            waiting_for,
            overdue,
        })
    };
    let parked = |why| NotEvaluated::NotRunning(NotRunning::Parked(why));
    let reason = match (reason.as_str(), not_running.as_deref(), held, message) {
        ("not_running", Some("loading"), None, None) => {
            NotEvaluated::NotRunning(NotRunning::Loading)
        }
        ("not_running", Some("warming"), Some(held), None) => warming(held, false),
        ("not_running", Some("unable_to_start"), Some(held), None) => warming(held, true),
        ("not_running", Some("clock_out_of_range"), None, Some(message)) => {
            parked(Parked::ClockOutOfRange(message))
        }
        ("not_running", Some("panicked"), None, None) => parked(Parked::Panicked),
        ("not_running", Some("engine_not_built"), None, Some(message)) => {
            parked(Parked::EngineNotBuilt(message))
        }
        ("not_running", Some("engine_build_stalled"), None, None) => {
            parked(Parked::EngineBuildStalled)
        }
        ("input_held", None, Some(held), None) => NotEvaluated::InputHeld(held),
        ("restarted", None, None, None) => NotEvaluated::Restarted,
        ("engine_refused", None, None, Some(message)) => NotEvaluated::EngineRefused(message),
        _ => return Err("reason"),
    };
    Ok(Answer::NotEvaluated(reason))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredInput {
    name: String,
    value: Option<StoredValue>,
    quality: Option<String>,
    flags: Option<StoredFlags>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredOutput {
    name: String,
    value: StoredValue,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFlags {
    in_alarm: bool,
    fault: bool,
    overridden: bool,
    out_of_service: bool,
}

/// A value with its kind, so that the state 1 does not come back as the number 1.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredValue {
    Number(StoredNumber),
    Boolean(bool),
    Multistate(u64),
    Text(String),
}

/// JSON has no infinity and nothing that is not a number, and would make them null.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum StoredNumber {
    Finite(f64),
    NotFinite(String),
}

impl From<&InputRecord> for StoredInput {
    fn from(input: &InputRecord) -> Self {
        Self {
            name: input.name.to_string(),
            value: input.value.as_ref().map(StoredValue::from),
            quality: input.quality.map(|quality| quality.code().to_owned()),
            flags: input.flags.map(|flags| StoredFlags {
                in_alarm: flags.in_alarm,
                fault: flags.fault,
                overridden: flags.overridden,
                out_of_service: flags.out_of_service,
            }),
        }
    }
}

impl TryFrom<StoredInput> for InputRecord {
    type Error = Unknown;

    fn try_from(stored: StoredInput) -> Result<Self, Unknown> {
        Ok(Self {
            name: stored.name.into(),
            value: stored.value.map(Value::try_from).transpose()?,
            quality: stored
                .quality
                .map(|quality| Quality::from_code(&quality).ok_or(Unknown))
                .transpose()?,
            flags: stored.flags.map(|flags| DeviceFlags {
                in_alarm: flags.in_alarm,
                fault: flags.fault,
                overridden: flags.overridden,
                out_of_service: flags.out_of_service,
            }),
        })
    }
}

impl From<&Output> for StoredOutput {
    fn from(output: &Output) -> Self {
        Self {
            name: output.name.to_string(),
            value: StoredValue::from(&output.value),
        }
    }
}

impl TryFrom<StoredOutput> for Output {
    type Error = Unknown;

    fn try_from(stored: StoredOutput) -> Result<Self, Unknown> {
        Ok(Self {
            name: stored.name.into(),
            value: stored.value.try_into()?,
        })
    }
}

impl From<&Value> for StoredValue {
    fn from(value: &Value) -> Self {
        match value {
            Value::Number(number) if number.is_finite() => {
                Self::Number(StoredNumber::Finite(*number))
            }
            Value::Number(number) => Self::Number(StoredNumber::NotFinite(number.to_string())),
            Value::Boolean(on) => Self::Boolean(*on),
            Value::Multistate(state) => Self::Multistate(*state),
            Value::Text(text) => Self::Text(text.as_str().to_owned()),
        }
    }
}

impl TryFrom<StoredValue> for Value {
    type Error = Unknown;

    fn try_from(stored: StoredValue) -> Result<Self, Unknown> {
        Ok(match stored {
            StoredValue::Number(StoredNumber::Finite(number)) => Self::Number(number),
            StoredValue::Number(StoredNumber::NotFinite(text)) => Self::Number(
                text.parse()
                    .ok()
                    .filter(|number: &f64| !number.is_finite())
                    .ok_or(Unknown)?,
            ),
            StoredValue::Boolean(on) => Self::Boolean(on),
            StoredValue::Multistate(state) => Self::Multistate(state),
            StoredValue::Text(text) => Self::Text(FieldText::new(&text)),
        })
    }
}

/// A word that stands for nothing the node knows.
struct Unknown;

fn json(list: &impl Serialize) -> Result<String, StoreError> {
    // Nothing in the types can fail to become JSON.
    serde_json::to_string(list).map_err(|error| StoreError::Sqlite(error.to_string()))
}

fn list<Stored, T>(row: &Row, column: &'static str) -> Result<Vec<T>, &'static str>
where
    Stored: for<'a> Deserialize<'a>,
    T: TryFrom<Stored>,
{
    let text: String = get(row, column)?;
    let stored: Vec<Stored> = serde_json::from_str(&text).map_err(|_| column)?;
    let items = stored.into_iter().map(T::try_from);
    items.collect::<Result<_, _>>().map_err(|_| column)
}

fn get<T: FromSql>(row: &Row, column: &'static str) -> Result<T, &'static str> {
    row.get(column).map_err(|_| column)
}

/// As a `bool` any number but 0 would be true.
fn get_mark(row: &Row, column: &'static str) -> Result<bool, &'static str> {
    match get::<i64>(row, column)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(column),
    }
}

fn get_count(row: &Row, column: &'static str) -> Result<u64, &'static str> {
    get::<i64>(row, column)?.try_into().map_err(|_| column)
}

fn get_nanos(row: &Row, column: &'static str) -> Result<Duration, &'static str> {
    get_count(row, column).map(Duration::from_nanos)
}

fn get_time(row: &Row, column: &'static str) -> Result<Option<SystemTime>, &'static str> {
    get::<Option<i64>>(row, column)?
        .map(|micros| time_from_micros(micros).ok_or(column))
        .transpose()
}

/// SQLite's integers end at half of a `u64`. Nothing that is counted here gets there.
fn count(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// The column holds 292 years.
fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

/// Microseconds since 1970, rounded down, and negative before it: the clock of a machine that was never
/// set can be anywhere. A time that does not fit becomes the nearest one that does.
fn micros(time: SystemTime) -> i64 {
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

/// The time as the table holds it, so that an event is the same before it is stored and after.
pub(crate) fn to_the_microsecond(time: SystemTime) -> SystemTime {
    time_from_micros(micros(time)).unwrap_or(time)
}
