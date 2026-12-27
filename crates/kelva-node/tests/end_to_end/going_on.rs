//! A real process that is stopped, and another one that is back before the next instant of the rule, or after it.

use std::mem;
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::Signal;
use serde_json::Value as Json;

use crate::site::{LONG, Node, PAUSE, Site};

/// The rule runs each five seconds, and goes on after a gap of at most six and a quarter.
const AWAY: Duration = Duration::from_secs(7);

const RESTORED: &str = "restored";

/// How often a process on a busy machine may be back too late.
const TRIES: usize = 5;

/// Waits until the program of the rule has run in this session, and gives what became of the state from before. Only a rule
/// that went on from that says so of why its run began.
pub fn until_the_rule_has_run(node: &Node, session: usize) -> String {
    let end = Instant::now() + LONG;
    loop {
        let (status, page) = node.get("/api/v0/events?limit=100");
        assert_eq!(status, 200, "{page}");
        let is_first = |event: &&Json| {
            event["session"] == session && event["answer"]["reason"]["code"] == "restarted"
        };
        if let Some(event) = page["events"].as_array().unwrap().iter().find(is_first) {
            let (run, became) = (&event["run"], &event["run"]["stored_state"]);
            let is_restored = became["code"] == RESTORED;
            assert_eq!(run["began_because"] == RESTORED, is_restored, "{run}");
            // On time it was away for a period, by the clock and not by the count.
            let gap = became["gap_ms"].as_u64();
            assert!(!is_restored || matches!(gap, Some(1..=6250)), "{run}");
            return became["code"].as_str().unwrap().to_owned();
        }
        assert!(Instant::now() < end, "{page:#}");
        thread::sleep(PAUSE);
    }
}

/// Stops the node in order, and gives what it has said.
pub fn stop(mut node: Node) -> Vec<String> {
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    mem::take(&mut node.log)
}

/// Each process is stopped right after a frame of the rule, and has five seconds until the next. Where the machine does not
/// name its boots nobody knows how long the rule was away, because the node does not trust the clock there.
#[tokio::test(flavor = "multi_thread")]
async fn a_rule_goes_on_when_the_next_process_is_back_in_time_and_starts_fresh_when_it_is_late() {
    let site = Site::new().await;
    let mut session = 1;
    let mut node = site.start();
    assert_eq!(until_the_rule_has_run(&node, session), "no_snapshot");

    let names_its_boots = cfg!(target_os = "linux");
    let mut goes_on = false;
    for _ in 0..if names_its_boots { TRIES } else { 1 } {
        stop(node);
        session += 1;
        node = site.start();
        goes_on = until_the_rule_has_run(&node, session) == RESTORED;
        if goes_on {
            break;
        }
    }
    assert_eq!(goes_on, names_its_boots);

    stop(node);
    let ended = Instant::now();
    while ended.elapsed() < AWAY {
        thread::sleep(PAUSE);
    }
    let node = site.start();
    let why = ["gap_unknown", "gap_too_long"][usize::from(names_its_boots)];
    assert_eq!(until_the_rule_has_run(&node, session + 1), why);
    stop(node);
}
