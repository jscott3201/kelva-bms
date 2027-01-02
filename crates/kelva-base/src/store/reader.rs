//! Connections that only read: one for anybody, and one that is held to the files at the path.

use std::path::Path;
use std::sync::Arc;

use rusqlite::{Connection, OpenFlags, Transaction};

use super::files::{Files, found_at, number_at};
use super::reads::Reads;
use super::{Look, Shape, StoreError, connect, has_tables, is_new, open_to_read};

/// Reads the store while others write to it, and changes nothing. [`open_to_read`] gives one.
///
/// # One moment for each reading
///
/// What a closure asks with the transaction of [`read`](Self::read) is all of one moment, and the transaction is over when
/// the closure is. The store has each in a [list](super::Store::read_times) for as long as the closure runs, with the crate that
/// opened the reader. Nothing that belongs to the transaction can be kept after that:
///
/// ```compile_fail
/// # use kelva_base::store::{Reader, StoreError};
/// fn numbers(reader: &Reader) -> Result<Vec<i64>, StoreError> {
///     let mut all = reader.read(|moment| Ok::<_, StoreError>(moment.prepare("SELECT 7")?))?;
///     let found = all.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
///     Ok(found)
/// }
/// ```
///
/// This one differs only in where it asks:
///
/// ```
/// # use kelva_base::store::{Reader, StoreError};
/// fn numbers(reader: &Reader) -> Result<Vec<i64>, StoreError> {
///     reader.read(|moment| {
///         let mut all = moment.prepare("SELECT 7")?;
///         let found = all.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
///         Ok(found)
///     })
/// }
/// ```
///
/// **A closure that runs the text `COMMIT` or `ROLLBACK` ends its own transaction.** What it asks after that is of another
/// moment each time. Nothing refuses it. An error of the disk ends the transaction too, and `is_autocommit` tells either.
/// The list has the reading in both cases until the closure is over.
#[derive(Debug)]
pub struct Reader {
    /// Above the list, so that it has closed when nobody has the list any more.
    connection: Connection,
    by: &'static str,
    /// Whether a long reading is told.
    is_told: bool,
    /// `None` when this process had no store open there.
    reads: Option<Arc<Reads>>,
}

impl Reader {
    pub(super) fn open(
        path: &Path,
        by: &'static str,
        is_told: bool,
        shapes: &[Shape],
    ) -> Result<Self, StoreError> {
        let path = std::path::absolute(path)?;
        let number = number_at(&path)?;
        // Before the connection, so that whoever waits for the last reader waits for this one too while it opens.
        let reads = Reads::of_file(number);
        let connection = connect(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // Also a connection that only reads takes away the log beside an empty file.
        let found = Look::at(&path).number_unless_empty(&path, found_at)?;
        if found.is_none() {
            return Err(StoreError::NoTable);
        }
        let reader = Self {
            connection,
            by,
            is_told,
            reads,
        };
        reader.read(|moment| {
            if is_new(moment)? || !has_tables(moment, shapes)? {
                return Err(StoreError::NoTable);
            }
            let mode: String = moment.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
            if mode != "wal" {
                return Err(StoreError::Setting("journal_mode"));
            }
            Ok(())
        })?;
        Ok(reader)
    }

    /// Gives `read` a transaction that sees the tables as they are at one moment.
    ///
    /// End it soon: for as long as it goes on the log is not emptied, and it grows with every change. Whoever reads much does
    /// so in steps of at most 50 ms, each a reading of its own.
    ///
    /// # Errors
    ///
    /// The error of `read`, and [`StoreError`] when the transaction does not begin, as inside of another one of this reader.
    pub fn read<T, E: From<StoreError>>(
        &self,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        // Above the transaction, so that it leaves the list after the transaction is over.
        let reads = self.reads.as_ref();
        let _listed = reads.map(|reads| reads.begins(self.by, self.is_told));
        let moment = self.connection.unchecked_transaction();
        let moment = moment.map_err(StoreError::from)?;
        read(&moment)
    }

    /// The statements that `prepare` prepares, for many readings. To prepare them anew in each can take longer than to run them.
    ///
    /// Both closures have the connection outside of a reading. So `prepare` runs nothing on it, and `why` no more than a look
    /// at the shape of the tables, as [`Shape::why`] does. SQLite reads the schema for a moment to prepare, and keeps nothing
    /// of that moment.
    ///
    /// # Errors
    ///
    /// What `why` says of the error of `prepare`.
    pub(crate) fn prepare<'a, T>(
        &'a self,
        prepare: impl FnOnce(&'a Connection) -> rusqlite::Result<T>,
        why: impl FnOnce(&Connection, rusqlite::Error) -> StoreError,
    ) -> Result<Ready<T>, StoreError> {
        let prepared = prepare(&self.connection);
        let prepared = prepared.map_err(|error| why(&self.connection, error))?;
        Ok(Ready(prepared))
    }

    /// Does this at each step that SQLite takes for this reader, in the place of what it did there before.
    ///
    /// # Errors
    ///
    /// [`StoreError`], which a connection that is open does not give.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn at_each_step(
        &mut self,
        mut does: impl FnMut() + Send + 'static,
    ) -> Result<(), StoreError> {
        let goes_on = move || {
            does();
            false
        };
        Ok(self.connection.progress_handler(1, Some(goes_on))?)
    }

    /// The connection, for a test that does something beside a reading or in the middle of one.
    #[cfg(test)]
    pub(crate) fn connection(&mut self) -> &mut Connection {
        &mut self.connection
    }

    #[cfg(test)]
    pub(crate) fn into_connection(self) -> Connection {
        self.connection
    }
}

/// What was [prepared](Reader::prepare) outside of a read transaction, and runs only inside one.
pub(crate) struct Ready<T>(T);

impl<T> Ready<T> {
    /// It, for as long as `moment` is borrowed. That is the borrow of the closure of a reading, so nothing of it is left when
    /// the transaction is over.
    pub(crate) fn within<'a>(&'a mut self, _moment: &'a Transaction<'_>) -> &'a mut T {
        &mut self.0
    }
}

/// Reads the store like a [`Reader`], and gives nothing out of a file that is not at its path.
///
/// A connection goes on reading its files when they were moved away or replaced, and SQLite says that all is well. So
/// this looks at the paths before each reading and after it, as a [writer](super::Writer) does around a change.
///
/// Some looks of the store itself are outside of a reading, and so in no list: `PRAGMA shrink_memory` before each one, and at
/// the opening the count on `sqlite_schema` in [`Files::of`], and `wal_checkpoint(NOOP)` and `page_size` in
/// [`Files::check_log`]. A [`Look`] before a start is in none either, and has one moment on a connection of its own.
#[derive(Debug)]
pub(crate) struct BoundReader {
    /// While it is open, no other file can get the numbers of its files.
    reader: Reader,
    files: Files,
}

impl BoundReader {
    /// Opens the store at `path` to read the tables of `shapes`, for the crate `by`.
    ///
    /// # Errors
    ///
    /// As for [`open_to_read`]. [`StoreError::Gone`] also when a file was replaced meanwhile, and when another process
    /// has a log open that is no longer at its path.
    pub(crate) fn open(
        path: &Path,
        by: &'static str,
        shapes: &[Shape],
    ) -> Result<Self, StoreError> {
        let path = std::path::absolute(path)?;
        let database = number_at(&path)?;
        let reader = open_to_read(&path, by, shapes)?;
        let files = Files::of(&reader.connection, &path, database)?;
        files.check_log(&reader.connection)?;
        files.check()?;
        Ok(Self { reader, files })
    }

    /// Gives `read` a transaction that sees the tables as they are at one moment, in the files that are at their paths.
    ///
    /// SQLite ends the transaction when the disk gives an error, and when there is no memory left. What `read` asks after
    /// that is answered all the same, each time as of that moment. `is_autocommit` tells it so.
    ///
    /// # Errors
    ///
    /// The error of `read`, and [`StoreError::Gone`] when a file is not at its path, before `read` or after it.
    pub(crate) fn read<T, E: From<StoreError>>(
        &self,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.files.check()?;
        // Somebody can write another store over the file, which keeps its number. SQLite does not notice that, and would
        // take a part of the answer from the pages that it still has of the old one. The pages that the log has are of the
        // old one all the same, and nothing here or in a writer notices that.
        let forgets = self.reader.connection.execute_batch("PRAGMA shrink_memory");
        forgets.map_err(StoreError::from)?;
        let found = self.reader.read(read);
        self.files.check()?;
        found
    }

    /// The connection, for a test that does something while a reading goes on.
    #[cfg(test)]
    pub(crate) fn connection(&mut self) -> &mut Connection {
        self.reader.connection()
    }
}
