//! The zone files of the operating system. Each is input from outside: it is opened only when it is a regular file, and
//! no more of it is read than it may hold.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone as Rules;

use super::data::{Reason, Release};
use super::name::ZoneName;

/// Where an operating system has its zone files. On macOS it is a link.
const INSTALLED: &str = "/usr/share/zoneinfo";

/// The longest zone file that is read, in bytes. The longest one of release 2026f has 3,872.
pub(super) const LONGEST_FILE: u64 = 64 * 1024;

/// Where a zone file says the version of its format. It is zero for the first one, and a digit for a later one.
const VERSION_AT: usize = 4;

/// How much is read of a file that says the release, in bytes. It says so at its beginning.
const BEGINNING: u64 = 64;

/// The files that can say the release, and what stands before it. Linux has the first one, macOS has both.
const SAY_THE_RELEASE: [(&str, &[u8]); 2] = [("tzdata.zi", b"# version "), ("+VERSION", b"")];

/// How many names are looked at in one folder. The fullest one of release 2026f has 147.
const MOST_ENTRIES: usize = 10_000;

/// The operating system's copy of the zone data: a folder with a file for each zone. To make one reads nothing.
#[derive(Clone, Debug)]
pub struct SystemZones {
    folder: PathBuf,
}

impl SystemZones {
    /// The copy where an operating system has it, `/usr/share/zoneinfo`. Neither `TZ` nor `TZDIR` changes that.
    #[must_use]
    pub fn installed() -> Self {
        Self::at(INSTALLED)
    }

    /// The copy in `folder`.
    #[must_use]
    pub fn at(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    /// The release that the copy declares, or why there is none.
    pub(super) fn release(&self) -> Result<Release, Reason> {
        match fs::read_dir(&self.folder).map(|mut entries| entries.next()) {
            Ok(Some(_)) => {}
            Ok(None) => return Err(Reason::NoSystemFiles),
            Err(error) if is_absent(&error) => return Err(Reason::NoSystemFiles),
            Err(_) => return Err(Reason::Unreadable),
        }
        let mut reason = Reason::NoReleaseDeclared;
        for (file, before) in SAY_THE_RELEASE {
            match read(&self.folder.join(file), BEGINNING) {
                Ok(said) => {
                    let release = said.strip_prefix(before).and_then(Release::at_start_of);
                    if let Some(release) = release {
                        return Ok(release);
                    }
                }
                Err(error) if is_absent(&error) => {}
                Err(_) => reason = Reason::Unreadable,
            }
        }
        Err(reason)
    }

    /// The rules in the file of the zone `name`, or why there are none.
    pub(super) fn rules(&self, name: &ZoneName) -> Result<Rules, Reason> {
        let bytes = match self.zone_file(name) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Err(Reason::FileMissing),
            Err(error) if is_absent(&error) => return Err(Reason::FileMissing),
            Err(_) => return Err(Reason::Unreadable),
        };
        if bytes.len() as u64 > LONGEST_FILE {
            return Err(Reason::FileTooLarge);
        }
        // A file of the first version of the format has no rules for the time after its last change, and `jiff` takes
        // it. No release that is later than the bundled one comes in that version.
        if bytes.get(VERSION_AT) == Some(&0) {
            return Err(Reason::FileDoesNotParse);
        }
        Rules::tzif(name.as_str(), &bytes).map_err(|_| Reason::FileDoesNotParse)
    }

    /// The zone's file, up to one byte more than it may have, or `None` when none is spelled so. The file system of a
    /// Mac opens `america/chicago` too, so this looks for the name in the folders.
    pub(super) fn zone_file(&self, name: &ZoneName) -> io::Result<Option<Vec<u8>>> {
        let mut path = self.folder.clone();
        'parts: for part in name.as_str().split('/') {
            for entry in fs::read_dir(&path)?.take(MOST_ENTRIES) {
                if entry?.file_name() == part {
                    path.push(part);
                    continue 'parts;
                }
            }
            return Ok(None);
        }
        read(&path, LONGEST_FILE + 1).map(Some)
    }
}

/// At most `limit` bytes from the beginning of the regular file at `path`. A link is followed.
fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let is_file = |found: fs::Metadata| match found.is_file() {
        true => Ok(()),
        false => Err(io::Error::other("no regular file")),
    };
    // Ask before opening: to open a pipe waits until somebody writes to it, and to open a device can do something to
    // it. A pipe that takes the place of the file between the two calls still makes it wait.
    is_file(fs::metadata(path)?)?;
    let file = File::open(path)?;
    // Another one may have been put there meanwhile.
    is_file(file.metadata()?)?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether nothing is there: no such name, or a file where the path has a folder.
fn is_absent(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}
