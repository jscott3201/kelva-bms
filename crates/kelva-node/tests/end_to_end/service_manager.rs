//! What the service manager that starts the real process hears of it, in real time. The test is that service manager.

use std::os::unix::net::UnixDatagram;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use rustix::process::Signal;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};

use crate::site::{LONG, Site};

pub const READY: &str = "READY=1";
pub const PING: &str = "WATCHDOG=1";
const STOPPING: &str = "STOPPING=1\nEXTEND_TIMEOUT_USEC=20000000\nWATCHDOG=1";
const PING_OF_A_STOP: &str = "EXTEND_TIMEOUT_USEC=20000000\nWATCHDOG=1";

/// The time now, as the log of the node writes it. Two of them compare as their times do.
fn now() -> String {
    let mut time = String::new();
    SystemTime.format_time(&mut Writer::new(&mut time)).unwrap();
    time
}

/// Listens, and gives when each message came.
pub fn listen(socket: UnixDatagram) -> Receiver<(String, String)> {
    let (tell, told) = channel();
    thread::spawn(move || {
        let mut text = [0; 256];
        while let Ok(length) = socket.recv(&mut text) {
            let text = String::from_utf8(text[..length].to_vec()).unwrap();
            if tell.send((now(), text)).is_err() {
                return;
            }
        }
    });
    told
}

/// The value of the fan is released while the device takes its time.
#[tokio::test(flavor = "multi_thread")]
async fn the_node_is_ready_once_its_api_listens_and_pings_until_it_has_released_its_claim_and_stopped()
 {
    let site = Site::new().await;
    let path = site.folder.join("notify");
    let heard = listen(UnixDatagram::bind(&path).unwrap());
    let mut command = site.command();
    command.env("NOTIFY_SOCKET", &path);
    let mut node = site.start_by(command);
    node.turn_on_the_fan();
    let next = || heard.recv_timeout(LONG).unwrap();
    let ready = loop {
        let (at, text) = next();
        if text == READY {
            break at;
        }
        assert!(text.starts_with("EXTEND_TIMEOUT_USEC="), "{text}");
    };
    for _ in 0..3 {
        assert_eq!(next().1, PING);
    }

    site.device.answer_after(Duration::from_millis(700));
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    assert!(site.fans_slot_is_empty().await);
    let mut said: Vec<_> = heard.try_iter().collect();
    said.retain(|(_, text)| text != PING);
    assert_eq!(said[0].1, STOPPING);
    let mut rest = said[1..].iter();
    assert!(rest.all(|(_, text)| text == PING_OF_A_STOP), "{said:?}");

    let at = |words: &str| {
        let lines = node.lines_with(words);
        let [line] = *lines else {
            panic!("{words} {lines:?}");
        };
        line.split_whitespace().next().unwrap().to_owned()
    };
    assert!(at("the API listens") < ready, "{ready}");
    let releases = at("part=command authority before=running after=stopping");
    let released = at("stopped part=command authority");
    let is_meanwhile = |at: &String| releases < *at && *at < released;
    assert!(
        said.iter().any(|(at, _)| is_meanwhile(at)),
        "{releases} {released} {said:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_nobody_listens_to_says_so_once_and_runs() {
    let site = Site::new().await;
    for (name, level) in [(None, " INFO "), (Some("vsock:2:1234"), " WARN ")] {
        let mut command = site.command();
        command.envs(name.map(|name| ("NOTIFY_SOCKET", name)));
        let mut node = site.start_by(command);
        node.signal(Signal::TERM);
        assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
        let told = node.lines_with("service manager");
        assert!(told.len() == 1 && told[0].contains(level), "{told:?}");
    }
}
