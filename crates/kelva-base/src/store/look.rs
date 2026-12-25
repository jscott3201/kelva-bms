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
//! **So nobody may look whose files the node cannot write to.** Its own user may, and so may root: SQLite gives what it makes
//! for root to the owner of the database. Whoever calls this sees to that. SQLite documents it under "Read-Only Databases" in
//! [Write-Ahead Logging](https://www.sqlite.org/wal.html), and under "Recovery" in
//! [WAL-mode File Format](https://www.sqlite.org/walformat.html).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OpenFlags, Transaction};

use super::files::{Files, number_of};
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

/// A look at the store at a path. Each reading opens the file anew and closes it again. Where there is no file, or an empty
/// one, it finds a store without any table, as the first start does.
#[derive(Clone, Debug)]
pub struct Look {
    path: PathBuf,
    /// An error has only the words of SQLite, which do not say whether it was the file.
    has_found_damage: Arc<AtomicBool>,
}

impl Look {
    /// The store at `path`. Nothing is opened yet.
    #[must_use]
    pub fn at(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            has_found_damage: Arc::default(),
        }
    }

    /// Whether a start would take the file: that it belongs to the node, has no table with one of the names `no_longer`, and
    /// every table of `shapes` that is there is as it should be.
    ///
    /// # Errors
    ///
    /// What [`Store::open`], [`Store::refuse_tables`] and [`Store::check`] would say of the file, the first of them.
    pub fn check(&self, shapes: &[Shape], no_longer: &[&'static str]) -> Result<(), StoreError> {
        self.read_tables(&[], |moment| {
            refuse_tables(moment, no_longer)?;
            has_tables(moment, shapes).map(drop)
        })
    }

    /// Whether a reading has failed because the file is damaged or is no database. That does not pass by itself, and no start
    /// gets by it. After any other error of SQLite nobody knows that.
    #[must_use]
    pub fn has_found_damage(&self) -> bool {
        self.has_found_damage.load(Ordering::Relaxed)
    }

    /// `None` beside the connection when the file has no log. A start gives it one.
    fn open(&self) -> Result<(Connection, Option<Files>), StoreError> {
        let path = std::path::absolute(&self.path)?;
        let Some(database) = number_of(&path)? else {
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
            self.has_found_damage.store(true, Ordering::Relaxed);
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
