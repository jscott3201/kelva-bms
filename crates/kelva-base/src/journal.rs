//! The node journal: what happened, when, and who did it, in one append-only table for the whole node.
//!
//! Every crate [appends](append) its own entries, each inside the [change](crate::store::Writer::change) that it
//! tells of. The change and its entry are stored together or not at all, and the store has one writer at a time.
//! So there is one sequence without a gap for the node, and whoever reads the journal keeps one number.
//!
//! # Making an entry
//!
//! Each crate has one closed list of the kinds of its entries, with the type of the body of each: [`journal_kinds!`]
//! makes it. Nothing else can be an entry.
//!
//! 1. [`Stamps`] gives the [`Stamp`] of the act when it happens. Nothing else does.
//! 2. [`Entry::of`] checks the [`Act`] and makes the entry of it, before the transaction. It refuses a body or a
//!    number of ids past a [`Cap`], and that is not an error of the store. After it only the store can keep the entry
//!    out.
//! 3. [`append`] gives it its number and its hash and writes it. An entry whose act went ahead before it could be
//!    stored is [appended late](append_late) and keeps the stamp of the act.
//!
//! Order is by the number and never by a time: a clock can be set back.
//!
//! # A second try
//!
//! When [nobody knows](crate::store::ChangeError::NotKnown) whether a change is stored, its entry may be there too.
//! Whoever tries again looks first whether the change is there, inside the closure of the new change, and then
//! appends nothing. The journal cannot do that for them: to it the second entry is another one.
//!
//! # The chain
//!
//! Each entry has a SHA-256 over all of its columns, over its rows in the side table and over the hash of the entry
//! before it. The first one has 32 zero bytes there. So a row that somebody alters or takes away in the middle can
//! be found. The bytes are those of the note, "What the hash covers", and one entry with its bytes is held in a test.
//! [`check_chain`] names every number at which the chain is broken, and [`export`] writes a range of the entries in a
//! form from which somebody outside of the node can work out the hashes again.
//!
//! # Reading it
//!
//! A [`Reader`] gives the entries after a [`Cursor`], page by page. The cursor has the [id of the journal](journal_id), so
//! that nobody goes on in another one by a number alone. A crate that wants only the entries of [one kind](page_of_kind)
//! gets them without a walk through the others.
//!
//! # Nothing is deleted
//!
//! There is no limit on how long the journal gets, and nothing here deletes or changes a row.
//!
//! # The tables
//!
//! `base_journal` and `base_journal_subject` are an append-only log. The other two are entity tables: `base_service` has
//! the id that this site has for each [part of the node that acts on its own](NodeService), and
//! `base_journal_identity` that of the journal.
//!
//! The design is the data schema note, `docs/design/data-and-service-patterns.md` (AIO-446), "Shared types and the
//! journal envelope", and the alarms and events note, `docs/design/alarms-events.md` (AIO-10), "The journal".

mod actor;
mod bytes;
mod check;
mod entry;
mod export;
mod identity;
mod kinds;
mod newest;
mod numbers;
mod of_kind;
mod reader;
#[cfg(any(test, feature = "journal-schemas"))]
pub mod schemas;
mod service;
mod stamp;
mod stored;

use std::error::Error;
use std::fmt;

use rusqlite::{OptionalExtension, Transaction, params_from_iter};

pub use self::actor::{Actor, ActorWords, Mark, Name, NotAnActor, NotKept, Who};
pub use self::check::{
    Before, Break, Broken, ChainPlace, Checked, Damage, Hashes, Head, MOST_BREAKS, NotAPlace,
    OpenBreak, Stopped, check_chain,
};
pub use self::entry::{
    Act, Cap, Entry, LONGEST_BODY, MOST_OTHERS, NotAnEntry, Outcome, PartKind, Subject,
};
pub use self::export::{Filter, Format, NotExported, export};
pub use self::identity::{SHAPE as IDENTITY_SHAPE, journal_id};
pub use self::kinds::{Body, EntryKind};
pub use self::newest::{NoEntry, last_of_a_run, newest_entry, newest_of_another_boot};
pub use self::of_kind::{PageOfKind, entry_of_kind, last_of_kind, page_of_kind};
pub use self::reader::{Cursor, NoPage, Page, PageEnd, Reader};
pub use self::service::{NodeService, SHAPE as SERVICE_SHAPE};
pub use self::stamp::{NotAStart, Stamp, Stamps};
pub use self::stored::StoredEntry;
use crate::digest::Digest;
pub use crate::journal_kinds;
use crate::store::{Shape, StoreError};

/// The table of the entries. The columns that the hash covers come first, in the order in which it does.
pub const SHAPE: Shape = Shape {
    name: "base_journal",
    table: "\
CREATE TABLE base_journal (
    sequence INTEGER PRIMARY KEY CHECK (sequence > 0),
    previous_hash BLOB NOT NULL CHECK (length(previous_hash) = 32),
    at_utc_us INTEGER NOT NULL,
    recorded_late INTEGER NOT NULL CHECK (recorded_late IN (0, 1)),
    clock_trusted INTEGER NOT NULL CHECK (clock_trusted IN (0, 1)),
    start INTEGER CHECK (start > 0),
    boot TEXT NOT NULL,
    boot_ns INTEGER NOT NULL CHECK (boot_ns >= 0),
    source_utc_us INTEGER,
    kind TEXT NOT NULL,
    operation TEXT,
    actor_kind TEXT NOT NULL CHECK (
        actor_kind IN ('person', 'agent', 'application', 'node_service', 'at_the_device')
    ),
    actor TEXT,
    actor_name TEXT,
    actor_sponsor TEXT,
    actor_session TEXT,
    actor_origin TEXT,
    actor_known TEXT CHECK (actor_known IN ('signed_in', 'given_by_caller', 'own')),
    subject TEXT NOT NULL,
    subject_kind TEXT NOT NULL,
    outcome TEXT CHECK (outcome IN ('applied', 'shadowed', 'refused', 'failed', 'unknown')),
    reason TEXT,
    body TEXT NOT NULL,
    hash BLOB NOT NULL CHECK (length(hash) = 32),
    CHECK ((actor_known IS NULL) = (actor_kind = 'at_the_device')),
    CHECK ((actor_name IS NULL) = (actor_known IS NULL)),
    CHECK ((actor IS NULL) = (actor_known IS NULL OR actor_known = 'given_by_caller')),
    CHECK ((reason IS NULL) = (outcome IS NULL OR outcome NOT IN ('refused', 'failed')))
) STRICT",
    indexes: &[
        (
            "base_journal_by_kind",
            "CREATE INDEX base_journal_by_kind ON base_journal (kind, sequence)",
        ),
        (
            "base_journal_by_subject",
            "CREATE INDEX base_journal_by_subject ON base_journal (subject, sequence)",
        ),
    ],
};

/// The table of what an entry touched beside its subject, each id once for an entry. Without row numbers of its own,
/// so its rows lie in the order in which the hash of an entry takes them.
pub const SUBJECT_SHAPE: Shape = Shape {
    name: "base_journal_subject",
    table: "\
CREATE TABLE base_journal_subject (
    sequence INTEGER NOT NULL REFERENCES base_journal (sequence),
    subject TEXT NOT NULL,
    subject_kind TEXT NOT NULL,
    PRIMARY KEY (sequence, subject)
) STRICT, WITHOUT ROWID",
    indexes: &[(
        "base_journal_subject_by_subject",
        "CREATE INDEX base_journal_subject_by_subject ON base_journal_subject (subject, sequence)",
    )],
};

macro_rules! next_number {
    () => {
        "(SELECT coalesce(max(sequence), 0) + 1 FROM base_journal)"
    };
}

/// The number that the next entry gets, as an expression for a statement of SQLite in the same change: 1 for the first entry.
/// [`append`] asks for it too, so a row that has it and is written before the append has the number of that entry.
///
/// After the highest number that SQLite has it is a floating-point number, which a `STRICT` table takes for no integer.
/// Nothing is appended then either: [`NotAppended::NoNumberLeft`].
pub const NEXT_NUMBER: &str = next_number!();

/// The number after the last entry, and the hash and the number of that one. By the primary key, so it takes as long in a
/// journal of any length.
const LAST: &str = concat!(
    "SELECT ",
    next_number!(),
    ", hash, sequence FROM base_journal ORDER BY sequence DESC LIMIT 1"
);

const INSERT: &str = "\
INSERT INTO base_journal (
    sequence, previous_hash, at_utc_us, recorded_late, clock_trusted, start, boot, boot_ns, source_utc_us, kind,
    operation, actor_kind, actor, actor_name, actor_sponsor, actor_session, actor_origin, actor_known, subject,
    subject_kind, outcome, reason, body, hash
) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";

const INSERT_OTHER: &str =
    "INSERT INTO base_journal_subject (sequence, subject, subject_kind) VALUES (?, ?, ?)";

/// By the index of the kinds.
const NEWEST: &str =
    "SELECT sequence, start FROM base_journal WHERE kind = ? ORDER BY sequence DESC LIMIT 1";

/// Appends `entry` inside `change`, whose act happened with it, and gives its number: 1 for the first entry of the
/// store, and one more for each after it.
///
/// The writer of the change has the tables of [`SHAPE`] and [`SUBJECT_SHAPE`]. The number is good once the change is
/// [stored](crate::store::Writer::change). When it is not, the next entry gets the same one.
///
/// # Errors
///
/// [`NotAppended`]. The change is to be given up then.
pub fn append(change: &Transaction<'_>, entry: &Entry) -> Result<u64, NotAppended> {
    write(change, entry, false, &|| Ok(()))
}

/// Appends the entry of an act that went ahead before anything of it could be stored, such as a release while the
/// disk was full. It says so, it keeps the [stamp](Stamp) of the act, and its number is the next one like that of any
/// other. Otherwise this is [`append`].
///
/// Such an entry waits in memory only, so it belongs to the start of the node that stores it.
///
/// # Errors
///
/// [`NotAppended`]. The change is to be given up then.
pub fn append_late(change: &Transaction<'_>, entry: &Entry) -> Result<u64, NotAppended> {
    write(change, entry, true, &|| Ok(()))
}

/// Appends `entry`. `look` is asked before each statement and says whether the change still has time for it.
pub(crate) fn write(
    change: &Transaction<'_>,
    entry: &Entry,
    is_late: bool,
    look: &dyn Fn() -> Result<(), StoreError>,
) -> Result<u64, NotAppended> {
    look()?;
    // Nobody else writes until the change ends, so nobody else can take the number after this one.
    let (sequence, previous) = last(change)?.unwrap_or((1, [0; 32]));
    let columns = entry.columns(sequence, &previous, is_late);
    let others = entry.others();
    let hash = Digest::of(&bytes::of(&columns, others));
    let row = columns.into_iter().chain([hash.as_bytes().into()]);
    look()?;
    let written = change.execute(INSERT, params_from_iter(row));
    written.map_err(|error| SHAPE.why(change, error))?;

    let why = |error| SUBJECT_SHAPE.why(change, error);
    let mut insert = change.prepare(INSERT_OTHER).map_err(why)?;
    for other in others {
        let row = (sequence, other.id(), other.kind());
        look()?;
        insert.execute(row).map_err(why)?;
    }
    // It is above 0, or the table had not taken it.
    Ok(sequence.unsigned_abs())
}

/// The number after the last entry, when there is one, and the hash of that entry.
fn last(change: &Transaction<'_>) -> Result<Option<(i64, [u8; 32])>, NotAppended> {
    let found = change.query_row(LAST, [], |row| {
        let hash = row.get_ref(1)?.as_blob().ok();
        let hash = hash.and_then(|hash| hash.try_into().ok());
        // Another table can have a key of any type, and SQLite works out a number after nearly all of them.
        let hash = hash.filter(|_| row.get_ref(2).is_ok_and(|last| last.as_i64().is_ok()));
        // It goes on with floating-point numbers after the highest one.
        Ok((row.get_ref(0)?.as_i64().ok(), hash))
    });
    let found = found.optional();
    match found.map_err(|error| SHAPE.why(change, error))? {
        None => Ok(None),
        Some((next, Some(hash))) => Ok(Some((next.ok_or(NotAppended::NoNumberLeft)?, hash))),
        Some(_) if SHAPE.is_altered(change) => Err(StoreError::OtherShape(SHAPE.name).into()),
        Some(_) => Err(NotAppended::LastIsDamaged),
    }
}

/// Where an entry stands: its number, and the start of the node in which it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Its number.
    pub sequence: u64,
    /// The number of the start. `None` when no node ran.
    pub start: Option<u64>,
}

/// The place of the newest entry of `kind`, and `None` when there is none. It does not walk through the journal.
///
/// # Errors
///
/// [`StoreError`].
pub fn newest(moment: &Transaction<'_>, kind: &str) -> Result<Option<Place>, StoreError> {
    let found = moment.query_row(NEWEST, [kind], |row| {
        let (sequence, start): (i64, Option<i64>) = (row.get(0)?, row.get(1)?);
        Ok(Place {
            sequence: sequence.unsigned_abs(),
            start: start.map(i64::unsigned_abs),
        })
    });
    found.optional().map_err(|error| SHAPE.why(moment, error))
}

/// Why the journal did not take an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotAppended {
    /// The store itself.
    Store(StoreError),
    /// The last entry has the highest number that the store can hold. No node gets there, so somebody has written it.
    /// A number never comes a second time, so this store takes no entry any more.
    NoNumberLeft,
    /// The hash of the last entry is no hash, so nothing can be chained to it. Somebody has altered it.
    LastIsDamaged,
}

impl From<StoreError> for NotAppended {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for NotAppended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::NoNumberLeft => f.write_str(
                "the last entry of the node journal has the highest number, and none is given twice",
            ),
            Self::LastIsDamaged => {
                f.write_str("the last entry of the node journal has no hash that another can follow")
            }
        }
    }
}

impl Error for NotAppended {}

#[cfg(test)]
mod tests;
