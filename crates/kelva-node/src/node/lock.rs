//! Keeps a second node off the store.
//!
//! SQLite lets several processes write to one file in turn, so the store does not refuse a second node. Two nodes
//! on one ledger would each take the claims of the other for their own, and the first one that stops would release
//! them all. So a node locks a file beside its store for as long as it runs.
//!
//! The lock is one of the operating system on an open file. It is gone when the process is, however that ended, so
//! none is ever left behind. The file itself stays: to delete it could take the lock from a node that has just
//! opened it.
//!
//! It is a file of its own because SQLite keeps locks on the store. They are lost when a process closes any handle
//! to that file.
//!
//! A store has one lock through whatever symbolic links it is reached. Hard links are not followed, because nothing
//! leads from one name of a file to the others: two nodes on two such names are not kept apart.

use std::error::Error;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

/// The lock of one store. It ends when this is dropped.
#[derive(Debug)]
pub(super) struct StoreLock {
    path: PathBuf,
    /// Nothing is read from it or written to it.
    _file: File,
}

/// Why the store is not locked for this node.
#[derive(Debug)]
pub enum NotLocked {
    /// Another node has the store open.
    InUse(PathBuf),
    /// The file of the lock, at this path, cannot be opened or locked.
    Failed(PathBuf, io::Error),
}

impl fmt::Display for NotLocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse(path) => write!(
                f,
                "another node has the store open: it holds the lock {path:?}"
            ),
            Self::Failed(path, error) => {
                write!(f, "the store cannot be locked at {path:?}: {error}")
            }
        }
    }
}

impl Error for NotLocked {}

impl StoreLock {
    /// Locks the store at `store`, whether it is there or not. It makes the file of the lock, and waits for nobody.
    pub(super) fn take(store: &Path) -> Result<Self, NotLocked> {
        Self::take_at(path_of_lock(store)?)
    }

    /// Looks again where the store at `store` is, now that it is open, and locks it there too if its lock is another one
    /// than `held`. It is when the path was a symbolic link to a file that was not there yet.
    pub(super) fn take_another(store: &Path, held: &Path) -> Result<Option<Self>, NotLocked> {
        let path = path_of_lock(store)?;
        if path == held {
            return Ok(None);
        }
        Self::take_at(path).map(Some)
    }

    /// The path of its file.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    fn take_at(path: PathBuf) -> Result<Self, NotLocked> {
        let failed = |error| NotLocked::Failed(path.clone(), error);
        let mut options = OpenOptions::new();
        // It is never written to, so one that is there keeps what is in it.
        let options = options.write(true).create(true).truncate(false);
        let file = options.open(&path).map_err(failed)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { path, _file: file }),
            Err(TryLockError::WouldBlock) => Err(NotLocked::InUse(path)),
            Err(TryLockError::Error(error)) => Err(failed(error)),
        }
    }
}

fn path_of_lock(store: &Path) -> Result<PathBuf, NotLocked> {
    path_of(store).map_err(|error| NotLocked::Failed(store.to_owned(), error))
}

/// The path of the lock: that of the store with `.lock` after it. The same store has one, also when somebody reaches
/// it through a symbolic link.
fn path_of(store: &Path) -> io::Result<PathBuf> {
    let store = match fs::canonicalize(store) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let no_name = || io::Error::from(io::ErrorKind::InvalidInput);
            let folder = store.parent().ok_or_else(no_name)?;
            fs::canonicalize(folder)?.join(store.file_name().ok_or_else(no_name)?)
        }
        found => found?,
    };
    let mut path = OsString::from(store);
    path.push(".lock");
    Ok(path.into())
}
