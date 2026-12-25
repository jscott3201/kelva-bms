//! The row that says which event of a rule and equipment is the newest, the change that stores an event with it, and the one at
//! the end of a session.

use std::sync::LazyLock;

use kelva_base::id::EquipmentId;
use kelva_base::id::ServiceId;
use kelva_base::journal::{
    Act, Body, Entry, NEXT_NUMBER, NodeService, NotAnEntry, Stamp, Subject as Journalled, Who,
};
use kelva_base::store::{Prepared, Statement, Step};
use rusqlite::{Connection, OptionalExtension, Row};

use super::{SHAPE, StoreError};
use crate::event::{AnswerEvent, Evaluated, Subject};
use crate::journal::stopped::{RuleStopped, SessionEnd};
use crate::journal::{RuleAnswered, micros, nanos, time_from_micros};

/// The row has the number that the entry gets right after it. Nobody else appends before the change is over.
///
/// It changes nothing when the event is the newest one already, or when a newer one is stored: a session has no two events
/// that were due at the same time, and stores them in their order. It changes nothing either when somebody has raised the row.
/// So whoever hears that the event is there asks the row whether it is about this one.
static RAISE: LazyLock<String> = LazyLock::new(|| {
    format!(
        "INSERT INTO faults_newest_event (
        rule, equipment, session, due_ns, entry, last_evaluated_utc_us, not_evaluated_since_utc_us
    ) VALUES (
        :rule, :equipment, :session, :due_ns, {NEXT_NUMBER}, :last_evaluated_utc_us, :not_evaluated_since_utc_us
    ) ON CONFLICT (rule, equipment) DO UPDATE SET
        session = excluded.session, due_ns = excluded.due_ns, entry = excluded.entry,
        last_evaluated_utc_us = excluded.last_evaluated_utc_us,
        not_evaluated_since_utc_us = excluded.not_evaluated_since_utc_us
    WHERE faults_newest_event.session < excluded.session
        OR (faults_newest_event.session = excluded.session AND faults_newest_event.due_ns < excluded.due_ns)"
    )
});

/// The change that stores an event which `recorder` found at `found`: its entry in the journal, and the row. It stores both,
/// or neither when the event is stored already. So it can be tried again when nobody knows whether it was stored.
///
/// Two tries of an event differ in nothing but `is_late`. An error comes from the event itself and not from the store, so every
/// try has it: [`StoreError::TooMuch`] when the entry is longer than the journal takes.
pub(crate) fn insertion(
    event: &AnswerEvent,
    found: &Stamp,
    recorder: ServiceId,
    is_late: bool,
) -> Result<Prepared, StoreError> {
    let time = |time: Option<_>| time.map(micros).into();
    let values = vec![
        (":rule", event.subject.rule.clone().into()),
        (":equipment", event.subject.equipment.to_string().into()),
        (":session", integer(event.session).into()),
        (":due_ns", integer(nanos(event.due)).into()),
        (":last_evaluated_utc_us", time(event.evaluated.last)),
        (
            ":not_evaluated_since_utc_us",
            time(event.evaluated.not_since),
        ),
    ];
    let body = RuleAnswered::from(event);
    let entry = entry(recorder, event.subject.equipment, found.clone(), body)?;
    let append = match is_late {
        true => Step::AppendLate(entry),
        false => Step::Append(entry),
    };
    Ok(Prepared::of(
        Some(Statement::new(&RAISE, values)),
        vec![append],
    )?)
}

/// The number of the newest event stays, because the entry that goes with this is no event. A session that has none changes no
/// row.
const EVALUATED: &str = "\
    UPDATE faults_newest_event SET
        last_evaluated_utc_us = :last_evaluated_utc_us, not_evaluated_since_utc_us = :not_evaluated_since_utc_us
    WHERE rule = :rule AND equipment = :equipment AND session = :session";

/// The change with which `recorder` ends a session in order at `at`: the entry that says so, and in the row when the rule was
/// last evaluated. It stores both or neither, and neither when the row is not of this session.
///
/// It must not be tried again: a second one would store a second entry.
pub(crate) fn ending(
    end: &SessionEnd,
    at: Stamp,
    recorder: ServiceId,
) -> Result<Prepared, StoreError> {
    let Subject {
        rule, equipment, ..
    } = &end.subject;
    let time = |time: Option<_>| time.map(micros).into();
    let values = vec![
        (":rule", rule.clone().into()),
        (":equipment", equipment.to_string().into()),
        (":session", integer(end.session).into()),
        (":last_evaluated_utc_us", time(end.evaluated.last)),
        (":not_evaluated_since_utc_us", time(end.evaluated.not_since)),
    ];
    let entry = entry(recorder, *equipment, at, RuleStopped::from(end))?;
    let row = Statement::new(EVALUATED, values);
    Ok(Prepared::of(Some(row), vec![Step::Append(entry)])?)
}

/// What `recorder` has to say of `equipment` by itself.
fn entry(
    recorder: ServiceId,
    equipment: EquipmentId,
    stamp: Stamp,
    body: impl Body,
) -> Result<Entry, NotAnEntry> {
    Entry::of(Act {
        stamp,
        source: None,
        operation: None,
        actor: Who::Service {
            service: NodeService::EventRecorder,
            id: recorder,
        }
        .into(),
        subject: Journalled::of(equipment),
        others: Vec::new(),
        outcome: None,
        body,
    })
}

/// What the file says of the newest event of a rule and equipment.
#[derive(Debug, PartialEq)]
pub(crate) struct Newest {
    session: i64,
    due_ns: i64,
    /// The number of its entry.
    pub(crate) entry: u64,
    /// When the rule last gave an answer, by that event or by the end of its session. A time that cannot be one is left out:
    /// it is a label, and it keeps nobody from recording.
    pub(crate) evaluated: Evaluated,
}

impl Newest {
    const COLUMNS: &str =
        "session, due_ns, entry, last_evaluated_utc_us, not_evaluated_since_utc_us";

    fn read(row: &Row) -> rusqlite::Result<Self> {
        let time = |micros: Option<i64>| micros.and_then(time_from_micros);
        Ok(Self {
            session: row.get(0)?,
            due_ns: row.get(1)?,
            entry: row.get::<_, i64>(2)?.unsigned_abs(),
            evaluated: Evaluated {
                last: time(row.get(3)?),
                not_since: time(row.get(4)?),
            },
        })
    }

    /// The row of `subject`, or `None` when it has no event yet.
    pub(crate) fn of(
        connection: &Connection,
        subject: &Subject,
    ) -> Result<Option<Self>, StoreError> {
        let find = format!(
            "SELECT {} FROM faults_newest_event WHERE rule = ? AND equipment = ?",
            Self::COLUMNS
        );
        let names = [&subject.rule, &subject.equipment.to_string()];
        let found = connection.query_row(&find, names, Self::read).optional();
        found.map_err(|error| SHAPE.why(connection, error).into())
    }

    /// The row of every rule and equipment that has an event, with the two, in the order of their ids.
    pub(crate) fn all(connection: &Connection) -> Result<Vec<(String, String, Self)>, StoreError> {
        let find = format!(
            "SELECT {}, rule, equipment FROM faults_newest_event ORDER BY rule, equipment",
            Self::COLUMNS
        );
        let read = || {
            let mut statement = connection.prepare(&find)?;
            let rows =
                statement.query_map([], |row| Ok((row.get(5)?, row.get(6)?, Self::read(row)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        };
        read().map_err(|error| SHAPE.why(connection, error).into())
    }

    /// Whether it is about this event.
    pub(crate) fn is(&self, event: &AnswerEvent) -> bool {
        (self.session, self.due_ns) == (integer(event.session), integer(nanos(event.due)))
    }

    /// The session after this one. The store has no number for it after the last that there is, and the events of it would
    /// be taken for ones that are stored.
    pub(crate) fn next_session(&self) -> Result<u64, StoreError> {
        let next = self.session.checked_add(1).map(i64::unsigned_abs);
        next.ok_or(StoreError::Unreadable {
            sequence: self.entry,
            what: "session",
        })
    }
}

/// The integers of the store end at half of a `u64`. Nothing that is counted here gets there.
fn integer(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}
