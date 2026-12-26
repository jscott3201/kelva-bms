//! Where the events are, and what can go wrong with that.
//!
//! An event is an entry `faults.rule.answered` of the [node journal](kelva_base::journal), about its equipment. Beside the
//! journal this crate has one table of its own, `faults_newest_event`, with a row for each rule and equipment. It is runtime
//! state: the row says which event is the newest, and so an event is stored once, whatever is tried again. The entry and
//! the row are one change of the [node store](kelva_base::store), which says how the file is opened and what happens to a
//! table of another shape. An event is on the disk, and not only with the operating system, before it counts as stored.
//!
//! A recorder that stops in order appends one more entry, `faults.rule.stopped`, which is no event. The same change puts when
//! the rule was last evaluated into the row, where the next recorder finds it.
//!
//! # When somebody alters a part by hand
//!
//! - Without its row a rule has no newest event until the next one. The recorder of the next start begins at session 1 again
//!   and does not know when the rule was last evaluated. The events of before are where they were, and a new one is behind
//!   them with the next number of the journal, although its session is lower. So whoever reads by the numbers, a page or a
//!   follower, gets each of them once and in the order in which they happened. No new event is taken for a stored one,
//!   because there is no row to compare it with. But two events can have the same session and the same due time now, and only
//!   their numbers tell them apart. When the row is taken away between two tries of an event of which nobody knew whether it
//!   was stored, the second try stores it once more.
//! - With a higher `session` or `due_ns` than that of the newest event, the row is ahead of the journal. The recorder that runs
//!   stores nothing then: each event waits, the row is the error that its status has, and what is given up is counted. The
//!   recorder of the next start gets over it by itself, because its session is one above that of the row.
//! - Without its entry an event is [unreadable](StoreError::Unreadable) for whoever asks for the newest of each rule. A page
//!   of the events goes past its number, because the numbers of the events have gaps anyway. The recorder goes on from the
//!   row. The check of the whole journal finds that an entry is missing, but not when it was the last one: the next entry has
//!   its number then.

mod newest;

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use kelva_base::journal::{self, NoEntry, NotAnEntry, NotAppended};
use kelva_base::store::{self, SERVICE_LIMIT, ServiceWriter, Shape, Store};
use rusqlite::Connection;

pub(crate) use self::newest::{Newest, ending, insertion};
use crate::journal::bounded;

/// The newest event of each rule and equipment, as SQLite keeps the text of the table.
///
/// - `session` and `due_ns` are those of the event, and `entry` is its number in the journal.
/// - The last two say when the rule was last evaluated: by that event, or by the end of its session when that was in order.
///   They are for the first event after a start.
/// - It is made with an event and never without one.
const TABLE: &str = "\
CREATE TABLE faults_newest_event (
    rule TEXT NOT NULL,
    equipment TEXT NOT NULL,
    session INTEGER NOT NULL CHECK (session > 0),
    due_ns INTEGER NOT NULL CHECK (due_ns >= 0),
    entry INTEGER NOT NULL CHECK (entry > 0),
    last_evaluated_utc_us INTEGER,
    not_evaluated_since_utc_us INTEGER,
    PRIMARY KEY (rule, equipment)
) STRICT, WITHOUT ROWID";

/// The table of this crate.
pub const SHAPE: Shape = Shape {
    name: "faults_newest_event",
    table: TABLE,
    indexes: &[],
};

/// Every table that an event needs.
pub(crate) const SHAPES: [Shape; 3] = [journal::SHAPE, journal::SUBJECT_SHAPE, SHAPE];

/// The name under which the node has the part that records the events. Its writer is that of a service, so whoever opens
/// another one takes the place of the last.
pub const PART: &str = "event_recorder";

/// Opens the file for the recorder. The tables are made when they are not there.
pub(crate) fn open_to_record(store: &Store) -> Result<ServiceWriter, StoreError> {
    Ok(store.service_writer(PART, &SHAPES, SERVICE_LIMIT)?)
}

/// Opens the file for a reader, which can change nothing.
pub(crate) fn open_to_read(path: &Path) -> Result<Connection, StoreError> {
    Ok(store::open_to_read(path, &SHAPES)?)
}

/// Why something could not be stored or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Other changes of the store kept this one waiting for longer than five seconds. It may pass.
    Busy,
    /// The disk is full. It passes when there is room again.
    Full,
    /// The file may not be written to.
    ReadOnly,
    /// The file, its write-ahead log or the index of the log is not at its path: it was deleted, moved or
    /// replaced while it was open, or there never was one. Nothing is stored until the very same files are
    /// back, and the last events that were stored before may be missing too. A node that starts again takes
    /// what is at the path then, once no other process has the old files open.
    Gone,
    /// The file is a database of another program. Nothing was changed.
    OtherProgram,
    /// The table with this [name](Shape::name) or its index has another shape in the file. Nothing was
    /// changed. The file is from another version of the node, or it is not the node's, or somebody altered
    /// the table while the node ran.
    OtherShape(&'static str),
    /// The table is not there yet: no recorder has opened this file.
    NoTable,
    /// The file does not take this setting, without which an event could be lost with the power.
    Setting(&'static str),
    /// The disk had an error, and the file could not be opened again after it, for this reason. It is tried again
    /// after a while.
    NotOpen(Box<Self>),
    /// The change with the event held the lock of the store for longer than this, which is what it may, and was ended. Or
    /// the disk had held up one before it, and the writer still
    /// [leaves the store alone](store::ServiceWriter#whose-doing-it-was). The event is not stored by that.
    HeldTooLong(Duration),
    /// The event is longer than an entry of the journal may be. It is given up, because no other try would store it.
    TooMuch,
    /// The store has not taken the [generation](store::ServiceWriter#its-generation) of this recorder yet, for this
    /// reason. It is tried again after a while.
    NoGeneration(Box<Self>),
    /// Another recorder has taken the place of this one, which stores nothing any more.
    Replaced,
    /// The event with this number is damaged or missing, or it has something in it that the node does not write, and nobody
    /// has altered a table. It is not left out silently, and nothing is put in its place.
    Unreadable {
        /// The event's number, which is that of its entry.
        sequence: u64,
        /// What cannot be read: the `entry` as a whole, its `subject` or its `body`, or the `row` that says that it is the
        /// newest and the `session` in it.
        what: &'static str,
    },
    /// Any other error, in the words of SQLite or the operating system.
    Sqlite(String),
}

impl StoreError {
    /// Whether no later try of this recorder can end otherwise, because another one has taken its place.
    pub(crate) fn is_for_good(&self) -> bool {
        match self {
            Self::NoGeneration(why) => why.is_for_good(),
            Self::Replaced => true,
            _ => false,
        }
    }
}

impl From<store::StoreError> for StoreError {
    fn from(error: store::StoreError) -> Self {
        match error {
            store::StoreError::Busy => Self::Busy,
            store::StoreError::Full => Self::Full,
            store::StoreError::ReadOnly => Self::ReadOnly,
            store::StoreError::Gone => Self::Gone,
            store::StoreError::OtherProgram => Self::OtherProgram,
            store::StoreError::OtherShape(table) => Self::OtherShape(table),
            store::StoreError::NoTable => Self::NoTable,
            store::StoreError::Setting(name) => Self::Setting(name),
            store::StoreError::NotOpen(why) => Self::NotOpen(Box::new((*why).into())),
            store::StoreError::HeldTooLong(limit) => Self::HeldTooLong(limit),
            store::StoreError::TooMuch => Self::TooMuch,
            store::StoreError::NoGeneration(why) => Self::NoGeneration(Box::new((*why).into())),
            store::StoreError::Replaced => Self::Replaced,
            store::StoreError::Sqlite(text) => Self::Sqlite(bounded(&text)),
        }
    }
}

impl From<NotAppended> for StoreError {
    fn from(error: NotAppended) -> Self {
        match error {
            NotAppended::Store(error) => error.into(),
            // The journal takes no entry of anybody then.
            other => Self::Sqlite(bounded(&other.to_string())),
        }
    }
}

impl From<NotAnEntry> for StoreError {
    fn from(error: NotAnEntry) -> Self {
        match error {
            NotAnEntry::TooBig { .. } => Self::TooMuch,
            other => Self::Sqlite(bounded(&other.to_string())),
        }
    }
}

impl From<NoEntry> for StoreError {
    fn from(error: NoEntry) -> Self {
        match error {
            NoEntry::Store(error) => error.into(),
            NoEntry::Damaged(broken) => Self::Unreadable {
                sequence: broken.sequence.unsigned_abs(),
                what: "entry",
            },
            // Only the row of the newest event leads there.
            NoEntry::OtherKind(sequence) => Self::Unreadable {
                sequence,
                what: "row",
            },
            other @ NoEntry::TooFarBack => Self::Sqlite(bounded(&other.to_string())),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        store::StoreError::from(error).into()
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("another connection keeps the file of the events busy"),
            Self::Full => f.write_str("the disk with the events is full"),
            Self::ReadOnly => f.write_str("the file of the events may not be written to"),
            Self::Gone => f.write_str(
                "the file of the events or its log is not at its path, or the file was emptied, and the last events may be missing",
            ),
            Self::OtherProgram => {
                f.write_str("the file of the events is a database of another program")
            }
            Self::OtherShape(table) => write!(
                f,
                "the table {table}, which the events need, has another shape than this node's"
            ),
            Self::NoTable => f.write_str("the file has no tables for the events yet"),
            Self::Setting(name) => {
                write!(f, "the file of the events does not take the setting {name}")
            }
            Self::NotOpen(why) => write!(
                f,
                "the disk had an error and the file of the events could not be opened again: {why}"
            ),
            Self::HeldTooLong(limit) => write!(
                f,
                "the change held the file of the events for longer than {} s and was ended",
                limit.as_secs_f64()
            ),
            Self::TooMuch => f.write_str("the event is larger than the store takes at once"),
            Self::NoGeneration(why) => write!(
                f,
                "the store has not taken the generation of this recorder yet: {why}"
            ),
            Self::Replaced => f.write_str("another recorder has taken the place of this one"),
            Self::Unreadable { sequence, what } => {
                write!(f, "the event {sequence} cannot be read: {what}")
            }
            Self::Sqlite(error) => write!(f, "the file of the events: {error}"),
        }
    }
}

impl Error for StoreError {}

#[cfg(test)]
mod tests;
