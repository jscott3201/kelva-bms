//! Whether a connection still writes to the files that the next one will open.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::StoreError;

/// Which files a store is bound to: the database, the write-ahead log, where a change is until it is moved
/// into the database, and the index of the log, which also holds the locks between processes.
///
/// A connection goes on writing to its files when one of them was deleted or another was put in its place,
/// and SQLite says that all is well. Nobody finds those changes again.
///
/// It knows a file by its number, so it notices another file in the place of this one and nothing else. A
/// file that somebody writes over keeps its number.
#[derive(Debug)]
pub(super) struct Files {
    /// As it was given. A link in it can be turned to another file.
    database: PathBuf,
    /// Where SQLite found the database behind every link. The other two are beside it.
    real: PathBuf,
    log: PathBuf,
    index: PathBuf,
    numbers: [FileNumber; 3],
}

/// The numbers of the device and of the file on it.
pub(super) type FileNumber = (u64, u64);

impl Files {
    /// The files of `connection`, which has the one with the number `database` open as its database. Ask
    /// right after it was set up: nobody can ask SQLite which log it has open.
    ///
    /// They keep their numbers for as long as a connection is open: SQLite deletes the log and the index
    /// with the last one only.
    pub(super) fn of(
        connection: &Connection,
        path: &Path,
        database: FileNumber,
    ) -> Result<Self, StoreError> {
        // They are there from the first read on, and not from the switch to the log.
        connection.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
        let real = connection.path().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidFilename, "the path is not UTF-8")
        })?;
        let [log, index] = ["-wal", "-shm"].map(|end| PathBuf::from(format!("{real}{end}")));
        Ok(Self {
            numbers: [database, number_at(&log)?, number_at(&index)?],
            database: path.to_owned(),
            real: real.into(),
            log,
            index,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.database
    }

    /// Whether whoever opens `path`, where the file of this number is now, means these files: by their path,
    /// also when they are gone, or by another name of the same file.
    pub(super) fn are_those_of(&self, path: &Path, number: Option<FileNumber>) -> bool {
        self.database == path || self.real == path || number == Some(self.numbers[0])
    }

    /// Asks the operating system three times, which takes microseconds. A path that cannot be looked at
    /// counts as one without its file.
    pub(super) fn are_there(&self) -> bool {
        let paths = [&self.database, &self.log, &self.index];
        let found = paths.map(|path| number_of(path).ok().flatten());
        found == self.numbers.map(Some)
    }

    /// # Errors
    ///
    /// [`StoreError::Gone`] when one of them is not there.
    pub(super) fn check(&self) -> Result<(), StoreError> {
        if self.are_there() {
            Ok(())
        } else {
            Err(StoreError::Gone)
        }
    }
}

/// The number of the file at `path`, and `None` when none is there.
///
/// It looks and does not open: whoever closes a file takes away every lock that the process has on it,
/// also those of SQLite.
pub(super) fn number_of(path: &Path) -> io::Result<Option<FileNumber>> {
    match fs::metadata(path) {
        Ok(found) => Ok(Some((found.dev(), found.ino()))),
        Err(error) => match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Ok(None),
            _ => Err(error),
        },
    }
}

/// The number of the file that has to be at `path`.
pub(super) fn number_at(path: &Path) -> Result<FileNumber, StoreError> {
    number_of(path)?.ok_or(StoreError::Gone)
}
