//! The table of the events, and what can go wrong with it.
//!
//! The table is `faults_event`, in the SQLite file that the crates of the node share. Each crate opens its
//! own connection and knows its own tables only, until the journal brings one opener for all of them
//! (AIO-79). An event is on the disk, and not only with the operating system, before it counts as stored.
//!
//! The shape of the table changes in place until 1.0. A file whose table has another shape is refused and
//! left as it is: nothing is converted and nothing is deleted.

mod code;
mod row;

use std::error::Error;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use kelva_points::text::FieldText;
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior};

pub(crate) use self::row::{COLUMNS, insert, read, time_from_micros, to_the_microsecond};

/// How long a statement waits for another connection that is writing.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The table, as SQLite keeps its text. At open the two are compared, so every column and every check
/// counts.
///
/// - Times from the monotonic clock and the engine are in nanoseconds, and civil times are in microseconds
///   since 1970, as in history.
/// - `reason` is there exactly when the answer is `not_evaluated`, so that no row can say neither. Its words
///   are those of the fault detection note's closed list, and the columns up to `engine_message` say more.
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
    not_running TEXT,
    held_input TEXT,
    held_cause TEXT,
    engine_message TEXT,
    run_number INTEGER NOT NULL,
    run_cause TEXT NOT NULL,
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

/// Opens the file for the recorder, and makes the file and the table when they are not there.
pub(crate) fn open_to_record(path: &Path) -> Result<Connection, StoreError> {
    let mut connection = connect(path, OpenFlags::SQLITE_OPEN_CREATE)?;
    let has_table = has_table(&connection)?;
    settle(&connection)?;
    if !has_table {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Another connection may have made it since.
        if !self::has_table(&transaction)? {
            transaction.execute_batch(TABLE)?;
            transaction.execute_batch(INDEX)?;
        }
        transaction.commit()?;
    }
    Ok(connection)
}

/// Opens the file for a reader. It makes nothing and can change nothing.
pub(crate) fn open_to_read(path: &Path) -> Result<Connection, StoreError> {
    let connection = connect(path, OpenFlags::empty())?;
    if !has_table(&connection)? {
        return Err(StoreError::NoTable);
    }
    settle(&connection)?;
    set(&connection, "query_only", "ON", 1)?;
    Ok(connection)
}

fn connect(path: &Path, also: OpenFlags) -> Result<Connection, StoreError> {
    // SQLite reads a name that begins with `file:` as a URL with settings in it. An absolute path never
    // does.
    let path = std::path::absolute(path)
        .map_err(|error| StoreError::Sqlite(bounded(&error.to_string())))?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | also;
    let connection = Connection::open_with_flags(path, flags)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

/// Whether the table is there. One of another shape is refused, before anything is written.
fn has_table(connection: &Connection) -> Result<bool, StoreError> {
    let mut statement = connection.prepare(
        "SELECT sql FROM sqlite_schema \
         WHERE tbl_name COLLATE NOCASE = 'faults_event' \
            OR name COLLATE NOCASE IN ('faults_event', 'faults_event_by_subject') \
         ORDER BY type DESC, name",
    )?;
    let found = statement
        .query_map([], |row| row.get::<_, Option<String>>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    if found.is_empty() {
        return Ok(false);
    }
    if found == [Some(TABLE.to_owned()), Some(INDEX.to_owned())] {
        return Ok(true);
    }
    // Closing the last connection would move what is in the write-ahead log into the file.
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    Err(StoreError::OtherShape)
}

/// Makes the settings that every connection of the node to this file has, and checks that they took
/// effect: SQLite does not say so when it cannot follow one.
fn settle(connection: &Connection) -> Result<(), StoreError> {
    let mode: String = connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    if mode != "wal" {
        return Err(StoreError::Setting("journal_mode"));
    }
    // 2 is FULL.
    set(connection, "synchronous", "FULL", 2)?;
    set(connection, "foreign_keys", "ON", 1)?;
    let timeout = i64::try_from(BUSY_TIMEOUT.as_millis()).unwrap_or(i64::MAX);
    check(connection, "busy_timeout", timeout)
}

fn set(
    connection: &Connection,
    name: &'static str,
    value: &str,
    reads_as: i64,
) -> Result<(), StoreError> {
    connection.pragma_update(None, name, value)?;
    check(connection, name, reads_as)
}

fn check(connection: &Connection, name: &'static str, expected: i64) -> Result<(), StoreError> {
    let found: Option<i64> = connection
        .pragma_query_value(None, name, |row| row.get(0))
        .optional()?;
    if found == Some(expected) {
        Ok(())
    } else {
        Err(StoreError::Setting(name))
    }
}

/// Text from outside as it may be stored: short, and with nothing in it that cannot be seen.
pub(crate) fn bounded(text: &str) -> String {
    FieldText::new(text).as_str().to_owned()
}

/// Why something could not be stored or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Another connection was writing for longer than five seconds. It may pass.
    Busy,
    /// The disk is full. It passes when there is room again.
    Full,
    /// The file cannot be written to.
    ReadOnly,
    /// The file has a table or an index of this name with another shape. Nothing was changed. The file
    /// is from another version of the node, or it is not the node's.
    OtherShape,
    /// The table is not there yet: no recorder has opened this file.
    NoTable,
    /// The file does not take this setting, without which an event could be lost with the power.
    Setting(&'static str),
    /// This event has something in this column that the node does not write. It is not left out
    /// silently, and nothing is put in its place.
    Unreadable {
        /// The event's number.
        sequence: u64,
        /// The name of the column.
        column: &'static str,
    },
    /// Any other error, in the words of SQLite or the operating system.
    Sqlite(String),
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(ErrorCode::DiskFull) => Self::Full,
            Some(ErrorCode::ReadOnly) => Self::ReadOnly,
            _ => Self::Sqlite(bounded(&error.to_string())),
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("another connection keeps the file of the events busy"),
            Self::Full => f.write_str("the disk with the events is full"),
            Self::ReadOnly => f.write_str("the file of the events cannot be written to"),
            Self::OtherShape => {
                f.write_str("the table of the events has another shape than this node's")
            }
            Self::NoTable => f.write_str("the file has no table of events yet"),
            Self::Setting(name) => {
                write!(f, "the file of the events does not take the setting {name}")
            }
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
