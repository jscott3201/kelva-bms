//! The node store: the one SQLite file that the crates of the node share, and how each opens it.
//!
//! Every crate has a connection and tables of its own, and knows no others. What they have in common is
//! here: how the file is opened, the settings that keep what was stored, how a table of another shape is
//! refused, and how a connection learns that its file is gone.
//!
//! A change is on the disk, and not only with the operating system, before its transaction counts as
//! committed. A statement waits five seconds for another connection that is writing, and is then
//! [`StoreError::Busy`].
//!
//! The shape of a table changes in place until 1.0. A file whose table has another shape is refused and
//! left as it is: nothing is converted and nothing is deleted.
//!
//! The feature `store` brings this module, so that a program that opens no store builds no SQLite.

mod place;

use std::error::Error;
use std::fmt;
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, MAIN_DB, OpenFlags, OptionalExtension, TransactionBehavior};

pub use self::place::Place;

/// How long a statement waits for another connection that is writing.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long the switch to the write-ahead log waits before it is tried again.
const PAUSE: Duration = Duration::from_millis(10);

/// The most bytes of an error's own text that are kept.
const LONGEST_TEXT: usize = 256;

/// A table of one crate and its indexes, as the statements that make them.
///
/// When a file is opened they are compared with the text that SQLite keeps, letter by letter. So every
/// column and every check counts. Nothing may make an index of its own: instead of `UNIQUE` on a column,
/// give an index.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// The name of the table. It begins with the crate's, as `faults_event` does.
    pub name: &'static str,
    /// `CREATE TABLE ...`, without a semicolon.
    pub table: &'static str,
    /// The name of each index and its `CREATE INDEX ...`, in the order of the names.
    pub indexes: &'static [(&'static str, &'static str)],
}

/// Opens the file at `path` to write to the tables of `shapes`. The file and the tables are made when they
/// are not there.
///
/// Ask the [`Place`] right before each change and right after it.
///
/// # Errors
///
/// [`StoreError::OtherShape`] when a table is not as it should be, and [`StoreError::ReadOnly`] when the
/// file may not be written to. Nothing was changed then.
pub fn open_to_write(path: &Path, shapes: &[Shape]) -> Result<(Connection, Place), StoreError> {
    let mut connection = connect(path, OpenFlags::SQLITE_OPEN_CREATE)?;
    // SQLite opens a file that it may not write to as well, and says so at the first change.
    if connection.is_readonly(MAIN_DB)? {
        return Err(StoreError::ReadOnly);
    }
    let has_tables = has_tables(&connection, shapes)?;
    settle(&connection)?;
    if !has_tables {
        make_tables(&mut connection, shapes)?;
    }
    let place = Place::of(&connection, path)?;
    Ok((connection, place))
}

/// Opens the file at `path` to read the tables of `shapes`. It makes nothing and can change nothing.
///
/// # Errors
///
/// [`StoreError::NoTable`] when one of them is not there yet, and else as for [`open_to_write`].
pub fn open_to_read(path: &Path, shapes: &[Shape]) -> Result<Connection, StoreError> {
    let connection = connect(path, OpenFlags::empty())?;
    if !has_tables(&connection, shapes)? {
        return Err(StoreError::NoTable);
    }
    settle(&connection)?;
    set(&connection, "query_only", "ON", 1)?;
    Ok(connection)
}

fn connect(path: &Path, also: OpenFlags) -> Result<Connection, StoreError> {
    // SQLite reads a name that begins with `file:` as a URL with settings in it. An absolute path never
    // does.
    let path = std::path::absolute(path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX | also;
    let connection = Connection::open_with_flags(path, flags)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

/// Makes the tables, unless another connection has made them since this one looked.
fn make_tables(connection: &mut Connection, shapes: &[Shape]) -> Result<(), StoreError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for shape in shapes {
        if !has_table(&transaction, shape)? {
            transaction.execute_batch(shape.table)?;
            for (_, index) in shape.indexes {
                transaction.execute_batch(index)?;
            }
        }
    }
    transaction.commit()?;
    Ok(())
}

/// Whether every table is there. One of another shape is refused, before anything is written.
fn has_tables(connection: &Connection, shapes: &[Shape]) -> Result<bool, StoreError> {
    let mut has_all = true;
    for shape in shapes {
        has_all &= has_table(connection, shape)?;
    }
    Ok(has_all)
}

fn has_table(connection: &Connection, shape: &Shape) -> Result<bool, StoreError> {
    // A name in another case is the same name to SQLite.
    let is_table = |name: &str| name.eq_ignore_ascii_case(shape.name);
    let is_ours = |name: &str| {
        let mut indexes = shape.indexes.iter();
        is_table(name) || indexes.any(|(index, _)| name.eq_ignore_ascii_case(index))
    };
    let mut statement = connection
        .prepare("SELECT name, tbl_name, sql FROM sqlite_schema ORDER BY type DESC, name")?;
    let mut rows = statement.query([])?;
    let mut found: Vec<Option<String>> = Vec::new();
    while let Some(row) = rows.next()? {
        let (name, table): (String, String) = (row.get(0)?, row.get(1)?);
        if is_ours(&name) || is_table(&table) {
            found.push(row.get(2)?);
        }
    }
    if found.is_empty() {
        return Ok(false);
    }
    let indexes = shape.indexes.iter().map(|(_, index)| *index);
    let expected = std::iter::once(shape.table).chain(indexes).map(Some);
    if found.iter().map(Option::as_deref).eq(expected) {
        return Ok(true);
    }
    // Closing the last connection would move what is in the write-ahead log into the file.
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    Err(StoreError::OtherShape)
}

/// Makes the settings that every connection of the node to this file has, and checks that they took
/// effect: SQLite does not say so when it cannot follow one.
fn settle(connection: &Connection) -> Result<(), StoreError> {
    if use_write_ahead_log(connection)? != "wal" {
        return Err(StoreError::Setting("journal_mode"));
    }
    // 2 is FULL.
    set(connection, "synchronous", "FULL", 2)?;
    set(connection, "foreign_keys", "ON", 1)?;
    let timeout = i64::try_from(BUSY_TIMEOUT.as_millis()).unwrap_or(i64::MAX);
    check(connection, "busy_timeout", timeout)
}

/// Switches the file to the write-ahead log, and gives the mode that it has then.
///
/// For this one statement SQLite does not wait for another connection that is writing: it answers "busy"
/// at once. On the first start several crates open the same new file together, so the waiting is done
/// here, for as long as any other statement waits.
fn use_write_ahead_log(connection: &Connection) -> Result<String, StoreError> {
    let switch = || connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0));
    connection.busy_timeout(Duration::ZERO)?;
    let mut tries = BUSY_TIMEOUT.as_millis() / PAUSE.as_millis();
    let mode = loop {
        match switch().map_err(StoreError::from) {
            Err(StoreError::Busy) if tries > 0 => {
                tries -= 1;
                thread::sleep(PAUSE);
            }
            mode => break mode,
        }
    };
    connection.busy_timeout(BUSY_TIMEOUT)?;
    mode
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

/// Why the file could not be opened, read or written to. A crate has an error of its own that this goes
/// into, with what can be wrong with its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Another connection was writing for longer than [`BUSY_TIMEOUT`]. It may pass.
    Busy,
    /// The disk is full. It passes when there is room again.
    Full,
    /// The file may not be written to.
    ReadOnly,
    /// The file, or its write-ahead log, is no longer at its path: it was deleted, moved or replaced while
    /// it was open.
    Gone,
    /// The file has a table or an index of this name with another shape. Nothing was changed. The file is
    /// from another version of the node, or it is not the node's.
    OtherShape,
    /// The table is not there yet: nobody has opened this file to write to it.
    NoTable,
    /// The file does not take this setting, without which something could be lost with the power.
    Setting(&'static str),
    /// Any other error, in the words of SQLite or the operating system: on one line, and cut after 256
    /// bytes.
    Sqlite(String),
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self::Sqlite(bounded(&error.to_string()))
    }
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

/// An error can hold what is in the file, and anybody may have written that.
fn bounded(text: &str) -> String {
    let end = text.floor_char_boundary(LONGEST_TEXT);
    let is_control = |ch: char| ch.is_control();
    text[..end].replace(is_control, "\u{FFFD}")
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("another connection keeps the node store busy"),
            Self::Full => f.write_str("the disk with the node store is full"),
            Self::ReadOnly => f.write_str("the node store may not be written to"),
            Self::Gone => f.write_str("the node store is no longer at its path"),
            Self::OtherShape => {
                f.write_str("a table of the node store has another shape than this node's")
            }
            Self::NoTable => f.write_str("the node store does not have the table yet"),
            Self::Setting(name) => write!(f, "the node store does not take the setting {name}"),
            Self::Sqlite(error) => write!(f, "the node store: {error}"),
        }
    }
}

impl Error for StoreError {}

#[cfg(test)]
mod tests;
