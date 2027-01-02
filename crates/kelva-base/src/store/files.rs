//! Whether a connection still writes to the files that the next one will open.

use std::fs::{self, Metadata};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::wait::Wait;
use super::{BUSY_TIMEOUT, StoreError, while_busy};

/// The bytes that the format of SQLite's write-ahead log gives to its header, and to that of each page in
/// it.
pub(super) const LOG_HEADER: u64 = 32;
pub(super) const PAGE_HEADER: u64 = 24;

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

    /// Looks whether the log is the one that its index tells of.
    ///
    /// The index belongs to everybody who has the database open. When the log was deleted, and another
    /// process still has the old one and the index open, SQLite makes a new log and takes the index as it
    /// is. What it then stores goes behind a gap in the new log, and no start after that finds it.
    ///
    /// # Errors
    ///
    /// [`StoreError::Gone`] when the log is too short for the pages that the index counts. A longer one is
    /// usual: it is written from its beginning again and again. [`StoreError::ReadOnly`] when nobody may
    /// write to one of the two.
    ///
    /// Gives how many pages the log has, and the size of one.
    pub(super) fn check_log(&self, connection: &Connection) -> Result<(u64, u64), StoreError> {
        let (pages, _) = pages_of(connection)?;
        let size: i64 = connection.pragma_query_value(None, "page_size", |row| row.get(0))?;
        // SQLite writes a page first and counts it then, so the length that is asked for later is enough.
        let length = fs::metadata(&self.log)?.len();
        let size = size.unsigned_abs();
        if pages > 0 && length < LOG_HEADER + pages * (PAGE_HEADER + size) {
            return Err(StoreError::Gone);
        }
        Ok((pages, size))
    }

    pub(super) fn path(&self) -> &Path {
        &self.database
    }

    pub(super) fn log(&self) -> &Path {
        &self.log
    }

    pub(super) const fn number_of_database(&self) -> FileNumber {
        self.numbers[0]
    }

    pub(super) const fn number_of_log(&self) -> FileNumber {
        self.numbers[1]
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

/// How many pages the log has, and how many of them are in the database as well. It moves none there: the pages could be
/// those of another log.
pub(super) fn pages_of(connection: &Connection) -> Result<(u64, u64), StoreError> {
    let count = || {
        let count = "PRAGMA wal_checkpoint(NOOP)";
        connection.query_row(count, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
    };
    // SQLite does not wait here for another connection that is changing the index.
    let (pages, moved): (i64, i64) = while_busy(&Wait::of(BUSY_TIMEOUT), || match count()? {
        (false, pages, moved) => Ok((pages, moved)),
        (true, ..) => Err(StoreError::Busy),
    })?;
    // It gives -1 for a database without a log.
    let [pages, moved] = [pages, moved].map(|count| count.max(0).unsigned_abs());
    Ok((pages, moved))
}

/// The number of the file at `path`, and `None` when none is there.
///
/// It looks and does not open: whoever closes a file takes away every lock that the process has on it,
/// also those of SQLite.
pub(super) fn number_of(path: &Path) -> io::Result<Option<FileNumber>> {
    Ok(found_at(path)?.as_ref().map(number_in))
}

pub(super) fn number_in(found: &Metadata) -> FileNumber {
    (found.dev(), found.ino())
}

/// What the operating system says of the file at `path`, and `None` when none is there. It does not open it either.
pub(super) fn found_at(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if is_nothing_there(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether SQLite takes this file for an empty database, and so deletes a log beside it at the first read. No store is like
/// that once it was opened, because the switch to the log writes the first page.
///
/// **One byte is empty too,** as after `echo > node.db`: SQLite gives such a file the length 0 (`unixFileSize` in its source,
/// 3.55.0). From two bytes on it counts a page.
pub(super) fn is_empty(found: &Metadata) -> bool {
    found.is_file() && found.len() <= 1
}

fn is_nothing_there(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Where the file of `path` is, or where it is made when it is not there: at the end of every link. SQLite has the log and the
/// index beside that place.
pub(super) fn behind_links(path: &Path) -> io::Result<PathBuf> {
    // So many the operating system follows as well.
    const MOST_LINKS: u32 = 40;
    let mut path = path.to_owned();
    for _ in 0..MOST_LINKS {
        match fs::read_link(&path) {
            Ok(to) => path = path.parent().unwrap_or(&path).join(to),
            // It is no link.
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => return Ok(path),
            Err(error) if is_nothing_there(&error) => return Ok(path),
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(
        "one link leads to another, and too many of them",
    ))
}

/// The number of the file that has to be at `path`.
pub(super) fn number_at(path: &Path) -> Result<FileNumber, StoreError> {
    number_of(path)?.ok_or(StoreError::Gone)
}
