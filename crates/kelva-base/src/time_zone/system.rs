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

/// The length of the header of a block in a zone file, in bytes, and where the six counts in it begin.
const HEADER: usize = 44;
const COUNTS_AT: usize = 20;

/// How much is read of a file that says the release, in bytes. It says so at its beginning.
pub(super) const BEGINNING: u64 = 64;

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
            match self.beginning(file) {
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

    /// The beginning of `file`, which can say the release.
    pub(super) fn beginning(&self, file: &str) -> io::Result<Vec<u8>> {
        read(&self.folder.join(file), BEGINNING)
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
        rules_in(name, &bytes).ok_or(Reason::FileDoesNotParse)
    }

    /// The zone's file, up to one byte more than it may have, or `None` when none is spelled so. The file system of a
    /// Mac opens `america/chicago` too, so this looks for the name in the folders.
    pub(super) fn zone_file(&self, name: &ZoneName) -> io::Result<Option<Vec<u8>>> {
        let mut path = self.folder.clone();
        for part in name.as_str().split('/') {
            if !has_entry(&path, part, MOST_ENTRIES)? {
                return Ok(None);
            }
            path.push(part);
        }
        read(&path, LONGEST_FILE + 1).map(Some)
    }
}

/// Whether one of the first `most` names in `folder` is spelled `name`.
pub(super) fn has_entry(folder: &Path, name: &str, most: usize) -> io::Result<bool> {
    for entry in fs::read_dir(folder)?.take(most) {
        if entry?.file_name() == name {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The rules in the zone file `bytes`, when the clocks can go by them.
///
/// `jiff` takes four kinds of file that would give wrong times and no error. One of the first version of the format
/// has no rule for the time after its last change; no release that is later than the bundled one comes in that version.
/// One of a later version can leave the rule out. One with changes that are not in order breaks the search among them. And
/// one that counts leap seconds has every change of the clocks later by those that were before it.
pub(super) fn rules_in(name: &ZoneName, bytes: &[u8]) -> Option<Rules> {
    if bytes.get(VERSION_AT) == Some(&0) {
        return None;
    }
    let rules = Rules::tzif(name.as_str(), bytes).ok()?;
    // The first block is there for a reader of the first version of the format, and is passed over.
    let first = block(bytes, 4)?;
    let block = block(first.behind, 8)?;
    let (changes, _) = block.changes.as_chunks();
    let changes = changes.iter().map(|at| i64::from_be_bytes(*at));
    let is_in_order = changes.is_sorted_by(|earlier, later| earlier < later);
    let has_rule = block.behind.strip_prefix(b"\n")?.first() != Some(&b'\n');
    (block.leap_seconds == 0 && is_in_order && has_rule).then_some(rules)
}

/// What is looked at of a block in a zone file.
struct Block<'a> {
    /// How many leap seconds it counts.
    leap_seconds: usize,
    /// The instants of the changes, one after the other.
    changes: &'a [u8],
    /// What stands behind the block.
    behind: &'a [u8],
}

/// The block that `bytes` begins with. An instant has `time` bytes in it.
fn block(bytes: &[u8], time: usize) -> Option<Block<'_>> {
    let (header, behind) = bytes.split_at_checked(HEADER)?;
    let (counts, _) = header.get(COUNTS_AT..)?.as_chunks();
    // Of the marks for UTC and for standard time, the leap seconds, the changes, the offsets and the letters.
    let sizes = [1, 1, time.checked_add(4)?, time.checked_add(1)?, 6, 1];
    let mut numbers = [0; 6];
    let mut length = 0_usize;
    for ((number, count), size) in numbers.iter_mut().zip(counts).zip(sizes) {
        *number = usize::try_from(u32::from_be_bytes(*count)).ok()?;
        length = length.checked_add(number.checked_mul(size)?)?;
    }
    let [_, _, leap_seconds, changes, ..] = numbers;
    Some(Block {
        leap_seconds,
        changes: behind.get(..changes.checked_mul(time)?)?,
        behind: behind.get(length..)?,
    })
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
