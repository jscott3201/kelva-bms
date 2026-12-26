//! A look at a store from outside: what the next start of the node would find there.
//!
//! It is for a program that only tells somebody about the store, beside a node that runs as well as without one. It keeps no
//! node away and waits for none.
//!
//! # What it leaves
//!
//! Nothing that is stored changes, neither in the database nor in the write-ahead log, also when a killed node has left its
//! last changes in that. But SQLite makes the log, empty, and the index of the log when they are not there, for a
//! connection that only reads too, and after a kill it builds the index anew from the log. The index has nothing that is
//! stored. Whoever opens the store next takes both as they are.
//!
//! **An empty file is never opened,** and neither is one that is not there. SQLite takes a log beside such a file for one that
//! belongs to nothing, and deletes it at the first read, on a connection that only reads too. A file with one byte is empty
//! for it as well. That log can have everything that was stored. So a look only says that it is
//! [there alone](InTheWay::LogAlone). One that is no longer than its header has nothing, and is as none.
//!
//! **So nobody may look whose files the node cannot write to.** Its own user may, and so may root: SQLite gives what it makes
//! for root to the owner of the database. Whoever calls this sees to that. SQLite documents it under "Read-Only Databases" in
//! [Write-Ahead Logging](https://www.sqlite.org/wal.html), and under "Recovery" in
//! [WAL-mode File Format](https://www.sqlite.org/walformat.html).

use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use rusqlite::{Connection, OpenFlags, Transaction};

use super::files::{FileNumber, Files, LOG_HEADER, behind_links, found_at, is_empty, number_in};
use super::said::Said;
use super::{Shape, Store, StoreError, connect, has_table, has_tables, is_new, refuse_tables, set};

/// Whoever gives the tables of a store as they are at one moment: a store that is open to write, or a [`Look`] at one. So the
/// same step reads for a start of the node and for somebody who only wants to know what a start would do.
pub trait ReadTables: Clone + Send + 'static {
    /// Gives `read` a transaction that sees the tables of `shapes` as they are at one moment. One that the store does not
    /// have is there and is empty.
    ///
    /// # Errors
    ///
    /// The error of `read`, and any [`StoreError`] of the store itself.
    fn read_tables<T, E: From<StoreError>>(
        &self,
        shapes: &[Shape],
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E>;
}

/// It makes the tables that are missing.
impl ReadTables for Store {
    fn read_tables<T, E: From<StoreError>>(
        &self,
        shapes: &[Shape],
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.writer(shapes)?.read(read)
    }
}

/// Why a [`Look`] has failed, where the [`StoreError`] does not tell it from what passes by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InTheWay {
    /// The file is damaged or is no database. That does not pass by itself, and no start gets by it.
    Damage,
    /// The write-ahead log lies alone: what was stored last is in it, or all of it, and the database that it belongs to is
    /// empty or not at its path. **A start that comes now loses what the log has:** SQLite deletes it as soon as somebody reads
    /// the empty file beside it.
    LogAlone {
        /// How long the log is. That is more than its header, or there would be nothing in it.
        bytes: u64,
        /// Whether there is a file at the path, which is empty then.
        is_there: bool,
    },
    /// A program was killed in the middle of a change to the file, which had no write-ahead log then, and its journal is still
    /// there. Whoever opens the file to write takes that change back first, and so a start does. A look cannot.
    Journal,
}

/// A look at the store at a path. Each reading opens the file anew and closes it again. Where there is no file, or an empty
/// one, it finds a store without any table, as the first start does, unless [its log is there](InTheWay::LogAlone). It does
/// not open an empty one, so it does not notice that nobody may read it.
#[derive(Clone, Debug)]
pub struct Look {
    path: PathBuf,
    in_the_way: Arc<OnceLock<InTheWay>>,
}

impl Look {
    /// The store at `path`. Nothing is opened yet.
    #[must_use]
    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            in_the_way: Arc::default(),
        }
    }

    /// Whether a start would take the file: that it belongs to the node, has no table with one of the names `no_longer`, and
    /// every table of `shapes` that is there is as it should be.
    ///
    /// # Errors
    ///
    /// What [`Store::open`], [`Store::refuse_tables`] and [`Store::check`] would say of the file, the first of them. And
    /// [`StoreError::Gone`] when its [log is alone](InTheWay::LogAlone), of which those say nothing.
    pub fn check(&self, shapes: &[Shape], no_longer: &[&'static str]) -> Result<(), StoreError> {
        self.read_tables(&[], |moment| {
            refuse_tables(moment, no_longer)?;
            has_tables(moment, shapes).map(drop)
        })
    }

    /// What the first reading that failed has found in its way. `None` when none has, or when nobody knows more than its error
    /// says.
    #[must_use]
    pub fn in_the_way(&self) -> Option<InTheWay> {
        self.in_the_way.get().copied()
    }

    /// Where the file of the store is, or where a start makes it: at the end of every link that the path is.
    ///
    /// # Errors
    ///
    /// [`StoreError::Sqlite`] with the words of the operating system when it does not let anybody follow a link.
    pub fn place(&self) -> Result<PathBuf, StoreError> {
        Ok(behind_links(&std::path::absolute(&self.path)?)?)
    }

    /// `None` beside the connection when the file has no log. A start gives it one.
    fn open(&self) -> Result<(Connection, Option<Files>), StoreError> {
        let path = std::path::absolute(&self.path)?;
        // Right before the connection. Whoever empties the file after this can still lose the log.
        let Some(database) = self.number_unless_empty(&path, found_at)? else {
            return Ok((Connection::open_in_memory()?, None));
        };
        let connection = connect(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // An empty one is as good as none, and that of another program is refused.
        is_new(&connection.unchecked_transaction()?)?;
        let mode: String = connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        if mode != "wal" {
            return Ok((connection, None));
        }
        let files = Files::of(&connection, &path, database)?;
        files.check_log(&connection)?;
        Ok((connection, Some(files)))
    }

    /// The number of the file at `path`, and `None` when there is none or it is empty. That is an error when the log beside it
    /// has something, or when nobody can say whether it has. `look_at` is [`found_at`], but for a test.
    pub(super) fn number_unless_empty(
        &self,
        path: &Path,
        mut look_at: impl FnMut(&Path) -> io::Result<Option<Metadata>>,
    ) -> Result<Option<FileNumber>, StoreError> {
        let mut log = self.place()?.into_os_string();
        log.push("-wal");
        // The log first. A first start can make both meanwhile, and SQLite writes the database before there is a log. So a log
        // that was seen here has its file by the next look, unless it lies alone.
        let bytes = look_at(log.as_ref())?.map_or(0, |log| log.len());
        let found = look_at(path)?;
        let is_there = found.is_some();
        if let Some(found) = found.filter(|it| !is_empty(it)) {
            return Ok(Some(number_in(&found)));
        }
        if bytes > LOG_HEADER {
            let alone = InTheWay::LogAlone { bytes, is_there };
            self.in_the_way.get_or_init(|| alone);
            return Err(StoreError::Gone);
        }
        Ok(None)
    }

    fn read_now<T, E: From<StoreError>>(
        &self,
        shapes: &[Shape],
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let (connection, files) = self.open()?;
        let are_there = || files.as_ref().map_or(Ok(()), Files::check);
        are_there()?;
        let moment = with_every_table(&connection, shapes)?;
        let found = read(&moment);
        drop(moment);
        are_there()?;
        found
    }
}

impl ReadTables for Look {
    fn read_tables<T, E: From<StoreError>>(
        &self,
        shapes: &[Shape],
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let before = Said::so_far();
        let found = self.read_now(shapes, read);
        if found.is_err() && before.was_damaged() {
            self.in_the_way.get_or_init(|| InTheWay::Damage);
        } else if found.is_err() && before.was_unfinished() {
            self.in_the_way.get_or_init(|| InTheWay::Journal);
        }
        found
    }
}

/// A transaction in which every table of `shapes` is there. The missing ones are of this connection alone and in memory, so
/// also a connection that only reads can have them.
///
/// SQLite counts the numbers of `AUTOINCREMENT` for them apart, and then finds those counts alone. So of the `shapes` of one
/// reading only one may have that.
fn with_every_table<'a>(
    connection: &'a Connection,
    shapes: &[Shape],
) -> Result<Transaction<'a>, StoreError> {
    // MEMORY.
    set(connection, "temp_store", 2)?;
    let moment = connection.unchecked_transaction()?;
    for shape in shapes {
        if !has_table(&moment, shape)? {
            let table = shape.table.replacen("CREATE TABLE", "CREATE TEMP TABLE", 1);
            moment.execute_batch(&table)?;
        }
    }
    Ok(moment)
}
