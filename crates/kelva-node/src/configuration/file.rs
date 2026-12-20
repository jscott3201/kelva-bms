//! Reads the file from the disk: a regular file only, and no more of it than it may hold.

use std::error::Error;
use std::fmt;
use std::fs::{self, File, FileType};
use std::io::{self, Read};
use std::path::Path;

use super::document::MAX_BYTES;

/// Reads the configuration file at `path`, for [`check`](super::check). It takes at most [`MAX_BYTES`]
/// into memory, whatever the file system says of the size.
///
/// A link is followed. Nothing is made, changed or locked.
///
/// # Errors
///
/// [`Unreadable`] when there is no file of a size that the node takes, or it may not be read.
pub fn read_file(path: &Path) -> Result<Vec<u8>, Unreadable> {
    // Ask before opening: to open a pipe waits until somebody writes to it, and to open a device can do
    // something to it. A pipe that takes the place of the file between the two calls still makes it wait.
    refuse_other_than_file(fs::metadata(path)?.file_type())?;
    let file = File::open(path)?;
    // Another one may have been put there meanwhile.
    refuse_other_than_file(file.metadata()?.file_type())?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(Unreadable::TooLarge);
    }
    Ok(bytes)
}

fn refuse_other_than_file(found: FileType) -> Result<(), Unreadable> {
    if found.is_file() {
        Ok(())
    } else if found.is_dir() {
        Err(Unreadable::Folder)
    } else {
        Err(Unreadable::NotAFile)
    }
}

/// Why there are no bytes to check.
#[derive(Debug)]
pub enum Unreadable {
    /// There is a folder at the path.
    Folder,
    /// There is a device, a pipe or a socket at the path.
    NotAFile,
    /// The file is longer than [`MAX_BYTES`].
    TooLarge,
    /// The operating system does not give it.
    Io(io::Error),
}

impl From<io::Error> for Unreadable {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Folder => write!(f, "it is a folder and not a file"),
            Self::NotAFile => write!(f, "it is a device, a pipe or a socket and not a file"),
            Self::TooLarge => write!(f, "it is longer than {MAX_BYTES} bytes"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl Error for Unreadable {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}
