//! A connection that only reads, and that is held to the files at the path.

use std::path::Path;

use rusqlite::{Connection, Transaction};

use super::files::{Files, number_at};
use super::{Shape, StoreError, open_to_read};

/// Reads the store like a connection of [`open_to_read`], and gives nothing out of a file that is not at its path.
///
/// A connection goes on reading its files when they were moved away or replaced, and SQLite says that all is well. So
/// this looks at the paths before each reading and after it, as a [writer](super::Writer) does around a change.
#[derive(Debug)]
pub(crate) struct BoundReader {
    /// While it is open, no other file can get the numbers of its files.
    connection: Connection,
    files: Files,
}

impl BoundReader {
    /// Opens the store at `path` to read the tables of `shapes`.
    ///
    /// # Errors
    ///
    /// As for [`open_to_read`]. [`StoreError::Gone`] also when a file was replaced meanwhile, and when another process
    /// has a log open that is no longer at its path.
    pub(crate) fn open(path: &Path, shapes: &[Shape]) -> Result<Self, StoreError> {
        let path = std::path::absolute(path)?;
        let database = number_at(&path)?;
        let connection = open_to_read(&path, shapes)?;
        let files = Files::of(&connection, &path, database)?;
        files.check_log(&connection)?;
        files.check()?;
        Ok(Self { connection, files })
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
        let forgets = self.connection.execute_batch("PRAGMA shrink_memory");
        forgets.map_err(StoreError::from)?;
        let moment = self.connection.unchecked_transaction();
        let moment = moment.map_err(StoreError::from)?;
        let found = read(&moment);
        drop(moment);
        self.files.check()?;
        found
    }

    /// The connection, for a test that does something while a reading goes on.
    #[cfg(test)]
    pub(crate) fn connection(&mut self) -> &mut Connection {
        &mut self.connection
    }
}
