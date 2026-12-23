//! The table of the events, and what can go wrong with it.
//!
//! The table is `faults_event`, in the [node store](kelva_base::store), which says how the file is opened
//! and what happens to a table of another shape. An event is on the disk, and not only with the operating
//! system, before it counts as stored.

mod code;
mod row;

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use kelva_base::journal::NotAppended;
use kelva_base::store::{self, SERVICE_LIMIT, ServiceWriter, Shape, Store};
use kelva_points::text::FieldText;
use rusqlite::Connection;

pub(crate) use self::row::{
    COLUMNS, answer_code, insertion, number_of, read, time_from_micros, to_the_microsecond,
};

/// The table, as SQLite keeps its text.
///
/// - Times from the monotonic clock and the engine are in nanoseconds, and civil times are in microseconds
///   since 1970, as in history. The offset of an instance is a whole number of milliseconds.
/// - `reason` is there exactly when the answer is `not_evaluated`, so that no row can say neither. Its words
///   are those of the fault detection note's closed list, and the columns up to `engine_message` say more.
///   Of the words of `not_running` the last four are why the rule is parked.
/// - `inputs` and `outputs` are JSON. They go into the body of a journal entry later (AIO-79).
const TABLE: &str = "\
CREATE TABLE faults_event (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    session INTEGER NOT NULL CHECK (session > 0),
    rule TEXT NOT NULL,
    equipment TEXT NOT NULL,
    program_key BLOB NOT NULL CHECK (length(program_key) = 32),
    content_id TEXT NOT NULL,
    engine_version TEXT NOT NULL,
    answer TEXT NOT NULL CHECK (answer IN ('fault', 'clear', 'not_evaluated')),
    reason TEXT CHECK (reason IN ('not_running', 'input_held', 'engine_refused', 'restarted')),
    not_running TEXT CHECK (not_running IN ('loading', 'warming', 'unable_to_start', \
'clock_out_of_range', 'panicked', 'engine_not_built', 'engine_build_stalled')),
    held_input TEXT,
    held_cause TEXT,
    engine_message TEXT,
    run_number INTEGER NOT NULL,
    run_cause TEXT NOT NULL,
    run_offset_ms INTEGER NOT NULL,
    run_origin_ns INTEGER NOT NULL,
    frame_number INTEGER NOT NULL,
    engine_time_ns INTEGER NOT NULL,
    due_ns INTEGER NOT NULL,
    read_utc_us INTEGER NOT NULL,
    continuous INTEGER NOT NULL CHECK (continuous IN (0, 1)),
    out_of_service_input INTEGER NOT NULL CHECK (out_of_service_input IN (0, 1)),
    inputs TEXT NOT NULL,
    outputs TEXT NOT NULL,
    last_evaluated_utc_us INTEGER,
    not_evaluated_since_utc_us INTEGER,
    frames_refused INTEGER NOT NULL,
    frames_lost INTEGER NOT NULL,
    events_lost INTEGER NOT NULL,
    CHECK ((answer = 'not_evaluated') = (reason IS NOT NULL))
) STRICT";

/// Finds the last event of a rule and equipment.
const INDEX: &str = "\
CREATE INDEX faults_event_by_subject ON faults_event (rule, equipment)";

/// The table of the events and its index.
pub const SHAPE: Shape = Shape {
    name: "faults_event",
    table: TABLE,
    indexes: &[("faults_event_by_subject", INDEX)],
};

/// The name under which the node has the part that records the events. Its writer is that of a service, so whoever opens
/// another one takes the place of the last.
pub const PART: &str = "event_recorder";

/// Opens the file for the recorder. The table is made when it is not there.
pub(crate) fn open_to_record(store: &Store) -> Result<ServiceWriter, StoreError> {
    Ok(store.service_writer(PART, &[SHAPE], SERVICE_LIMIT)?)
}

/// Opens the file for a reader, which can change nothing.
pub(crate) fn open_to_read(path: &Path) -> Result<Connection, StoreError> {
    Ok(store::open_to_read(path, &[SHAPE])?)
}

/// Why a statement on the table failed, asked of the connection on which it did. It says so when somebody has
/// altered the table since it was opened.
pub(crate) fn why(connection: &Connection, error: rusqlite::Error) -> StoreError {
    SHAPE.why(connection, error).into()
}

/// Text from outside as it may be stored: short, and with nothing in it that cannot be seen.
pub(crate) fn bounded(text: &str) -> String {
    FieldText::new(text).as_str().to_owned()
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
    /// The change with the event held the lock of the store for longer than this, which is what it may, and was ended. The
    /// event is not stored by that.
    HeldTooLong(Duration),
    /// The event is larger than a change of the store may be.
    TooMuch,
    /// The store has not taken the [generation](store::ServiceWriter#its-generation) of this recorder yet, for this
    /// reason. It is tried again after a while.
    NoGeneration(Box<Self>),
    /// Another recorder has taken the place of this one, which stores nothing any more.
    Replaced,
    /// This event has something in this column that the node does not write, and nobody has altered the table. It is
    /// not left out silently, and nothing is put in its place.
    Unreadable {
        /// The event's number.
        sequence: u64,
        /// The name of the column.
        column: &'static str,
    },
    /// Any other error, in the words of SQLite or the operating system.
    Sqlite(String),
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
            // The change of an event has no entry of the journal.
            other => Self::Sqlite(bounded(&other.to_string())),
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
                "the file of the events or its log is not at its path, and the last events may be missing",
            ),
            Self::OtherProgram => {
                f.write_str("the file of the events is a database of another program")
            }
            Self::OtherShape(table) => write!(
                f,
                "the table of the events, {table}, has another shape than this node's"
            ),
            Self::NoTable => f.write_str("the file has no table of events yet"),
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
            Self::Unreadable { sequence, column } => {
                write!(f, "the event {sequence} cannot be read: {column}")
            }
            Self::Sqlite(error) => write!(f, "the file of the events: {error}"),
        }
    }
}

impl Error for StoreError {}

#[cfg(test)]
mod tests;
