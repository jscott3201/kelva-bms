//! The two tables of the drafts, and every statement on them.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::SystemTime;

use kelva_base::id::DraftId;
use kelva_base::journal::{ActorWords, NodeService};
use kelva_base::redacted::Personal;
use kelva_base::store::{Shape, StoreError};
use rusqlite::types::FromSql;
use rusqlite::{Error, OptionalExtension, Row, Transaction, named_params};
use serde_json::Value;

use super::filling::{FilledBy, Filling};
use super::{
    Draft, DraftChange, DraftRef, DraftRefused, LARGEST_CALL, LARGEST_DRAFT, LONGEST_PAGE,
    LONGEST_REASON, LONGEST_ROW, MOST_IN_A_DRAFT, Made, NewRow, Source, State,
};
use crate::canonical;
use crate::load;
use crate::record::Record;
use crate::revision::time_from_micros;
use crate::rows::{Fields, RowId};
use crate::value::{LONGEST_TEXT, is_line};

/// The drafts. The id, the title, the author and the time of the opening are never written over.
///
/// What `filling` begins with is the mark of a draft that is [being filled](super::filling): what fills it and how many
/// changes that takes, both or neither. The two numbers of site revisions are there exactly for a rollback.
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
    discarded_utc_us INTEGER,
    discarded_by TEXT,
    filling TEXT CHECK (filling IN ('rollback', 'node_file')),
    filling_first INTEGER CHECK (filling_first > 0),
    filling_last INTEGER CHECK (filling_last >= filling_first),
    filling_changes INTEGER CHECK (filling_changes > 0),
    CHECK ((site_revision IS NULL) = (state <> 'published')),
    CHECK ((discarded_utc_us IS NULL) = (state <> 'discarded')),
    CHECK ((discarded_by IS NULL) = (state <> 'discarded')),
    CHECK ((filling_first IS NULL) = (filling IS NOT 'rollback')),
    CHECK ((filling_last IS NULL) = (filling IS NOT 'rollback')),
    CHECK ((filling_changes IS NULL) = (filling IS NULL)),
    CHECK (filling IS NULL OR state <> 'published')
) STRICT",
    indexes: &[
        (
            "model_draft_by_id",
            "CREATE UNIQUE INDEX model_draft_by_id ON model_draft (id)",
        ),
        // No two drafts are the same site revision.
        (
            "model_draft_by_site_revision",
            "CREATE UNIQUE INDEX model_draft_by_site_revision ON model_draft (site_revision)",
        ),
    ],
};

/// The changes of the drafts. A row is written once, but for the two columns that say that it was taken back.
///
/// There is no index by the row that a change is of. The rows of a call come in no order, so each would write another
/// page of it, and all that while nobody else can write: it made a full call hold the lock up to five times as long.
/// Whoever looks for a row reads through the changes of its draft, for which nobody has to wait.
pub(super) const CHANGES: Shape = Shape {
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
    read_in INTEGER CHECK (read_in > 0),
    before TEXT,
    after TEXT,
    taken_back_utc_us INTEGER,
    taken_back_by TEXT,
    CHECK (before IS NOT after),
    CHECK ((taken_back_utc_us IS NULL) = (taken_back_by IS NULL))
) STRICT",
    indexes: &[(
        "model_draft_change_by_draft",
        "CREATE UNIQUE INDEX model_draft_change_by_draft ON model_draft_change (draft, ordinal)",
    )],
};

/// The tables of the drafts.
pub const SHAPES: [Shape; 2] = [DRAFTS, CHANGES];

/// What a draft makes of a row.
pub(crate) struct Drafted {
    /// The site revision in which its author has read the row before the draft changed it.
    pub(crate) read_in: Option<u64>,
    /// The row as it is there. A change is only taken while the head has the same, and so the first change of the row
    /// has it as what the row was.
    pub(crate) read: Option<Fields>,
    /// The row as it is to be.
    pub(crate) after: Option<Fields>,
}

pub(super) fn open(
    change: &Transaction<'_>,
    id: DraftId,
    title: &str,
    author: &Personal<String>,
    at_utc_us: i64,
) -> Result<(), StoreError> {
    let insert = "\
INSERT INTO model_draft (id, title, author, opened_utc_us, state, revision)
VALUES (?, ?, ?, ?, 'open', 1)";
    let author = author.reveal_personal();
    let row = (id.to_string(), title, author, at_utc_us);
    let done = change.execute(insert, row).map(drop);
    done.map_err(|error| DRAFTS.why(change, error))
}

/// Puts the mark on a draft that is as new as this change.
pub(super) fn mark(
    change: &Transaction<'_>,
    id: DraftId,
    filling: Filling,
) -> Result<(), StoreError> {
    let update = "\
UPDATE model_draft SET filling = ?2, filling_first = ?3, filling_last = ?4, filling_changes = ?5 WHERE id = ?1";
    // No revision has a number that does not fit.
    let (first, last) = match filling.by {
        FilledBy::Rollback { first, last } => (Some(first as i64), Some(last as i64)),
        FilledBy::NodeFile => (None, None),
    };
    let (code, changes) = (filling.by.code(), filling.changes as i64);
    let row = (id.to_string(), code, first, last, changes);
    let done = change.execute(update, row).map(drop);
    done.map_err(|error| DRAFTS.why(change, error))
}

/// Takes the mark away when the draft has `changes` changes and the mark says that these are all. Gives whether it is so.
pub(super) fn unmark_when_whole(
    change: &Transaction<'_>,
    id: DraftId,
    changes: usize,
) -> Result<bool, StoreError> {
    let update = "\
UPDATE model_draft SET filling = NULL, filling_first = NULL, filling_last = NULL, filling_changes = NULL
WHERE id = ?1 AND filling_changes = ?2 AND ?2 = (SELECT count(*) FROM model_draft_change WHERE draft = ?1)";
    let done = change.execute(update, (id.to_string(), changes as i64));
    let done = done.map(|rows| rows == 1);
    done.map_err(|error| DRAFTS.why(change, error))
}

/// The last revision of an open draft. The opening gives it the first, and every other step adds a change or takes one back,
/// for which each has one time.
const LAST_REVISION: u64 = 1 + 2 * MOST_IN_A_DRAFT as u64;

/// A text that is longer than the node writes it is not even read: SQLite knows the length without that. The id is
/// compared in the row itself, because what is found by the index has the id that the index says.
pub(super) fn find(moment: &Transaction<'_>, id: DraftId) -> Result<Option<Draft>, DraftRefused> {
    let fits = "\
SELECT (SELECT it.id FROM model_draft AS it WHERE it.rowid = model_draft.rowid) IS ?1,
    max(ifnull(octet_length(title), 0), ifnull(octet_length(state), 0), ifnull(octet_length(filling), 0)) <= ?2
    AND max(ifnull(octet_length(author), 0), ifnull(octet_length(discarded_by), 0)) <= ?3
FROM model_draft WHERE id = ?1";
    let why = |error| DRAFTS.why(moment, error);
    let bounds = (
        id.to_string(),
        LONGEST_TEXT as i64,
        ActorWords::LONGEST_STORED as i64,
    );
    let fits = moment.query_row(fits, bounds, |row| Ok((row.get(0)?, row.get(1)?)));
    match fits.optional().map_err(why)? {
        None => return Ok(None),
        Some((false, _)) => return Err(DraftRefused::Altered("id")),
        Some((_, false)) => return Err(DraftRefused::Altered("the length of a text")),
        Some((true, true)) => {}
    }
    let sql = "SELECT * FROM model_draft WHERE id = ?";
    let draft = moment.query_row(sql, [id.to_string()], |row| Ok(draft(row, id)));
    draft.map_err(why)?.map(Some)
}

fn draft(row: &Row<'_>, id: DraftId) -> Result<Draft, DraftRefused> {
    let title: String = column(row, "title")?;
    if !is_line(&title, LONGEST_TEXT) {
        return Err(DraftRefused::Altered("title"));
    }
    let site_revision: Option<i64> = column(row, "site_revision")?;
    let site_revision = site_revision.map(|it| number(it, "site_revision"));
    let discarded = done(row, "discarded_by", "discarded_utc_us")?;
    let state: String = column(row, "state")?;
    let state = match (&*state, site_revision.transpose()?, &discarded) {
        ("open", None, None) => State::Open,
        ("published", Some(revision), None) => State::Published(revision),
        ("discarded", None, Some(_)) => State::Discarded,
        _ => return Err(DraftRefused::Altered("state")),
    };
    let revision = number(column(row, "revision")?, "revision")?;
    // The step that ends a draft gives it one more.
    if revision > LAST_REVISION + u64::from(state != State::Open) {
        return Err(DraftRefused::Altered("revision"));
    }
    let filling = filling(row)?;
    if filling.is_some() && matches!(state, State::Published(_)) {
        return Err(DraftRefused::Altered("filling"));
    }
    Ok(Draft {
        at: DraftRef { id, revision },
        title,
        author: actor(row, "author")?.ok_or(DraftRefused::Altered("author"))?,
        opened_at: time(row, "opened_utc_us")?.ok_or(DraftRefused::Altered("opened_utc_us"))?,
        state,
        filling,
        discarded,
    })
}

/// The mark, when it is one that the node writes.
fn filling(row: &Row<'_>) -> Result<Option<Filling>, DraftRefused> {
    let code: Option<String> = column(row, "filling")?;
    let number_of = |name| {
        let found: Option<i64> = column(row, name)?;
        found.map(|it| number(it, name)).transpose()
    };
    let (first, last) = (number_of("filling_first")?, number_of("filling_last")?);
    let changes = number_of("filling_changes")?;
    let by = match (code.as_deref(), first, last) {
        (None, None, None) if changes.is_none() => return Ok(None),
        (Some("rollback"), Some(first), Some(last)) if first <= last => {
            Some(FilledBy::Rollback { first, last })
        }
        (Some("node_file"), None, None) => Some(FilledBy::NodeFile),
        _ => None,
    };
    let changes = changes.filter(|changes| *changes <= MOST_IN_A_DRAFT as u64);
    let mark = by.zip(changes).map(|(by, changes)| Filling {
        by,
        changes: changes as usize,
    });
    mark.map(Some).ok_or(DraftRefused::Altered("filling"))
}

/// Whether another draft than this one is the site revision with this number.
pub(super) fn is_another_draft(
    moment: &Transaction<'_>,
    id: DraftId,
    site_revision: u64,
) -> Result<bool, StoreError> {
    let sql = "SELECT EXISTS (SELECT 1 FROM model_draft WHERE site_revision = ? AND id <> ?)";
    // No revision has a number that does not fit.
    let which = (site_revision as i64, id.to_string());
    let found = moment.query_row(sql, which, |row| row.get(0));
    found.map_err(|error| DRAFTS.why(moment, error))
}

/// The draft that is the site revision with this number. `None` also when somebody has altered its id, which nobody can name
/// then.
pub(super) fn of_site_revision(
    moment: &Transaction<'_>,
    site_revision: u64,
) -> Result<Option<DraftId>, StoreError> {
    // The length only bounds the memory: a longer text is no id either.
    let sql = "\
SELECT CASE WHEN octet_length(id) <= ?2 THEN id END FROM model_draft WHERE site_revision = ?1";
    // No revision has a number that does not fit.
    let which = (site_revision as i64, LONGEST_TEXT as i64);
    let id = moment.query_row(sql, which, |row| {
        let id = row.get_ref(0)?.as_str().ok();
        Ok(id.and_then(|id| id.parse().ok()))
    });
    let id = id.optional().map_err(|error| DRAFTS.why(moment, error))?;
    Ok(id.flatten())
}

/// Gives the draft its next revision, and this state. `discarded` is who gave it up and when.
pub(super) fn raise(
    change: &Transaction<'_>,
    id: DraftId,
    state: State,
    discarded: Option<(&Personal<String>, i64)>,
) -> Result<(), StoreError> {
    let id = id.to_string();
    let done = match state {
        State::Published(revision) => {
            let update = "\
UPDATE model_draft SET state = 'published', site_revision = ?2, revision = revision + 1 WHERE id = ?1";
            // No revision has a number that does not fit.
            change.execute(update, (id, revision as i64))
        }
        // They leave the site revision out, or a draft that its index has lost could not be discarded.
        State::Open | State::Discarded => {
            let update = "\
UPDATE model_draft SET state = ?2, discarded_by = ?3, discarded_utc_us = ?4, revision = revision + 1 WHERE id = ?1";
            let (who, at_utc_us) = discarded.unzip();
            let who = who.map(Personal::reveal_personal);
            change.execute(update, (id, state.code(), who, at_utc_us))
        }
    };
    let done = done.map(drop);
    done.map_err(|error| DRAFTS.why(change, error))
}

/// How many changes the draft has. It reads none of them, only the index.
pub(crate) fn count(moment: &Transaction<'_>, id: DraftId) -> Result<usize, StoreError> {
    let sql = "SELECT count(*) FROM model_draft_change WHERE draft = ?";
    let count = moment.query_row(sql, [id.to_string()], |row| row.get::<_, i64>(0));
    let count = count.map(|count| count as usize);
    count.map_err(|error| CHANGES.why(moment, error))
}

/// How many changes the draft has, and how many bytes they take of [`LARGEST_DRAFT`].
///
/// Whoever reads or compares a text of a change asks for this first: it is an error when one is longer than the node
/// writes it, which SQLite knows without reading the text, when there are more changes or bytes than a draft can have, and
/// also when the numbers of the changes have a gap.
pub(super) fn size(moment: &Transaction<'_>, id: DraftId) -> Result<(usize, usize), DraftRefused> {
    let sql = "\
SELECT count(*), coalesce(min(ordinal), 1), coalesce(max(ordinal), 0), coalesce(sum(octet_length(key)
    + ifnull(octet_length(reason), 0) + ifnull(octet_length(before), 0) + ifnull(octet_length(after), 0)), 0),
    coalesce(max(max(octet_length(source), octet_length(record), octet_length(key)) > ?2
        OR max(octet_length(actor), ifnull(octet_length(taken_back_by), 0)) > ?3
        OR ifnull(octet_length(reason), 0) > ?4
        OR ifnull(octet_length(before), 0) > ?5 OR ifnull(octet_length(after), 0) > ?6), FALSE)
FROM model_draft_change WHERE draft = ?1";
    let bounds = (
        id.to_string(),
        LONGEST_TEXT as i64,
        ActorWords::LONGEST_STORED as i64,
        LONGEST_REASON as i64,
        LARGEST_CALL as i64,
        LONGEST_ROW as i64,
    );
    let found = moment.query_row(sql, bounds, |row| {
        let numbers = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        Ok((numbers, row.get(4)?))
    });
    let (numbers, is_too_long): ((i64, i64, i64, i64), bool) =
        found.map_err(|error| CHANGES.why(moment, error))?;
    let (count, first, last, bytes) = numbers;
    // No two have the same number.
    if first != 1 || last != count {
        return Err(DraftRefused::Altered("ordinal"));
    }
    let (count, bytes) = (count as usize, bytes as usize);
    if is_too_long {
        Err(DraftRefused::Altered("the length of a text"))
    } else if count > MOST_IN_A_DRAFT {
        Err(DraftRefused::Altered("the number of the changes"))
    } else if bytes > LARGEST_DRAFT {
        Err(DraftRefused::Altered("the size of all changes together"))
    } else {
        Ok((count, bytes))
    }
}

/// What the draft has made of each of these rows, for those of which a change counts. A row is named by its record and
/// its key. It is in memory only until `keeps` has said what is wanted of it.
pub(super) fn made<'a, T>(
    moment: &Transaction<'_>,
    id: DraftId,
    wanted: impl Iterator<Item = (&'a str, &'a str)>,
    keeps: impl Fn(Made) -> T,
) -> Result<BTreeMap<(&'a str, &'a str), T>, DraftRefused> {
    let mut wanted: Vec<_> = wanted.collect();
    wanted.sort_unstable();
    wanted.dedup();
    // The number of the last change that counts of each.
    let mut last = vec![None; wanted.len()];
    let mut is_altered = false;
    numbers_and_rows(moment, id, MOST_IN_A_DRAFT, |ordinal, row| match row {
        Some(row) => {
            if let Ok(at) = wanted.binary_search(&row) {
                last[at] = Some(ordinal);
            }
        }
        None => is_altered = true,
    })?;
    if is_altered {
        return Err(DraftRefused::Altered("key"));
    }
    let id = id.to_string();
    let why = |error| CHANGES.why(moment, error);
    let one = "SELECT after, read_in FROM model_draft_change WHERE draft = ? AND ordinal = ?";
    let mut query = moment.prepare(one).map_err(why)?;
    let mut made = BTreeMap::new();
    for (name, ordinal) in wanted.into_iter().zip(last) {
        let Some(ordinal) = ordinal else {
            continue;
        };
        let found = query.query_row((&id, ordinal), |row| Ok(made_of(row)));
        made.insert(name, keeps(found.map_err(why)??));
    }
    Ok(made)
}

fn made_of(row: &Row<'_>) -> Result<Made, DraftRefused> {
    let (row, read_in) = (column::<Option<String>>(row, "after")?, read_in(row)?);
    // Or what somebody has altered would be stored once more, as what the row was.
    fields(row.as_deref(), "after")?;
    Ok(Made { row, read_in })
}

fn read_in(row: &Row<'_>) -> Result<Option<u64>, DraftRefused> {
    let revision: Option<i64> = column(row, "read_in")?;
    revision.map(|it| number(it, "read_in")).transpose()
}

/// The number of the last change that counts of the row that this one is of. `None` when this one does not count.
pub(super) fn last_of_its_row(
    moment: &Transaction<'_>,
    id: DraftId,
    ordinal: i64,
) -> Result<Option<u64>, DraftRefused> {
    let sql = "\
SELECT max(other.ordinal) FROM model_draft_change AS this
JOIN model_draft_change AS other
    ON other.record = this.record AND other.key = this.key AND other.draft = this.draft
WHERE this.draft = ? AND this.ordinal = ? AND this.taken_back_by IS NULL AND other.taken_back_by IS NULL";
    let last = moment.query_row(sql, (id.to_string(), ordinal), |row| row.get(0));
    let last: Option<i64> = last.map_err(|error| CHANGES.why(moment, error))?;
    last.map(|last| number(last, "ordinal")).transpose()
}

pub(super) fn add(
    change: &Transaction<'_>,
    id: DraftId,
    rows: &[NewRow],
    who: &Personal<String>,
    at_utc_us: i64,
) -> Result<(), StoreError> {
    let insert = "\
INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, reason, record, key, read_in, before, after)
VALUES (:draft, :ordinal, :at_utc_us, :actor, :source, :reason, :record, :key, :read_in, :before, :after)";
    let why = |error| CHANGES.why(change, error);
    let id = id.to_string();
    let mut insert = change.prepare(insert).map_err(why)?;
    for row in rows {
        let columns = named_params! {
            ":draft": id,
            ":ordinal": row.ordinal,
            ":at_utc_us": at_utc_us,
            ":actor": who.reveal_personal(),
            ":source": row.source.code(),
            ":reason": row.reason,
            ":record": row.record,
            ":key": row.key,
            // Every revision that there is has a number that fits.
            ":read_in": row.read_in.map(|revision| revision as i64),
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
    who: &Personal<String>,
    at_utc_us: i64,
) -> Result<(), StoreError> {
    let update = "\
UPDATE model_draft_change SET taken_back_utc_us = ?3, taken_back_by = ?4 WHERE draft = ?1 AND ordinal = ?2";
    let row = (id.to_string(), ordinal, at_utc_us, who.reveal_personal());
    let done = change.execute(update, row).map(drop);
    done.map_err(|error| CHANGES.why(change, error))
}

pub(super) fn changes(
    declared: &[Record],
    moment: &Transaction<'_>,
    id: DraftId,
    after: i64,
) -> Result<Vec<DraftChange>, DraftRefused> {
    size(moment, id)?;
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
        let texts = ["key", "reason", "before", "after"];
        for text in texts {
            bytes += length(column::<Option<String>>(row, text)?.as_deref());
        }
        changes.push(change(declared, row)?);
    }
    Ok(changes)
}

fn change(declared: &[Record], row: &Row<'_>) -> Result<DraftChange, DraftRefused> {
    let id = row_id(row)?;
    if !declared.iter().any(|record| record.name == id.record) {
        return Err(DraftRefused::Altered("record"));
    }
    let reason: Option<String> = column(row, "reason")?;
    if reason
        .as_ref()
        .is_some_and(|it| !is_line(it, LONGEST_REASON))
    {
        return Err(DraftRefused::Altered("reason"));
    }
    let source: String = column(row, "source")?;
    let source = Source::ALL.into_iter().find(|it| it.code() == source);
    let [before, after] = ["before", "after"].map(|name| {
        let text: Option<String> = column(row, name)?;
        fields(text.as_deref(), name)
    });
    Ok(DraftChange {
        ordinal: number(column(row, "ordinal")?, "ordinal")?,
        row: id,
        by: actor(row, "actor")?.ok_or(DraftRefused::Altered("actor"))?,
        at: time(row, "at_utc_us")?.ok_or(DraftRefused::Altered("at_utc_us"))?,
        source: source.ok_or(DraftRefused::Altered("source"))?,
        reason,
        read_in: read_in(row)?,
        before: before?,
        after: after?,
        taken_back: done(row, "taken_back_by", "taken_back_utc_us")?,
    })
}

/// What a draft makes of each row that it changes, as the texts that the store has. A change that was taken back counts
/// for nothing.
pub(crate) struct Texts(BTreeMap<RowId, Text>);

/// The first change of a row says what its author has read, and the last one what is wanted.
struct Text {
    read_in: Option<u64>,
    read: Option<String>,
    after: Option<String>,
}

/// The texts of the draft with this id. Whoever calls this has asked for the [`size`] of it in the same moment.
pub(crate) fn texts(moment: &Transaction<'_>, id: DraftId) -> Result<Texts, DraftRefused> {
    let sql = "\
SELECT record, key, read_in, before, after FROM model_draft_change
WHERE draft = ? AND taken_back_by IS NULL ORDER BY ordinal";
    let why = |error| CHANGES.why(moment, error);
    let mut query = moment.prepare(sql).map_err(why)?;
    let mut rows = query.query([id.to_string()]).map_err(why)?;
    let mut texts = BTreeMap::new();
    while let Some(row) = rows.next().map_err(why)? {
        let after = column(row, "after")?;
        match texts.entry(row_id(row)?) {
            Entry::Vacant(place) => drop(place.insert(Text {
                read_in: read_in(row)?,
                read: column(row, "before")?,
                after,
            })),
            Entry::Occupied(mut found) => found.get_mut().after = after,
        }
    }
    Ok(Texts(texts))
}

impl Texts {
    /// The rows, in the order in which they come out of everything here.
    pub(crate) fn rows(&self) -> impl Iterator<Item = &RowId> {
        self.0.keys()
    }

    /// What the rows take in memory once they are read, as [`load`] counts it.
    pub(crate) fn weight(&self) -> usize {
        let texts = self.0.values().flat_map(|it| [&it.read, &it.after]);
        let texts = texts.flatten().map(|text| load::weight(text));
        let rows = self.0.keys().map(|row| load::beside_the_fields(&row.key));
        rows.chain(texts).sum()
    }

    /// Each row as it is to be.
    pub(crate) fn after(self) -> Result<BTreeMap<RowId, Option<Fields>>, DraftRefused> {
        let rows = self.0.into_iter();
        let rows = rows.map(|(row, text)| Ok((row, fields(text.after.as_deref(), "after")?)));
        rows.collect()
    }

    /// Each row with all that is known of it.
    pub(crate) fn drafted(self) -> impl Iterator<Item = Result<(RowId, Drafted), DraftRefused>> {
        self.0.into_iter().map(|(row, text)| {
            let drafted = Drafted {
                read_in: text.read_in,
                read: fields(text.read.as_deref(), "before")?,
                after: fields(text.after.as_deref(), "after")?,
            };
            Ok((row, drafted))
        })
    }
}

/// The open drafts that this service has opened, in the order in which they are stored, and at most one more than `most`.
/// `None` is for one whose altered id does not lead to it: it is no id, nobody finds it, or it is that of another draft.
///
/// The author says whose a draft is, by [the service](ActorWords::service) and not by the id that it had then. One whose
/// author nobody can read is nobody's.
pub(super) fn open_of(
    moment: &Transaction<'_>,
    service: NodeService,
    most: usize,
) -> Result<Vec<Option<DraftId>>, StoreError> {
    // The lengths only bound the memory: a longer text is no id and no author either.
    let sql = "\
SELECT CASE WHEN octet_length(id) <= ?1
        AND rowid = (SELECT it.rowid FROM model_draft AS it WHERE it.id = model_draft.id) THEN id END,
    CASE WHEN octet_length(author) <= ?2 THEN author END
FROM model_draft WHERE state = 'open' ORDER BY rowid";
    let why = |error| DRAFTS.why(moment, error);
    let mut query = moment.prepare(sql).map_err(why)?;
    let bounds = (LONGEST_TEXT as i64, ActorWords::LONGEST_STORED as i64);
    let mut rows = query.query(bounds).map_err(why)?;
    let mut found = Vec::new();
    while found.len() <= most
        && let Some(row) = rows.next().map_err(why)?
    {
        let [id, author] = [row.get_ref(0), row.get_ref(1)];
        let (id, author) = (id.map_err(why)?.as_str(), author.map_err(why)?.as_str());
        let author = author
            .ok()
            .and_then(|author| ActorWords::from_stored(author).ok());
        if author.and_then(|author| author.service()) == Some(service) {
            found.push(id.ok().and_then(|id| id.parse().ok()));
        }
    }
    Ok(found)
}

/// The newest open drafts other than this one, at most `most` of them, and how many there are in all.
pub(crate) fn other_open(
    moment: &Transaction<'_>,
    id: DraftId,
    most: usize,
) -> Result<(Vec<DraftId>, usize), StoreError> {
    let why = |error| DRAFTS.why(moment, error);
    let sql = "\
SELECT id, (SELECT count(*) FROM model_draft WHERE state = 'open' AND id <> ?1)
FROM model_draft WHERE state = 'open' AND id <> ?1 ORDER BY opened_utc_us DESC, id DESC LIMIT ?2";
    let mut query = moment.prepare(sql).map_err(why)?;
    let mut rows = query.query((id.to_string(), most as i64)).map_err(why)?;
    let (mut newest, mut count) = (Vec::new(), 0);
    while let Some(row) = rows.next().map_err(why)? {
        count = row.get::<_, i64>(1).map_err(why)? as usize;
        // Somebody has altered one that is no id, and nobody can name it.
        let id = row.get_ref(0).map_err(why)?.as_str().ok();
        newest.extend(id.and_then(|id| id.parse::<DraftId>().ok()));
    }
    Ok((newest, count))
}

/// Gives `each` the number of every change of the draft that counts, in their order, with the record and the key of its
/// row, or `None` for a row that the node cannot have written. That is no error, because the draft can be another one
/// than the caller asks about.
///
/// Gives how many changes there were, also of those that were taken back. It looks at no more than `most` of them.
pub(crate) fn numbers_and_rows(
    moment: &Transaction<'_>,
    id: DraftId,
    most: usize,
    mut each: impl FnMut(i64, Option<(&str, &str)>),
) -> Result<usize, StoreError> {
    let sql = "\
SELECT ordinal, taken_back_by IS NULL, CASE WHEN octet_length(record) <= ?3 THEN record END,
    CASE WHEN octet_length(key) <= ?3 THEN key END
FROM model_draft_change WHERE draft = ?1 ORDER BY ordinal LIMIT ?2";
    let why = |error| CHANGES.why(moment, error);
    let mut query = moment.prepare(sql).map_err(why)?;
    let which = (id.to_string(), most as i64, LONGEST_TEXT as i64);
    let mut rows = query.query(which).map_err(why)?;
    let mut count = 0;
    while let Some(row) = rows.next().map_err(why)? {
        count += 1;
        if row.get(1).map_err(why)? {
            let [record, key] = [row.get_ref(2), row.get_ref(3)];
            let (record, key) = (record.map_err(why)?, key.map_err(why)?);
            let row_id = record.as_str().ok().zip(key.as_str().ok());
            each(row.get(0).map_err(why)?, row_id);
        }
    }
    Ok(count)
}

/// Which row a change is of. Whether the record is declared is not looked at.
fn row_id(row: &Row<'_>) -> Result<RowId, DraftRefused> {
    let id = RowId {
        record: column(row, "record")?,
        key: column(row, "key")?,
    };
    if !is_line(&id.key, LONGEST_TEXT) {
        return Err(DraftRefused::Altered("key"));
    }
    Ok(id)
}

/// The value of a column. One of a kind that the node does not write there is one that somebody has altered.
fn column<T: FromSql>(row: &Row<'_>, name: &'static str) -> Result<T, DraftRefused> {
    row.get(name).map_err(|error| match error {
        Error::InvalidColumnType(..)
        | Error::FromSqlConversionFailure(..)
        | Error::IntegralValueOutOfRange(..)
        | Error::Utf8Error(..) => DraftRefused::Altered(name),
        _ => DraftRefused::Store(error.into()),
    })
}

/// A number that counts from 1.
fn number(found: i64, name: &'static str) -> Result<u64, DraftRefused> {
    let number = u64::try_from(found).ok().filter(|number| *number > 0);
    number.ok_or(DraftRefused::Altered(name))
}

fn actor(row: &Row<'_>, name: &'static str) -> Result<Option<ActorWords>, DraftRefused> {
    let text: Option<String> = column(row, name)?;
    let actor = text.map(|text| ActorWords::from_stored(&text));
    actor.transpose().map_err(|_| DraftRefused::Altered(name))
}

/// Who did something and when, from two columns that both have something or both have nothing.
fn done(
    row: &Row<'_>,
    by: &'static str,
    at: &'static str,
) -> Result<Option<(ActorWords, SystemTime)>, DraftRefused> {
    match (actor(row, by)?, time(row, at)?) {
        (Some(who), Some(when)) => Ok(Some((who, when))),
        (None, None) => Ok(None),
        _ => Err(DraftRefused::Altered(by)),
    }
}

fn time(row: &Row<'_>, name: &'static str) -> Result<Option<SystemTime>, DraftRefused> {
    let time = column::<Option<i64>>(row, name)?.map(time_from_micros);
    time.map(|time| time.ok_or(DraftRefused::Altered(name)))
        .transpose()
}

/// The fields in the text of a row, when it is the text that the node writes for them.
fn fields(text: Option<&str>, name: &'static str) -> Result<Option<Fields>, DraftRefused> {
    let Some(text) = text else {
        return Ok(None);
    };
    let fields = match canonical::read(text) {
        Ok(Value::Object(fields)) => fields,
        _ => return Err(DraftRefused::Altered(name)),
    };
    match canonical::write_row(&fields, text.len(), canonical::DEPTH_OF_A_ROW) {
        Ok(written) if written == text => Ok(Some(fields)),
        _ => Err(DraftRefused::Altered(name)),
    }
}

/// The bytes of a text that may not be there.
pub(super) fn length(text: Option<&str>) -> usize {
    text.map_or(0, str::len)
}
