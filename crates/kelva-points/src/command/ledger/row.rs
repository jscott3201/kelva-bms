//! One claim as a row of the table, and back.

use std::fmt;
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::{BootId, MonotonicTime};
use kelva_base::store::StoreError;
use rusqlite::types::{FromSql, Value as Sql};
use rusqlite::{Connection, Row, params_from_iter};

use super::{SHAPE, failed};
use crate::command::claim::{
    Answered, Attempt, Claim, ClaimState, EndCause, Ending, Failed, Hold, Made, Outcome, Refusal,
    Refused, Sent, Slot, UnderWay, UnreadableClaim,
};
use crate::command::level::Level;
use crate::command::request::{
    AskedEnd, LONGEST_LEASE, PersonName, RequestKey, WriteRequest, Writer,
};
use crate::command::settings::LedgerError;
use crate::point::{PointUnit, Scale, Unit};
use crate::sample::Value;
use crate::text::FieldText;

/// The table, as SQLite keeps its text.
///
/// - Times of the boot clock and lengths are in nanoseconds, and civil times are in microseconds since
///   1970.
/// - A value is text, as `number:21.5`, `boolean:true` and `state:3`. So a number is stored exactly. What is
///   not a number is `bits:` and its 64 bits in hexadecimal, because a device may report that and it has to
///   be known again. A slot can be `empty` and `unreadable` as well.
/// - From `slot` to `ends_utc_us` the row says where the claim is written and how long it lasts.
/// - From `ending_spent_ns` to `ending_seen_in_boot` it says how long the end has been under way: so long at that
///   reading of the boot clock, in that run of it. They are there exactly when the end is decided.
pub(super) const TABLE: &str = "\
CREATE TABLE points_claim (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    claim TEXT NOT NULL,
    request_key TEXT,
    writer_kind TEXT NOT NULL CHECK (writer_kind IN ('person_as_named')),
    writer TEXT NOT NULL,
    point TEXT NOT NULL,
    level TEXT NOT NULL,
    value TEXT NOT NULL,
    unit TEXT,
    scale TEXT,
    reason TEXT NOT NULL,
    asked_length_ns INTEGER,
    asked_end_utc_us INTEGER,
    made_utc_us INTEGER NOT NULL,
    made_boot_ns INTEGER NOT NULL,
    made_in_boot TEXT NOT NULL,
    clock_trusted INTEGER NOT NULL CHECK (clock_trusted IN (0, 1)),
    slot INTEGER CHECK (slot BETWEEN 1 AND 16),
    place TEXT,
    sent_value TEXT,
    length_ns INTEGER,
    ends_boot_ns INTEGER,
    ends_in_boot TEXT,
    ends_utc_us INTEGER,
    replaces TEXT,
    outcome TEXT NOT NULL
        CHECK (outcome IN ('unknown', 'applied', 'shadowed', 'refused', 'failed')),
    outcome_shadowed_by INTEGER,
    outcome_code TEXT,
    outcome_text TEXT,
    state TEXT NOT NULL CHECK (state IN
        ('pending', 'applied', 'shadowed', 'unconfirmed', 'ending', 'over', 'refused')),
    state_shadowed_by INTEGER,
    abandoned INTEGER NOT NULL CHECK (abandoned IN (0, 1)),
    write_sent TEXT NOT NULL CHECK (write_sent IN ('no', 'yes', 'unknown')),
    write_answer TEXT,
    write_error TEXT,
    write_before TEXT,
    write_after TEXT,
    write_in_control INTEGER,
    ending_cause TEXT,
    ending_utc_us INTEGER,
    ending_by TEXT,
    ending_reason TEXT,
    ending_spent_ns INTEGER,
    ending_seen_boot_ns INTEGER,
    ending_seen_in_boot TEXT,
    release_sent TEXT NOT NULL CHECK (release_sent IN ('no', 'yes', 'unknown')),
    release_answer TEXT,
    release_error TEXT,
    release_before TEXT,
    release_after TEXT,
    release_in_control INTEGER,
    release_tries INTEGER NOT NULL,
    over_cause TEXT,
    over_utc_us INTEGER,
    CHECK ((state = 'refused') = (outcome = 'refused')),
    CHECK ((state = 'over') = (over_cause IS NOT NULL)),
    CHECK (state NOT IN ('pending', 'applied', 'shadowed', 'unconfirmed', 'ending')
        OR (slot IS NOT NULL AND place IS NOT NULL AND sent_value IS NOT NULL
            AND ends_boot_ns IS NOT NULL AND ends_in_boot IS NOT NULL)),
    CHECK (state <> 'ending' OR ending_cause IS NOT NULL),
    CHECK ((ending_cause IS NULL) = (ending_spent_ns IS NULL)
        AND (ending_cause IS NULL) = (ending_seen_boot_ns IS NULL)
        AND (ending_cause IS NULL) = (ending_seen_in_boot IS NULL))
) STRICT";

/// In the order of their names.
pub(super) const INDEXES: &[(&str, &str)] = &[
    (
        "points_claim_by_id",
        "CREATE UNIQUE INDEX points_claim_by_id ON points_claim (claim)",
    ),
    (
        "points_claim_by_key",
        "CREATE UNIQUE INDEX points_claim_by_key ON points_claim (request_key)",
    ),
    // However the node fails, the file never holds two claims on one point that are open.
    (
        "points_claim_open",
        "CREATE UNIQUE INDEX points_claim_open ON points_claim (point)
    WHERE state NOT IN ('over', 'refused')",
    ),
];

pub(super) const SELECT_OPEN: &str =
    "SELECT * FROM points_claim WHERE state NOT IN ('over', 'refused') ORDER BY sequence";
pub(super) const SELECT_BY_ID: &str = "SELECT * FROM points_claim WHERE claim = ?1";
pub(super) const SELECT_BY_KEY: &str = "SELECT * FROM points_claim WHERE request_key = ?1";

/// Writes `claim` over its row, or makes a row for it.
pub(super) fn put(connection: &Connection, claim: &Claim) -> Result<(), StoreError> {
    let (names, values): (Vec<&str>, Vec<Sql>) = columns(claim).into_iter().unzip();
    let places: Vec<_> = (1..=names.len()).map(|place| format!("?{place}")).collect();
    let changes: Vec<_> = names
        .iter()
        .map(|name| format!("{name} = excluded.{name}"))
        .collect();
    let statement = format!(
        "INSERT INTO points_claim ({}) VALUES ({}) ON CONFLICT (claim) DO UPDATE SET {}",
        names.join(", "),
        places.join(", "),
        changes.join(", ")
    );
    let stored = connection.execute(&statement, params_from_iter(values));
    stored.map_err(|error| SHAPE.why(connection, error))?;
    Ok(())
}

/// Every column but the number of the row, with what it holds for `claim`.
fn columns(claim: &Claim) -> Vec<(&'static str, Sql)> {
    let Writer::PersonAsNamed(writer) = &claim.writer;
    let (asked_length, asked_end) = match claim.asked_end {
        AskedEnd::Default => (None, None),
        AskedEnd::After(length) => (Some(nanos(length)), None),
        AskedEnd::At(time) => (None, Some(micros(time))),
    };
    let hold = claim.hold.as_ref();
    let (shadowed_by, over_cause, is_abandoned) = match claim.state {
        ClaimState::Pending
        | ClaimState::Applied
        | ClaimState::Unconfirmed
        | ClaimState::Refused => (None, None, false),
        ClaimState::Shadowed { by } => (Some(by), None, false),
        ClaimState::Ending { is_abandoned } => (None, None, is_abandoned),
        ClaimState::Over(cause) => (None, Some(cause.code()), false),
    };
    let (outcome_by, outcome_code, outcome_text) = match &claim.outcome {
        Outcome::Unknown | Outcome::Applied => (None, None, None),
        Outcome::Shadowed { by } => (Some(*by), None, None),
        Outcome::Refused(refused) => (None, Some(refused.rule.code()), Some(&refused.text)),
        Outcome::Failed(failed) => (None, Some(failed.cause.code()), Some(&failed.text)),
    };
    let ending = claim.ending.as_ref();
    let under_way = claim.under_way.as_ref();
    let mut columns = vec![
        ("claim", claim.id.to_string().into()),
        (
            "request_key",
            text(claim.key.as_ref().map(RequestKey::as_str)),
        ),
        ("writer_kind", "person_as_named".to_owned().into()),
        ("writer", writer.as_str().to_owned().into()),
        ("point", claim.point.to_string().into()),
        ("level", claim.level.code().to_owned().into()),
        ("value", value_text(&claim.value).into()),
        ("unit", text(claim.unit.map(|unit| unit.unit.code()))),
        ("scale", text(claim.unit.map(|unit| scale_code(unit.scale)))),
        ("reason", claim.reason.as_str().to_owned().into()),
        ("asked_length_ns", asked_length.into()),
        ("asked_end_utc_us", asked_end.into()),
        ("made_utc_us", micros(claim.made.at).into()),
        ("made_boot_ns", instant(claim.made.on_boot_clock).into()),
        ("made_in_boot", claim.made.boot.as_str().to_owned().into()),
        ("clock_trusted", claim.made.clock_was_trusted.into()),
        ("slot", hold.map(|hold| hold.slot).into()),
        ("place", hold.map(|hold| hold.place.clone()).into()),
        ("sent_value", hold.map(|hold| value_text(&hold.sent)).into()),
        ("length_ns", hold.map(|hold| nanos(hold.length)).into()),
        ("ends_boot_ns", hold.map(|hold| instant(hold.ends)).into()),
        ("ends_in_boot", text(hold.map(|hold| hold.boot.as_str()))),
        (
            "ends_utc_us",
            hold.and_then(|hold| hold.ends_at).map(micros).into(),
        ),
        ("replaces", claim.replaces.map(|id| id.to_string()).into()),
        ("outcome", claim.outcome.code().to_owned().into()),
        ("outcome_shadowed_by", outcome_by.into()),
        ("outcome_code", text(outcome_code)),
        ("outcome_text", text(outcome_text.map(String::as_str))),
        ("state", claim.state.code().to_owned().into()),
        ("state_shadowed_by", shadowed_by.into()),
        ("abandoned", is_abandoned.into()),
        (
            "ending_cause",
            text(ending.map(|ending| ending.cause.code())),
        ),
        (
            "ending_utc_us",
            ending.map(|ending| micros(ending.at)).into(),
        ),
        (
            "ending_by",
            text(
                ending
                    .and_then(|ending| ending.by.as_ref())
                    .map(Writer::name),
            ),
        ),
        (
            "ending_reason",
            text(
                ending
                    .and_then(|ending| ending.reason.as_ref())
                    .map(FieldText::as_str),
            ),
        ),
        (
            "ending_spent_ns",
            under_way.map(|under_way| nanos(under_way.spent)).into(),
        ),
        (
            "ending_seen_boot_ns",
            under_way.map(|under_way| instant(under_way.seen)).into(),
        ),
        (
            "ending_seen_in_boot",
            text(under_way.map(|under_way| under_way.boot.as_str())),
        ),
        ("release_tries", claim.release_tries.into()),
        ("over_cause", text(over_cause)),
        ("over_utc_us", claim.over_at.map(micros).into()),
    ];
    columns.extend(attempt_columns(&WRITE, &claim.write));
    columns.extend(attempt_columns(&RELEASE, &claim.release));
    columns
}

/// The names of the columns of an attempt, in the order of `attempt_columns`.
type AttemptNames = [&'static str; 6];

const WRITE: AttemptNames = [
    "write_sent",
    "write_answer",
    "write_error",
    "write_before",
    "write_after",
    "write_in_control",
];

const RELEASE: AttemptNames = [
    "release_sent",
    "release_answer",
    "release_error",
    "release_before",
    "release_after",
    "release_in_control",
];

fn attempt_columns(names: &AttemptNames, attempt: &Attempt) -> [(&'static str, Sql); 6] {
    let [sent, answer, error, before, after, in_control] = *names;
    let (answered, refused) = match &attempt.answer {
        None => (None, None),
        Some(Answered::Accepted) => (Some("accepted"), None),
        Some(Answered::Refused(error)) => (Some("refused"), Some(error.as_str())),
        Some(Answered::Nothing) => (Some("nothing"), None),
    };
    [
        (sent, attempt.sent.code().to_owned().into()),
        (answer, text(answered)),
        (error, text(refused)),
        (before, attempt.before.as_ref().map(slot_text).into()),
        (after, attempt.after.as_ref().map(slot_text).into()),
        (in_control, attempt.in_control.into()),
    ]
}

/// The claim of `row`, which has every column of the table.
pub(super) fn read(row: &Row<'_>) -> Result<Claim, LedgerError> {
    claim(row).map_err(|column| unreadable(row, column))
}

/// That `column` of `row` cannot be read.
fn unreadable(row: &Row<'_>, column: &'static str) -> LedgerError {
    match row.get("sequence") {
        Ok(sequence) => LedgerError::Unreadable { sequence, column },
        Err(error) => failed(error),
    }
}

/// What `row` still says of its claim, of which `column` cannot be right.
pub(super) fn what_is_left(
    row: &Row<'_>,
    column: &'static str,
) -> Result<UnreadableClaim, LedgerError> {
    let place: Option<String> = get(row, "place").ok();
    // The end in UTC is there only for a claim that was made while the clock was trusted.
    let made_at = time(row, "made_utc_us").ok().flatten();
    let length = length(row, "length_ns").ok().flatten();
    let ends_at = time(row, "ends_utc_us").ok().flatten();
    Ok(UnreadableClaim {
        row: row.get("sequence").map_err(failed)?,
        column,
        claim: parsed(row, "claim").ok(),
        point: parsed(row, "point").ok(),
        level: coded(row, "level", Level::from_code).ok(),
        slot: slot(row).ok().flatten(),
        place: place.map(|place| FieldText::new(&place)),
        ends_at: ends_at.or_else(|| made_at?.checked_add(length?)),
    })
}

/// The claim, or the name of the column that cannot be read.
fn claim(row: &Row<'_>) -> Result<Claim, &'static str> {
    let state = state(row)?;
    let hold = hold(row)?;
    if state.is_open() && hold.is_none() {
        return Err("slot");
    }
    let ending = ending(row)?;
    let under_way = under_way(row)?;
    if ending.is_some() != under_way.is_some() {
        return Err("ending_spent_ns");
    }
    Ok(Claim {
        id: parsed(row, "claim")?,
        key: optional::<String>(row, "request_key")?
            .map(|key| RequestKey::new(&key).map_err(|_| "request_key"))
            .transpose()?,
        writer: person(get(row, "writer")?, "writer")?,
        point: parsed(row, "point")?,
        level: coded(row, "level", Level::from_code)?,
        value: coded(row, "value", value_from)?,
        unit: unit(row)?,
        reason: FieldText::new(&get::<String>(row, "reason")?),
        asked_end: asked_end(row)?,
        made: Made {
            at: time(row, "made_utc_us")?.ok_or("made_utc_us")?,
            on_boot_clock: instant_from(row, "made_boot_ns")?.ok_or("made_boot_ns")?,
            boot: boot(row, "made_in_boot")?,
            clock_was_trusted: get(row, "clock_trusted")?,
        },
        hold,
        replaces: optional_coded(row, "replaces", |id| id.parse().ok())?,
        outcome: outcome(row)?,
        state,
        write: attempt(row, &WRITE)?,
        ending,
        under_way,
        release: attempt(row, &RELEASE)?,
        release_tries: get(row, "release_tries")?,
        over_at: time(row, "over_utc_us")?,
        is_recorded: true,
    })
}

fn unit(row: &Row<'_>) -> Result<Option<PointUnit>, &'static str> {
    let unit = optional_coded(row, "unit", Unit::from_code)?;
    let scale = optional_coded(row, "scale", |code| {
        let mut scales = [Scale::Absolute, Scale::Difference].into_iter();
        scales.find(|scale| scale_code(*scale) == code)
    })?;
    match (unit, scale) {
        (Some(unit), Some(scale)) => Ok(Some(PointUnit { unit, scale })),
        (None, None) => Ok(None),
        _ => Err("scale"),
    }
}

fn asked_end(row: &Row<'_>) -> Result<AskedEnd, &'static str> {
    match (
        length(row, "asked_length_ns")?,
        time(row, "asked_end_utc_us")?,
    ) {
        (None, None) => Ok(AskedEnd::Default),
        (Some(length), None) => Ok(AskedEnd::After(length)),
        (None, Some(time)) => Ok(AskedEnd::At(time)),
        (Some(_), Some(_)) => Err("asked_end_utc_us"),
    }
}

fn hold(row: &Row<'_>) -> Result<Option<Hold>, &'static str> {
    let Some(slot) = slot(row)? else {
        return Ok(None);
    };
    // No claim is made that lasts longer, so this is not one that the node has made.
    let length = length(row, "length_ns")?.filter(|length| *length <= LONGEST_LEASE);
    Ok(Some(Hold {
        slot,
        place: get(row, "place")?,
        sent: coded(row, "sent_value", value_from)?,
        length: length.ok_or("length_ns")?,
        ends: instant_from(row, "ends_boot_ns")?.ok_or("ends_boot_ns")?,
        boot: boot(row, "ends_in_boot")?,
        ends_at: time(row, "ends_utc_us")?,
    }))
}

fn slot(row: &Row<'_>) -> Result<Option<u8>, &'static str> {
    let slot = optional(row, "slot")?;
    match slot {
        Some(0 | 17..) => Err("slot"),
        _ => Ok(slot),
    }
}

fn outcome(row: &Row<'_>) -> Result<Outcome, &'static str> {
    let text = || get::<String>(row, "outcome_text");
    Ok(match get::<String>(row, "outcome")?.as_str() {
        "unknown" => Outcome::Unknown,
        "applied" => Outcome::Applied,
        "shadowed" => Outcome::Shadowed {
            by: get(row, "outcome_shadowed_by")?,
        },
        "refused" => Outcome::Refused(Refused {
            rule: coded(row, "outcome_code", Refusal::from_code)?,
            text: text()?,
            try_again_in: None,
            altered_table: None,
        }),
        "failed" => Outcome::Failed(Failed {
            cause: coded(row, "outcome_code", EndCause::from_code)?,
            text: text()?,
        }),
        _ => return Err("outcome"),
    })
}

fn state(row: &Row<'_>) -> Result<ClaimState, &'static str> {
    Ok(match get::<String>(row, "state")?.as_str() {
        "pending" => ClaimState::Pending,
        "applied" => ClaimState::Applied,
        "shadowed" => ClaimState::Shadowed {
            by: get(row, "state_shadowed_by")?,
        },
        "unconfirmed" => ClaimState::Unconfirmed,
        "ending" => ClaimState::Ending {
            is_abandoned: get(row, "abandoned")?,
        },
        "over" => ClaimState::Over(coded(row, "over_cause", EndCause::from_code)?),
        "refused" => ClaimState::Refused,
        _ => return Err("state"),
    })
}

fn ending(row: &Row<'_>) -> Result<Option<Ending>, &'static str> {
    let Some(cause) = optional_coded(row, "ending_cause", EndCause::from_code)? else {
        return Ok(None);
    };
    let by = optional(row, "ending_by")?;
    let reason = optional::<String>(row, "ending_reason")?;
    Ok(Some(Ending {
        cause,
        at: time(row, "ending_utc_us")?.ok_or("ending_utc_us")?,
        by: by.map(|by| person(by, "ending_by")).transpose()?,
        reason: reason.map(|reason| FieldText::new(&reason)),
    }))
}

/// How long the end has been under way, if it is decided: all three columns, or none of them.
fn under_way(row: &Row<'_>) -> Result<Option<UnderWay>, &'static str> {
    let spent = length(row, "ending_spent_ns")?;
    let seen = instant_from(row, "ending_seen_boot_ns")?;
    let boot = optional_coded(row, "ending_seen_in_boot", |id| BootId::new(id).ok())?;
    match (spent, seen, boot) {
        (Some(spent), Some(seen), Some(boot)) => Ok(Some(UnderWay { spent, seen, boot })),
        (None, None, None) => Ok(None),
        (None, _, _) => Err("ending_spent_ns"),
        (_, None, _) => Err("ending_seen_boot_ns"),
        (_, _, None) => Err("ending_seen_in_boot"),
    }
}

fn attempt(row: &Row<'_>, names: &AttemptNames) -> Result<Attempt, &'static str> {
    let [sent, answer, error, before, after, in_control] = *names;
    let answer = match optional::<String>(row, answer)?.as_deref() {
        None => None,
        Some("accepted") => Some(Answered::Accepted),
        Some("refused") => Some(Answered::Refused(get(row, error)?)),
        Some("nothing") => Some(Answered::Nothing),
        Some(_) => return Err(answer),
    };
    Ok(Attempt {
        sent: coded(row, sent, Sent::from_code)?,
        answer,
        before: optional_coded(row, before, slot_from)?,
        after: optional_coded(row, after, slot_from)?,
        in_control: optional(row, in_control)?,
    })
}

// How one column is read. The error is the name of the column.

fn get<T: FromSql>(row: &Row<'_>, column: &'static str) -> Result<T, &'static str> {
    row.get(column).map_err(|_| column)
}

fn optional<T: FromSql>(row: &Row<'_>, column: &'static str) -> Result<Option<T>, &'static str> {
    get(row, column)
}

fn parsed<T: FromStr>(row: &Row<'_>, column: &'static str) -> Result<T, &'static str> {
    coded(row, column, |text| text.parse().ok())
}

fn coded<T>(
    row: &Row<'_>,
    column: &'static str,
    from: impl FnOnce(&str) -> Option<T>,
) -> Result<T, &'static str> {
    optional_coded(row, column, from)?.ok_or(column)
}

fn optional_coded<T>(
    row: &Row<'_>,
    column: &'static str,
    from: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, &'static str> {
    let text: Option<String> = optional(row, column)?;
    text.map(|text| from(&text).ok_or(column)).transpose()
}

fn time(row: &Row<'_>, column: &'static str) -> Result<Option<SystemTime>, &'static str> {
    let micros: Option<i64> = optional(row, column)?;
    micros
        .map(|micros| time_from_micros(micros).ok_or(column))
        .transpose()
}

fn length(row: &Row<'_>, column: &'static str) -> Result<Option<Duration>, &'static str> {
    let nanos: Option<i64> = optional(row, column)?;
    nanos
        .map(|nanos| {
            u64::try_from(nanos)
                .map(Duration::from_nanos)
                .map_err(|_| column)
        })
        .transpose()
}

fn instant_from(
    row: &Row<'_>,
    column: &'static str,
) -> Result<Option<MonotonicTime>, &'static str> {
    Ok(length(row, column)?.map(MonotonicTime::from_origin))
}

fn boot(row: &Row<'_>, column: &'static str) -> Result<BootId, &'static str> {
    coded(row, column, |id| BootId::new(id).ok())
}

fn person(name: String, column: &'static str) -> Result<Writer, &'static str> {
    let name = PersonName::new(&name).map_err(|_| column)?;
    Ok(Writer::PersonAsNamed(name))
}

// How one thing is written.

fn text(text: Option<&str>) -> Sql {
    text.map(str::to_owned).into()
}

const fn scale_code(scale: Scale) -> &'static str {
    match scale {
        Scale::Absolute => "absolute",
        Scale::Difference => "difference",
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Number(number) if number.is_nan() => format!("bits:{:016x}", number.to_bits()),
        // The shortest text that reads back as the same number.
        Value::Number(number) => format!("number:{number:?}"),
        Value::Boolean(state) => format!("boolean:{state}"),
        Value::Multistate(state) => format!("state:{state}"),
        Value::Text(text) => format!("text:{}", text.as_str()),
    }
}

fn value_from(text: &str) -> Option<Value> {
    let (kind, value) = text.split_once(':')?;
    Some(match kind {
        "number" => Value::Number(value.parse().ok().filter(|number: &f64| !number.is_nan())?),
        "bits" => {
            let number = f64::from_bits(u64::from_str_radix(value, 16).ok()?);
            Value::Number(Some(number).filter(|number| number.is_nan())?)
        }
        "boolean" => Value::Boolean(value.parse().ok()?),
        "state" => Value::Multistate(value.parse().ok()?),
        "text" => Value::Text(FieldText::new(value)),
        _ => return None,
    })
}

fn slot_text(slot: &Slot) -> String {
    match slot {
        Slot::Empty => "empty".to_owned(),
        Slot::Holds(value) => value_text(value),
        Slot::Unreadable => "unreadable".to_owned(),
    }
}

fn slot_from(text: &str) -> Option<Slot> {
    match text {
        "empty" => Some(Slot::Empty),
        "unreadable" => Some(Slot::Unreadable),
        value => value_from(value).map(Slot::Holds),
    }
}

/// The column holds 292 years.
fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

fn instant(time: MonotonicTime) -> i64 {
    nanos(time.since_origin())
}

/// Microseconds since 1970, rounded down, and negative before it: the clock of a machine that was never
/// set may say so.
fn micros(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_micros()).unwrap_or(i64::MAX),
        Err(before) => {
            let before = before.duration().as_nanos().div_ceil(1000);
            i64::try_from(before).map_or(i64::MIN, |before| -before)
        }
    }
}

fn time_from_micros(micros: i64) -> Option<SystemTime> {
    let distance = Duration::from_micros(micros.unsigned_abs());
    if micros < 0 {
        UNIX_EPOCH.checked_sub(distance)
    } else {
        UNIX_EPOCH.checked_add(distance)
    }
}

/// The time as the table holds it, so that a claim is the same before it is stored and after.
pub(in crate::command) fn to_the_microsecond(time: SystemTime) -> SystemTime {
    time_from_micros(micros(time)).unwrap_or(time)
}

/// The end as the table holds it.
pub(in crate::command) fn normal_end(end: AskedEnd) -> AskedEnd {
    match end {
        AskedEnd::Default => end,
        AskedEnd::After(length) => {
            AskedEnd::After(Duration::from_nanos(nanos(length).unsigned_abs()))
        }
        AskedEnd::At(time) => AskedEnd::At(to_the_microsecond(time)),
    }
}

/// The text as the table holds it, which does not say that it was cut.
pub(in crate::command) fn normal_text(text: &FieldText) -> FieldText {
    FieldText::new(text.as_str())
}

/// Whether `claim` was made by a request that asked for the same as `request`, by what the table holds of
/// both. The keys are not compared.
pub(in crate::command) fn is_same_request(claim: &Claim, request: &WriteRequest) -> bool {
    claim.writer == request.writer
        && claim.point == request.point
        && claim.level == request.level
        // By their texts: what is not a number differs from itself.
        && value_text(&claim.value) == value_text(&request.value)
        && claim.unit == request.unit
        && claim.reason.as_str() == request.reason.as_str()
        && claim.asked_end == normal_end(request.end)
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("is empty"),
            Self::Holds(Value::Number(number)) => write!(f, "holds {number}"),
            Self::Holds(Value::Boolean(state)) => write!(f, "holds {state}"),
            Self::Holds(Value::Multistate(state)) => write!(f, "holds the state {state}"),
            // It is somebody else's text.
            Self::Holds(Value::Text(_)) => f.write_str("holds a text"),
            Self::Unreadable => f.write_str("holds something that cannot be read"),
        }
    }
}
