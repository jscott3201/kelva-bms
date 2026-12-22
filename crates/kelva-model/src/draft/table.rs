//! The two tables of the drafts, and every statement on them.

use kelva_base::id::DraftId;
use kelva_base::journal::ActorWords;
use kelva_base::store::{Shape, StoreError};
use rusqlite::types::Type;
use rusqlite::{Error, OptionalExtension, Row, Transaction, named_params};
use serde_json::Value;

use super::{
    Draft, DraftChange, DraftRef, DraftRefused, LARGEST_CALL, LONGEST_PAGE, NewRow, Source, State,
};
use crate::canonical;
use crate::revision::time_from_micros;
use crate::rows::{Fields, RowId};

/// The drafts. Only `state`, `revision` and `site_revision` of a row are ever written over.
const DRAFTS: Shape = Shape {
    name: "model_draft",
    table: "\
CREATE TABLE model_draft (
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    author TEXT NOT NULL,
    opened_utc_us INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('open', 'published', 'discarded')),
    revision INTEGER NOT NULL CHECK (revision > 0),
    site_revision INTEGER CHECK (site_revision > 0),
    CHECK ((site_revision IS NULL) = (state <> 'published'))
) STRICT",
    indexes: &[(
        "model_draft_by_id",
        "CREATE UNIQUE INDEX model_draft_by_id ON model_draft (id)",
    )],
};

/// The changes of the drafts. A row is written once, but for the two columns that say that it was taken back.
const CHANGES: Shape = Shape {
    name: "model_draft_change",
    table: "\
CREATE TABLE model_draft_change (
    draft TEXT NOT NULL REFERENCES model_draft (id),
    ordinal INTEGER NOT NULL CHECK (ordinal > 0),
    at_utc_us INTEGER NOT NULL,
    actor TEXT NOT NULL,
    source TEXT NOT NULL CHECK (
        source IN ('workspace', 'command_line', 'text_file', 'agent', 'node')
    ),
    reason TEXT,
    record TEXT NOT NULL,
    key TEXT NOT NULL,
    before TEXT,
    after TEXT,
    taken_back_utc_us INTEGER,
    taken_back_by TEXT,
    CHECK (before IS NOT after),
    CHECK ((taken_back_utc_us IS NULL) = (taken_back_by IS NULL))
) STRICT",
    indexes: &[
        (
            "model_draft_change_by_draft",
            "CREATE UNIQUE INDEX model_draft_change_by_draft ON model_draft_change (draft, ordinal)",
        ),
        (
            "model_draft_change_by_row",
            "CREATE INDEX model_draft_change_by_row ON model_draft_change (record, key, draft, ordinal)",
        ),
    ],
};

/// The tables of the drafts.
pub const SHAPES: [Shape; 2] = [DRAFTS, CHANGES];

pub(super) fn open(
    change: &Transaction<'_>,
    id: DraftId,
    title: &str,
    author: &str,
    at_utc_us: i64,
) -> Result<(), StoreError> {
    let insert = "\
INSERT INTO model_draft (id, title, author, opened_utc_us, state, revision)
VALUES (?, ?, ?, ?, 'open', 1)";
    let row = (id.to_string(), title, author, at_utc_us);
    let done = change.execute(insert, row).map(drop);
    done.map_err(|error| DRAFTS.why(change, error))
}

pub(super) fn find(moment: &Transaction<'_>, id: DraftId) -> Result<Option<Draft>, StoreError> {
    let sql = "SELECT * FROM model_draft WHERE id = ?";
    let found = moment.query_row(sql, [id.to_string()], |row| {
        let state: String = row.get("state")?;
        let site_revision: Option<i64> = row.get("site_revision")?;
        let state = match (&*state, site_revision) {
            ("open", None) => State::Open,
            ("published", Some(revision)) => State::Published(revision.unsigned_abs()),
            ("discarded", None) => State::Discarded,
            _ => return Err(not_ours("this is no state of a draft")),
        };
        let revision = row.get::<_, i64>("revision")?.unsigned_abs();
        Ok(Draft {
            at: DraftRef { id, revision },
            title: row.get("title")?,
            author: actor(&row.get::<_, String>("author")?)?,
            opened_at: time(row.get("opened_utc_us")?)?,
            state,
        })
    });
    let found = found.optional();
    found.map_err(|error| DRAFTS.why(moment, error))
}

/// Gives the draft its next revision, and this state.
pub(super) fn raise(change: &Transaction<'_>, id: DraftId, state: State) -> Result<(), StoreError> {
    let update = "\
UPDATE model_draft SET state = ?2, site_revision = ?3, revision = revision + 1 WHERE id = ?1";
    let site_revision = match state {
        // No revision has a number that does not fit.
        State::Published(revision) => Some(revision as i64),
        State::Open | State::Discarded => None,
    };
    let row = (id.to_string(), state.code(), site_revision);
    let done = change.execute(update, row).map(drop);
    done.map_err(|error| DRAFTS.why(change, error))
}

/// How many changes the draft has, and how many bytes their rows have.
pub(super) fn size(moment: &Transaction<'_>, id: DraftId) -> Result<(usize, usize), StoreError> {
    let sql = "\
SELECT count(*), coalesce(sum(coalesce(octet_length(before), 0) + coalesce(octet_length(after), 0)), 0)
FROM model_draft_change WHERE draft = ?";
    let found = moment.query_row(sql, [id.to_string()], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
    });
    let (count, bytes) = found.map_err(|error| CHANGES.why(moment, error))?;
    Ok((count as usize, bytes as usize))
}

/// What the draft has made of this row last. `None` when no change of it counts.
pub(super) fn latest(
    moment: &Transaction<'_>,
    id: DraftId,
    (record, key): (&str, &str),
) -> Result<Option<Option<String>>, StoreError> {
    let sql = "\
SELECT after FROM model_draft_change
WHERE record = ? AND key = ? AND draft = ? AND taken_back_by IS NULL ORDER BY ordinal DESC LIMIT 1";
    let found = moment.query_row(sql, (record, key, id.to_string()), |row| row.get(0));
    let found = found.optional();
    found.map_err(|error| CHANGES.why(moment, error))
}

/// The number of the last change that counts of the row that this one is of. `None` when this one does not count.
pub(super) fn last_of_its_row(
    moment: &Transaction<'_>,
    id: DraftId,
    ordinal: i64,
) -> Result<Option<i64>, StoreError> {
    let sql = "\
SELECT max(other.ordinal) FROM model_draft_change AS this
JOIN model_draft_change AS other
    ON other.record = this.record AND other.key = this.key AND other.draft = this.draft
WHERE this.draft = ? AND this.ordinal = ? AND this.taken_back_by IS NULL AND other.taken_back_by IS NULL";
    let found = moment.query_row(sql, (id.to_string(), ordinal), |row| row.get(0));
    found.map_err(|error| CHANGES.why(moment, error))
}

pub(super) fn add(
    change: &Transaction<'_>,
    id: DraftId,
    rows: &[NewRow],
    who: &str,
    at_utc_us: i64,
) -> Result<(), StoreError> {
    let insert = "\
INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, reason, record, key, before, after)
VALUES (:draft, :ordinal, :at_utc_us, :actor, :source, :reason, :record, :key, :before, :after)";
    let why = |error| CHANGES.why(change, error);
    let id = id.to_string();
    let mut insert = change.prepare(insert).map_err(why)?;
    for row in rows {
        let columns = named_params! {
            ":draft": id,
            ":ordinal": row.ordinal,
            ":at_utc_us": at_utc_us,
            ":actor": who,
            ":source": row.source.code(),
            ":reason": row.reason,
            ":record": row.record,
            ":key": row.key,
            ":before": row.before,
            ":after": row.after,
        };
        insert.execute(columns).map_err(why)?;
    }
    Ok(())
}

pub(super) fn take_back(
    change: &Transaction<'_>,
    id: DraftId,
    ordinal: i64,
    who: &str,
    at_utc_us: i64,
) -> Result<(), StoreError> {
    let update = "\
UPDATE model_draft_change SET taken_back_utc_us = ?3, taken_back_by = ?4 WHERE draft = ?1 AND ordinal = ?2";
    let row = (id.to_string(), ordinal, at_utc_us, who);
    let done = change.execute(update, row).map(drop);
    done.map_err(|error| CHANGES.why(change, error))
}

pub(super) fn changes(
    moment: &Transaction<'_>,
    id: DraftId,
    after: i64,
) -> Result<Vec<DraftChange>, DraftRefused> {
    let sql =
        "SELECT * FROM model_draft_change WHERE draft = ? AND ordinal > ? ORDER BY ordinal LIMIT ?";
    let why = |error| CHANGES.why(moment, error);
    let mut query = moment.prepare(sql).map_err(why)?;
    let mut rows = query
        .query((id.to_string(), after, LONGEST_PAGE as i64))
        .map_err(why)?;
    let (mut changes, mut bytes) = (Vec::new(), 0);
    while bytes < LARGEST_CALL
        && let Some(row) = rows.next().map_err(why)?
    {
        let (before, after) = texts(row).map_err(why)?;
        bytes += length(&before) + length(&after);
        let (before, after) = (fields(before)?, fields(after)?);
        changes.push(change(row, before, after).map_err(why)?);
    }
    Ok(changes)
}

fn change(
    row: &Row<'_>,
    before: Option<Fields>,
    after: Option<Fields>,
) -> rusqlite::Result<DraftChange> {
    let source: String = row.get("source")?;
    let source = Source::ALL.into_iter().find(|it| it.code() == source);
    let taken_back = match row.get::<_, Option<String>>("taken_back_by")? {
        Some(by) => Some((actor(&by)?, time(row.get("taken_back_utc_us")?)?)),
        None => None,
    };
    Ok(DraftChange {
        ordinal: row.get::<_, i64>("ordinal")?.unsigned_abs(),
        row: row_id(row)?,
        by: actor(&row.get::<_, String>("actor")?)?,
        at: time(row.get("at_utc_us")?)?,
        source: source.ok_or_else(|| not_ours("this is no source of a change"))?,
        reason: row.get("reason")?,
        before,
        after,
        taken_back,
    })
}

/// `value` as the JSON that a column has.
pub(super) fn json(value: &ActorWords) -> Result<String, StoreError> {
    let text = serde_json::to_string(value);
    text.map_err(|error| Error::ToSqlConversionFailure(error.into()).into())
}

fn actor(text: &str) -> rusqlite::Result<ActorWords> {
    // The error of the reader can repeat a part of the text, and a name is in it.
    serde_json::from_str(text).map_err(|_| not_ours("this says of nobody who it was"))
}

fn time(utc_us: i64) -> rusqlite::Result<std::time::SystemTime> {
    time_from_micros(utc_us).ok_or_else(|| not_ours("this is no time"))
}

fn row_id(row: &Row<'_>) -> rusqlite::Result<RowId> {
    Ok(RowId {
        record: row.get("record")?,
        key: row.get("key")?,
    })
}

fn texts(row: &Row<'_>) -> rusqlite::Result<(Option<String>, Option<String>)> {
    Ok((row.get("before")?, row.get("after")?))
}

fn fields(text: Option<String>) -> Result<Option<Fields>, canonical::Refused> {
    match text.map(|text| canonical::read(&text)).transpose()? {
        None => Ok(None),
        Some(Value::Object(fields)) => Ok(Some(fields)),
        Some(_) => Err(canonical::Refused {
            reason: canonical::Reason::NotJson,
            at: None,
        }),
    }
}

/// The bytes of a row that may not be there.
pub(super) fn length(row: &Option<String>) -> usize {
    row.as_ref().map_or(0, String::len)
}

/// A column says something that the node does not write.
fn not_ours(what: &'static str) -> Error {
    Error::FromSqlConversionFailure(0, Type::Text, what.into())
}
