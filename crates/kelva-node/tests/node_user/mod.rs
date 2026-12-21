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
//! When the node cannot be started as that user, for instance because the binary or the temporary folder is in a
//! place that only root may enter, every test that starts it fails with the same one line, which says what to do.
//!
//! Both test binaries of this package include this module.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::lchown;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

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

/// Gives `folder` and each entry directly in it to the node's user, when this test is root. Then the node can write
/// there, and change or remove what the test wrote. A link is given over itself, never what it leads to, so nothing
/// outside the folder changes hands. An entry that is gone by the time it is reached, such as a log that a store
/// removed as it closed, has nothing left to give over.
///
/// # Panics
///
/// When the folder cannot be read or given over, or an entry that is still there cannot be.
pub fn hand_over(folder: &Path) {
    if !is_root() {
        return;
    }
    lchown(folder, Some(NOBODY), Some(NOBODY)).unwrap();
    for entry in fs::read_dir(folder).unwrap() {
        let given = lchown(entry.unwrap().path(), Some(NOBODY), Some(NOBODY));
        if let Err(error) = given
            && error.kind() != ErrorKind::NotFound
        {
            panic!("{error}");
        }
    }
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
