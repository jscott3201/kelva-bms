//! Whether the chain holds, from its first entry to its last.
//!
//! No operation of the API and no command calls this yet, and the node does not do so by itself.
//!
//! # One view for each entry
//!
//! An entry and its side rows are read in one read transaction, so an entry that is appended meanwhile is there as a
//! whole or not at all. It ends before the next entry is read. While a transaction goes on the write-ahead log cannot
//! be emptied, and one for a whole journal would let it grow by all that the node writes during the check. Nothing is
//! lost by it: an entry that was stored never changes.

use std::fmt;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, Statement};

use super::bytes::{self, COVERED, Value};
use super::entry::{LONGEST_BODY, LONGEST_SUBJECT, MOST_OTHERS, Subject};
use super::{SHAPE, SUBJECT_SHAPE};
use crate::digest::Digest;
use crate::store::StoreError;

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    Integer,
    Text,
    Digest,
}

/// The columns that the hash covers, in its order, and what each holds. A text can have the same bytes as an integer
/// or a blob, and the hash is the same then, so the type is looked at as well.
pub(super) const COLUMNS: [(&str, Holds); COVERED] = [
    ("sequence", Holds::Integer),
    ("previous_hash", Holds::Digest),
    ("at_utc_us", Holds::Integer),
    ("recorded_late", Holds::Integer),
    ("clock_trusted", Holds::Integer),
    ("start", Holds::Integer),
    ("boot", Holds::Text),
    ("boot_ns", Holds::Integer),
    ("source_utc_us", Holds::Integer),
    ("kind", Holds::Text),
    ("operation", Holds::Text),
    ("actor_kind", Holds::Text),
    ("actor", Holds::Text),
    ("actor_name", Holds::Text),
    ("actor_sponsor", Holds::Text),
    ("actor_session", Holds::Text),
    ("actor_origin", Holds::Text),
    ("actor_known", Holds::Text),
    ("subject", Holds::Text),
    ("subject_kind", Holds::Text),
    ("outcome", Holds::Text),
    ("reason", Holds::Text),
    ("body", Holds::Text),
];

/// The lowest number of an entry from this one on, by the primary key.
pub(super) const NEXT_ENTRY: &str =
    "SELECT sequence FROM base_journal WHERE sequence >= ? ORDER BY sequence LIMIT 1";

/// The same of the side rows.
const NEXT_OTHER: &str =
    "SELECT sequence FROM base_journal_subject WHERE sequence >= ? ORDER BY sequence LIMIT 1";

/// An entry by its number and its hash. The one of the last entry stands for the whole journal up to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Head {
    /// Its number.
    pub sequence: u64,
    /// Its hash.
    pub hash: Digest,
}

/// What a [check](check_chain) has found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct Checked {
    /// The last entry up to which the chain holds. `None` when there is none.
    pub reached: Option<Head>,
    /// Where the chain breaks first. `None` when it holds to its end, and then [`reached`](Self::reached) is the
    /// newest entry.
    pub broken: Option<Broken>,
}

/// A number at which something is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken {
    /// The first number at which it is. The first entry has 1, so one below that is of a row that no node has written.
    pub sequence: i64,
    /// What is wrong there.
    pub how: Damage,
}

/// What can be wrong at one number of the journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// There is no entry with this number, and there is one with a higher number.
    Missing,
    /// There is an entry, and it cannot be read: a value is of another type than its column, is no text, is empty, or
    /// is longer than any of an entry. Or the file is damaged there, or the number is below 1.
    Unreadable,
    /// The hash of the entry is not that of its columns and its side rows. One of them was altered, or the hash was.
    Altered,
    /// The entry has the hash of what it says, and does not follow the entry before it: that one has another hash than
    /// the one that is kept here. One of the two was written anew.
    NotNext,
    /// There is no entry with this number or a higher one, and there are side rows of one. Below 1, where no entry can
    /// be, the number is that of the side rows.
    WithoutEntry,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let number = self.sequence;
        let what = match self.how {
            Damage::Missing => "is missing",
            Damage::Unreadable => "cannot be read",
            Damage::Altered => "was altered: it has not the hash of what it says",
            Damage::NotNext => "does not follow the one before it: that one has another hash",
            Damage::WithoutEntry if number < 1 => {
                let first = "and the first entry has the number 1";
                return write!(f, "the node journal has ids for an entry {number}, {first}");
            }
            Damage::WithoutEntry => {
                "is missing, and only ids that it or a later one named are there"
            }
        };
        write!(f, "the entry {number} of the node journal {what}")
    }
}

/// Looks at every entry of the journal, from the number 1 on, and stops at the first where the chain is broken.
///
/// `reader` has the tables of [`SHAPE`] and [`SUBJECT_SHAPE`], such as one from
/// [`open_to_read`](crate::store::open_to_read), and no transaction going on. Others may append meanwhile: the check
/// goes on until there is no next entry. It keeps one entry in memory, and takes as long as the journal is.
///
/// # What a check cannot show
///
/// A chain that holds says that nothing in it was altered on its own. Whoever can write to the file can also cut off
/// its newest entries, or write one anew with all that follow it, and what is left is a chain that holds. Only a
/// [`Head`] that was kept outside of the node shows either. So a check gives the last number and hash that it
/// [reached](Checked::reached), to be compared with such a head. When the head from outside is an older one, the
/// entry with its number has to have its hash.
///
/// An entry that somebody alters after the check has passed it is found by the next check.
///
/// The check reads each entry by its number. Whether the indexes fit the tables, whether every row is in its place, and
/// whether the number of each side row is one at all is a question for SQLite's own `PRAGMA integrity_check`.
///
/// # Errors
///
/// [`StoreError`] when the store does not let the check go on, so that nobody knows whether the chain holds. A broken
/// chain is no error: [`Checked::broken`] has it.
pub fn check_chain(reader: &Connection) -> Result<Checked, StoreError> {
    let mut reached = None;
    let broken = match first_broken(reader, &mut reached) {
        Ok(None) => None,
        Ok(Some(broken)) => Some(confirmed(reader, broken)?),
        Err(error) => {
            let next = reached.map_or(1, |head| head.sequence.cast_signed().saturating_add(1));
            Some(error.at(reader, next)?)
        }
    };
    Ok(Checked { reached, broken })
}

/// An error is about the entry after the one that is `reached`.
fn first_broken(
    reader: &Connection,
    reached: &mut Option<Head>,
) -> Result<Option<Broken>, NotRead> {
    let mut entries = Entries::of(reader)?;
    let mut previous = [0; 32];
    let view = reader.unchecked_transaction()?;
    if let Some(broken) = below_the_first(&view)? {
        return Ok(Some(broken));
    }
    drop(view);
    for sequence in 1..=i64::MAX {
        let view = reader.unchecked_transaction()?;
        let read = entries.read(sequence, |entry| {
            let [_, previous_hash, ..] = &entry.columns;
            (*previous_hash == (&previous).into(), entry.hash)
        });
        let Some((is_next, hash)) = read? else {
            return after_the_last(&view, sequence);
        };
        if !is_next {
            let how = Damage::NotNext;
            return Ok(Some(Broken { sequence, how }));
        }
        previous = *hash.as_bytes();
        let sequence = sequence.unsigned_abs();
        *reached = Some(Head { sequence, hash });
    }
    Ok(None)
}

/// What is there with a number that no entry has.
fn below_the_first(view: &Connection) -> Result<Option<Broken>, NotRead> {
    let rows = [
        (NEXT_ENTRY, Damage::Unreadable),
        (NEXT_OTHER, Damage::WithoutEntry),
    ];
    let mut lowest: Option<Broken> = None;
    for (question, how) in rows {
        if let Some(sequence) = first_from(view, question, i64::MIN)?
            && sequence < lowest.map_or(1, |broken| broken.sequence)
        {
            lowest = Some(Broken { sequence, how });
        }
    }
    Ok(lowest)
}

/// What is there although there is no entry with the number `next`.
///
/// Side rows between two entries need no look of their own: the number of theirs that is missing is found first.
fn after_the_last(view: &Connection, next: i64) -> Result<Option<Broken>, NotRead> {
    if first_from(view, NEXT_ENTRY, next)?.is_some() {
        let (sequence, how) = (next, Damage::Missing);
        return Ok(Some(Broken { sequence, how }));
    }
    let left = first_from(view, NEXT_OTHER, next)?;
    let (sequence, how) = (next, Damage::WithoutEntry);
    Ok(left.map(|_| Broken { sequence, how }))
}

pub(super) fn first_from(
    view: &Connection,
    question: &str,
    from: i64,
) -> rusqlite::Result<Option<i64>> {
    let found = view.query_row(question, [from], |row| row.get(0));
    found.optional()
}

/// `broken`, unless one of the tables has another shape than here. That is why then, and no entry is damaged.
fn confirmed(reader: &Connection, broken: Broken) -> Result<Broken, StoreError> {
    let mut shapes = [SHAPE, SUBJECT_SHAPE].into_iter();
    match shapes.find(|shape| shape.is_altered(reader)) {
        Some(shape) => Err(StoreError::OtherShape(shape.name)),
        None => Ok(broken),
    }
}

/// Why a statement on the two tables failed with `error`.
pub(super) fn why(reader: &Connection, error: rusqlite::Error) -> StoreError {
    let is_the_side = SUBJECT_SHAPE.is_altered(reader);
    let shape = if is_the_side { SUBJECT_SHAPE } else { SHAPE };
    shape.why(reader, error)
}

/// Why an entry was not read.
#[derive(Debug)]
pub(super) enum NotRead {
    /// The entry itself.
    Damaged(Damage),
    /// The store, and nobody knows what the entry is like.
    Store(rusqlite::Error),
}

impl NotRead {
    /// What is wrong with the entry `sequence`, which was the one to be read.
    pub(super) fn at(self, reader: &Connection, sequence: i64) -> Result<Broken, StoreError> {
        match self {
            Self::Damaged(how) => confirmed(reader, Broken { sequence, how }),
            Self::Store(error) => Err(why(reader, error)),
        }
    }
}

impl From<Damage> for NotRead {
    fn from(how: Damage) -> Self {
        Self::Damaged(how)
    }
}

impl From<rusqlite::Error> for NotRead {
    fn from(error: rusqlite::Error) -> Self {
        if is_of_a_page(&error) {
            Self::Damaged(Damage::Unreadable)
        } else {
            Self::Store(error)
        }
    }
}

/// Whether a page of the file is damaged on which the answer should be.
pub(super) fn is_of_a_page(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(ErrorCode::DatabaseCorrupt)
}

/// An entry as the store has it. Its hash was worked out from the rest, and is the one that the store has.
pub(super) struct Stored<'a> {
    /// The values of [`COLUMNS`].
    pub(super) columns: [Value<'a>; COVERED],
    /// Its side rows, in the order in which the hash takes them.
    pub(super) others: Vec<Subject>,
    pub(super) hash: Digest,
    /// How many bytes the hash covers.
    pub(super) size: usize,
}

/// Reads entries by their numbers.
pub(super) struct Entries<'a> {
    entry: Statement<'a>,
    others: Statement<'a>,
}

impl<'a> Entries<'a> {
    pub(super) fn of(reader: &'a Connection) -> rusqlite::Result<Self> {
        let columns = COLUMNS.map(|(name, _)| bounded(name, LONGEST_BODY));
        let (columns, hash) = (columns.join(", "), bounded("hash", LONGEST_BODY));
        let [id, kind] = ["subject", "subject_kind"].map(|name| bounded(name, LONGEST_SUBJECT));
        Ok(Self {
            entry: reader.prepare(&format!(
                "SELECT {columns}, {hash} FROM base_journal WHERE sequence = ?"
            ))?,
            others: reader.prepare(&format!(
                "SELECT {id}, {kind} FROM base_journal_subject WHERE sequence = ? ORDER BY subject"
            ))?,
        })
    }

    /// Gives `take` the entry with this number, once it is known that its hash is right. `None` when there is no such
    /// entry. The caller has a read transaction, so that the entry and its side rows are of one moment.
    pub(super) fn read<T>(
        &mut self,
        sequence: i64,
        take: impl FnOnce(&Stored<'_>) -> T,
    ) -> Result<Option<T>, NotRead> {
        let mut rows = self.entry.query([sequence])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        if sequence < 1 {
            return Err(Damage::Unreadable.into());
        }
        let columns = columns_of(row)?;
        let others = others_of(&mut self.others, sequence)?;
        let bytes = bytes::of(&columns, &others);
        let hash = Digest::of(&bytes);
        if row.get_ref(COVERED)? != ValueRef::Blob(hash.as_bytes()) {
            return Err(Damage::Altered.into());
        }
        let entry = Stored {
            columns,
            others,
            hash,
            size: bytes.len(),
        };
        Ok(Some(take(&entry)))
    }
}

/// The column `name`, or a number in the place of a text or a blob that has more than `most` bytes. That is of the wrong
/// type for its column, and SQLite does not load what is too long.
fn bounded(name: &str, most: usize) -> String {
    format!("iif(octet_length({name}) > {most}, 0, {name})")
}

fn columns_of<'a>(row: &'a Row<'_>) -> Result<[Value<'a>; COVERED], NotRead> {
    let mut columns = [const { Value::Missing }; COVERED];
    for (place, (column, (_, holds))) in columns.iter_mut().zip(COLUMNS).enumerate() {
        *column = match (row.get_ref(place)?, holds) {
            (ValueRef::Null, _) => Value::Missing,
            (ValueRef::Integer(number), Holds::Integer) => number.into(),
            (ValueRef::Blob(digest), Holds::Digest) if !digest.is_empty() => Value::Blob(digest),
            (stored, Holds::Text) => text_of(stored)?.into(),
            _ => return Err(Damage::Unreadable.into()),
        };
    }
    Ok(columns)
}

fn others_of(rows: &mut Statement<'_>, sequence: i64) -> Result<Vec<Subject>, NotRead> {
    let mut rows = rows.query([sequence])?;
    let mut others = Vec::new();
    while let Some(row) = rows.next()? {
        if others.len() == MOST_OTHERS {
            return Err(Damage::Unreadable.into());
        }
        let (id, kind) = (text_of(row.get_ref(0)?)?, text_of(row.get_ref(1)?)?);
        others.push(Subject::as_stored(id.to_owned(), kind.to_owned()));
    }
    Ok(others)
}

/// No node writes an empty text. In a CSV it would be the same as a missing one.
fn text_of(stored: ValueRef<'_>) -> Result<&str, Damage> {
    match stored {
        ValueRef::Text(text) if !text.is_empty() => {
            std::str::from_utf8(text).map_err(|_| Damage::Unreadable)
        }
        _ => Err(Damage::Unreadable),
    }
}
