//! The user that a test starts the node as.
//!
//! The node refuses to run as root (`src/main.rs`), and it is right to. A test process may be root all the same, as in
//! a container or in an agent's session. Then every test starts the node as [`NOBODY`], with no supplementary group,
//! and first gives the test's folder to that user. So each test checks the same thing when it runs as root as when it
//! runs as anybody else. Only the test of the refusal itself starts the node as root.
//!
//! The standard library changes the user in the child, between `fork` and `exec`: `setgid`, then `setgroups` with no
//! group, then `setuid`, and only after those the change to the folder the command names. Nothing here needs `unsafe`
//! or a tool such as `setpriv`.
//!
//! The folder is given over through one descriptor of it, and never by its path once it is open. Once the folder is
//! nobody's, any process of that user may rename it or put a link in its place, and the folder's name is easy to
//! guess. So a hand-over takes only the folder that the test made, directly in the temporary folder, and gives over
//! what is in it without following a link.
//!
//! When the node cannot be started as that user, for instance because the binary or the temporary folder is in a
//! place that only root may enter, every test that starts it fails with the same one line, which says what to do.
//!
//! Both test binaries of this package include this module.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use rustix::fs::{AtFlags, Dir, FileType, Gid, Mode, OFlags, Uid};
use rustix::io::Errno;

/// The user and the group that the node runs as when the test is root. 65534 is nobody, the overflow id of the
/// kernel, which owns no file that a test needs.
pub const NOBODY: u32 = 65534;

/// Whether this test runs as root. It is the effective user, the one that the node looks at.
pub fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

/// Makes `command` start as the node's user: as [`NOBODY`], with no supplementary group, when this test is root, and
/// unchanged otherwise, as the user of this test.
///
/// # Panics
///
/// When this test is root and the node cannot be started as nobody. The message is one line that says why and what
/// to do, and every test that starts a node fails with the same one.
pub fn as_the_node_user(command: &mut Command) -> &mut Command {
    if !is_root() {
        return command;
    }
    // Once for each test process. The folders of the tests are made in the temporary folder.
    static CANNOT: OnceLock<Option<String>> = OnceLock::new();
    let cannot = CANNOT.get_or_init(|| cannot_start(NOBODY, &std::env::temp_dir()));
    if let Some(why) = cannot {
        panic!("{why}");
    }
    command.uid(NOBODY).gid(NOBODY)
}

/// Which folder a test made: its device and its inode, read when it was made. Another folder, or a link, put at the
/// same path later has others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    device: u64,
    inode: u64,
}

/// Why a folder was not handed over. Nothing outside the folder was given over then; entries in it may have been.
#[derive(Debug)]
pub enum Refused {
    /// The path is not directly in the temporary folder.
    Outside,
    /// The path leads to something other than the folder the test made: a link, a file, or a folder made since.
    NotTheOneMade,
    /// The entry with this name has another name too, perhaps outside the folder, and giving it over would give over
    /// that file as well.
    Linked(OsString),
    /// The system refused a step.
    System(io::Error),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Outside => f.write_str("it is not directly in the temporary folder"),
            Self::NotTheOneMade => f.write_str("it is not the folder that the test made"),
            Self::Linked(name) => write!(f, "its entry {name:?} has another name too"),
            Self::System(error) => write!(f, "the system refused: {error}"),
        }
    }
}

impl From<Errno> for Refused {
    fn from(error: Errno) -> Self {
        Self::System(error.into())
    }
}

/// Whether `path` names an entry directly in the temporary folder, and no deeper or other place. A path that ends in
/// `..` names none.
fn is_in_the_temporary_folder(path: &Path) -> bool {
    path.file_name().is_some() && path.parent() == Some(std::env::temp_dir().as_path())
}

/// Makes the folder `path`, which must be directly in the temporary folder, and gives which folder it is.
///
/// # Panics
///
/// When `path` is not directly in the temporary folder, or the folder cannot be made or read.
pub fn make_folder(path: &Path) -> Identity {
    assert!(is_in_the_temporary_folder(path), "{path:?}");
    fs::create_dir(path).unwrap();
    // Nobody but root and the test may move the folder yet: it is the test's, in a temporary folder that is the test's
    // own or whose sticky bit lets no other user move an entry of somebody else.
    let made = fs::symlink_metadata(path).unwrap();
    assert!(made.is_dir(), "{path:?}");
    Identity {
        device: made.dev(),
        inode: made.ino(),
    }
}

/// Gives `folder` and each entry directly in it to the node's user when this test is root. Then the node can write
/// there, and change or remove what the test wrote.
///
/// It opens `folder` once, without following a link, checks that it is the folder `made` names, directly in the
/// temporary folder, and from then on works on that descriptor alone. A link in the folder is given over itself, never
/// what it leads to. An entry with another name, which can lead out of the folder too, is refused. An entry that is
/// gone by the time it is reached, such as a log that a store removed as it closed, has nothing left to give over.
/// When the test is not root, the same checks run and nothing changes hands.
///
/// An entry could still be swapped between its check and its change. The kernel's protection of hard links
/// (`fs.protected_hardlinks`, on by default) keeps another user from making a second name of a file it does not own.
pub fn hand_over(folder: &Path, made: Identity) -> Result<(), Refused> {
    if !is_in_the_temporary_folder(folder) {
        return Err(Refused::Outside);
    }
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let opened = match rustix::fs::open(folder, flags, Mode::empty()) {
        Ok(opened) => File::from(opened),
        Err(Errno::LOOP | Errno::NOTDIR | Errno::NOENT) => return Err(Refused::NotTheOneMade),
        Err(error) => return Err(error.into()),
    };
    let found = opened.metadata().map_err(Refused::System)?;
    if (found.dev(), found.ino()) != (made.device, made.inode) {
        return Err(Refused::NotTheOneMade);
    }
    let root = is_root();
    let (user, group) = (Some(Uid::from_raw(NOBODY)), Some(Gid::from_raw(NOBODY)));
    if root {
        rustix::fs::fchown(&opened, user, group)?;
    }
    for entry in Dir::read_from(&opened)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let stat = match rustix::fs::statat(&opened, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => stat,
            Err(Errno::NOENT) => continue,
            Err(error) => return Err(error.into()),
        };
        let is_folder = FileType::from_raw_mode(stat.st_mode) == FileType::Directory;
        if !is_folder && stat.st_nlink > 1 {
            let name = OsStr::from_bytes(name.to_bytes()).to_owned();
            return Err(Refused::Linked(name));
        }
        if !root || (stat.st_uid, stat.st_gid) == (NOBODY, NOBODY) {
            continue;
        }
        match rustix::fs::chownat(&opened, name, user, group, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// Why the node cannot be started as `user` and group `user` in `folder`, as one line, or `None` when it can: then it
/// printed its version there and ended with 0. The line names the binary too, since it may be the binary that the user
/// cannot reach.
pub fn cannot_start(user: u32, folder: &Path) -> Option<String> {
    let node = env!("CARGO_BIN_EXE_kelva-node");
    let mut command = Command::new(node);
    command.arg("--version").current_dir(folder);
    let started = command.uid(user).gid(user).stdin(Stdio::null()).output();
    let why = match started {
        Ok(output) if output.status.success() => return None,
        Ok(output) => format!("it ended with {}", output.status),
        Err(error) => error.to_string(),
    };
    let why = why.replace(['\n', '\r'], " ");
    Some(format!(
        "the node {node:?} cannot be started as user {user} in {folder:?} ({why}), and it does not run as root: run \
         the gate as a user that is not root"
    ))
}
