//! What is sent in each state, and how the service manager is named.

use super::*;
use crate::node::tests::building::{Folder, Log, SECOND};

pub const READY: &str = "READY=1";
pub const PING: &str = "WATCHDOG=1";
pub const STOPPING: &str = "STOPPING=1\nEXTEND_TIMEOUT_USEC=20000000\nWATCHDOG=1";
pub const PING_OF_A_STOP: &str = "EXTEND_TIMEOUT_USEC=20000000\nWATCHDOG=1";
/// What a step at the disk asks for: 20 seconds and 5 more.
pub const STEP: &str = "EXTEND_TIMEOUT_USEC=25000000";
/// What a question asks for: 10 seconds and 5 more.
pub const QUESTION: &str = "EXTEND_TIMEOUT_USEC=15000000";

/// The rows are all that systemd can have been told, and the columns all stages, also those that no node comes to.
#[test]
fn what_is_sent_in_each_stage_follows_from_what_systemd_was_told_before() {
    let nothing = None;
    let stages = [Stage::Starts, Stage::Serves, Stage::Stops, Stage::Ends];
    let of_a_step = Told::Start(Some(20 * SECOND));
    let (ready, ping) = (Some(READY), Some(PING));
    let (first, next) = (Some(STOPPING), Some(PING_OF_A_STOP));
    for (told, expected, then) in [
        // Now, and in the next look when this was sent.
        (
            Told::Start(None),
            [nothing, ready, first, nothing],
            [nothing, ping, next, nothing],
        ),
        (
            of_a_step,
            [Some(STEP), ready, first, nothing],
            [nothing, ping, next, nothing],
        ),
        (
            Told::Ready,
            [nothing, ping, first, nothing],
            [nothing, ping, next, nothing],
        ),
        (
            Told::Stopping,
            [nothing, nothing, next, nothing],
            [nothing, nothing, next, nothing],
        ),
        (Told::Everything, [nothing; 4], [nothing; 4]),
    ] {
        for ((stage, expected), then) in stages.into_iter().zip(expected).zip(then) {
            let message = told.next(stage);
            let text = message.map(Message::text);
            assert_eq!(text.as_deref(), expected, "{told:?} {stage:?}");
            let after = message.map_or(told, |message| told.after(message));
            let text = after.next(stage).map(Message::text);
            assert_eq!(text.as_deref(), then, "after {told:?} {stage:?}");
        }
    }
}

/// The node runs on in each case, and says once that nobody is told.
#[test]
fn a_name_that_is_not_set_or_is_empty_is_nobody_and_so_is_one_of_an_unknown_form() {
    let not_set =
        "INFO no service manager is told how the node does, because it has not set NOTIFY_SOCKET";
    let named = |name: Option<&str>| {
        let log = Log::new();
        let manager = ServiceManager::named_by(name.map(OsStr::new));
        (Reporter::to(manager).is_some(), log.with(""))
    };
    for name in [None, Some("")] {
        assert_eq!(named(name), (false, vec![not_set.to_owned()]), "{name:?}");
    }
    let too_long = format!("/{}", "long/".repeat(100));
    let no_file = if cfg!(target_os = "linux") {
        "@"
    } else {
        "@name"
    };
    for name in ["vsock:2:1234", "notify", "@", no_file, &too_long] {
        let (is_told, lines) = named(Some(name));
        assert!(!is_told && lines.len() == 1, "{name} {lines:?}");
        assert!(
            lines[0].starts_with("WARN no service manager is told"),
            "{lines:?}"
        );
        assert!(lines[0].contains(name), "{lines:?}");
    }
    let nobody_there = Folder::new().0.join("notify");
    assert_eq!(named(nobody_there.to_str()), (true, Vec::new()));
}

/// systemd names such a socket by an `@`, and it has no file.
#[cfg(target_os = "linux")]
#[test]
fn a_name_without_a_file_is_reached_on_linux() {
    use std::os::linux::net::SocketAddrExt;
    let name = format!("kelva-node-notify-{}", std::process::id());
    let address = SocketAddr::from_abstract_name(&name).unwrap();
    let socket = UnixDatagram::bind_addr(&address).unwrap();
    socket.set_read_timeout(Some(30 * SECOND)).unwrap();
    let manager = ServiceManager::named_by(Some(OsStr::new(&format!("@{name}"))));
    Reporter::to(manager).unwrap().look(Stage::Serves);
    let mut text = [0; 64];
    let length = socket.recv(&mut text).unwrap();
    assert_eq!(text[..length], *READY.as_bytes());
}
