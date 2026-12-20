//! Whether a connection still writes to the files that the next one will open.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::StoreError;

/// Which files were at a path when a connection opened them: the database, and the write-ahead log beside
/// it, where a change is until it is moved into the database.
///
/// A connection goes on writing to its files when one of them was deleted or another was put in its place,
/// and SQLite says that all is well. Nobody finds those changes again.
///
/// It knows a file by its number, so it notices another file in the place of this one and nothing else. A
/// file that somebody writes over keeps its number.
#[derive(Debug)]
pub struct Place {
    database: PathBuf,
    log: PathBuf,
    files: [FileNumber; 2],
}

/// The numbers of the device and of the file on it.
type FileNumber = (u64, u64);

impl Place {
    /// The place of the files that `connection` has just opened at `path`.
    ///
    /// The log has the number that it gets here for as long as the connection is open: SQLite deletes it
    /// with the last connection only.
    pub(super) fn of(connection: &Connection, path: &Path) -> Result<Self, StoreError> {
        // The log is there from the first read on, and not from the switch to it.
        connection.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
        let database = std::path::absolute(path)?;
        let mut log = database.clone().into_os_string();
        log.push("-wal");
        let log = PathBuf::from(log);
        let files = files_at(&database, &log)?;
        Ok(Self {
            database,
            log,
            files,
        })
    }

    /// Whether both files are still at their paths. It asks the operating system twice, which takes
    /// microseconds. A path that cannot be looked at counts as one without its file.
    #[must_use]
    pub fn has_its_files(&self) -> bool {
        files_at(&self.database, &self.log).is_ok_and(|files| files == self.files)
    }
}

fn files_at(database: &Path, log: &Path) -> io::Result<[FileNumber; 2]> {
    Ok([number_of(database)?, number_of(log)?])
}

fn number_of(path: &Path) -> io::Result<FileNumber> {
    let found = fs::metadata(path)?;
    Ok((found.dev(), found.ino()))
}
