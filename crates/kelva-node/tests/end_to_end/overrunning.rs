//! What becomes of the frames that a scan thread has lost when the node is killed, or its disk is full, before the
//! journal has them. The scan thread is held up where it marks its heartbeat ([`FROM_OUTSIDE`]), and the test says when.

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use kelva_base::supervision::faults::FROM_OUTSIDE;
use rusqlite::Connection;
use rustix::process::Signal;

use crate::recording::{NEVER, NO_LONGER, ask, journal, kill};
use crate::site::{LONG, Node, PAUSE, Site};

/// The heartbeat of the scan thread, by the order in which the node makes them.
const SCAN: u8 = 6;

const FELL_BEHIND: &str =
    "WARN a scan thread fell behind thread=\"kelva-scan-0\" run=\"ended\" frames=1 ";
const MISSED: &str = "the journal misses the overruns of a scan thread";

/// The entries of the overruns: what each says of its runs.
const OVERRUNS: &str = "SELECT concat_ws(' ', body ->> 'run', body ->> 'runs', body ->> 'frames') FROM base_journal \
                        WHERE kind = 'runtime.scan.overran' ORDER BY sequence";

const STARTED: &str = r#"1 node.process.started {"ended":"first_start"}"#;
const WITHOUT_NOTICE: &str = r#"2 node.process.started {"ended":"without_notice"}"#;

async fn site() -> Site {
    let mut site = Site::new().await;
    let file = site.folder.join("hold");
    site.fault = Some(format!("{SCAN} hold {}", file.display()));
    site
}

/// Has the scan thread take the fault, or go on.
fn mark(site: &Site) {
    let file = site.folder.join("hold");
    fs::write(&file, "").unwrap();
    until("the scan thread takes it", || !file.exists());
}

fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < LONG, "{what}");
        thread::sleep(PAUSE);
    }
}

/// Waits for the next frame of the rule, and gives when it was. There is one every five seconds.
fn a_frame(node: &Node) -> Instant {
    let read_at = || node.get("/api/v0/events").1["rules"][0]["now"]["read_at"].clone();
    let last = read_at();
    until("a frame", || read_at() != last);
    Instant::now()
}

/// Holds up the scan thread over the two frames after this one, so that it loses the first of them. Gives when the second
/// was due. The thread may be silent for ten seconds.
fn lose_a_frame(site: &Site, node: &mut Node, frame: Instant) -> Instant {
    let wait = |until: u64| {
        let until = frame + Duration::from_millis(until);
        thread::sleep(until.saturating_duration_since(Instant::now()));
    };
    // The test may have seen the frame two seconds late, and the rest holds all the same.
    wait(2500);
    mark(site);
    wait(10_300);
    mark(site);
    node.until_line(FELL_BEHIND);
    frame + Duration::from_secs(10)
}

/// The second run comes within the minute of the first entry, and only the log has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_takes_the_overruns_that_wait_for_their_minute_and_no_entry() {
    let site = site().await;
    let mut node = site.start();
    let frame = a_frame(&node);
    let frame = lose_a_frame(&site, &mut node, frame);
    until("the entry is stored", || ask(&site, OVERRUNS).len() == 1);
    lose_a_frame(&site, &mut node, frame);
    // The supervisor has looked by then.
    thread::sleep(Duration::from_secs(2));
    kill(&mut node);
    assert_eq!(node.lines_with(FELL_BEHIND).len(), 2, "{:#?}", node.log);
    let mut next = site.launch();
    next.until_line("this start has its number");
    assert_eq!(ask(&site, OVERRUNS), ["ended 1 1"]);
    let entries = [STARTED, "1 runtime.scan.overran", WITHOUT_NOTICE];
    assert_eq!(journal(&site), entries);
}

/// The disk does not answer. The rule goes on meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_in_the_middle_of_an_entry_leaves_nothing_of_it_and_no_frame_waited_for_it() {
    let site = site().await;
    let mut node = site.start();
    let other = Connection::open(site.store()).unwrap();
    other.busy_timeout(LONG).unwrap();
    // The recorder would be parked for its second event, and nobody would say what the rule does.
    let of_an_overrun = "ON base_journal WHEN new.kind = 'runtime.scan.overran'";
    let never = NEVER.replace("ON base_journal", of_an_overrun);
    other.execute_batch(&never).unwrap();
    other.busy_timeout(Duration::ZERO).unwrap();
    let is_free = || other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").is_ok();
    let frame = a_frame(&node);
    lose_a_frame(&site, &mut node, frame);
    until("the entry is being written", || !is_free());
    a_frame(&node);
    assert!(!is_free());
    kill(&mut node);
    assert_eq!(node.lines_with(FELL_BEHIND).len(), 1, "{:#?}", node.log);
    assert_eq!(node.lines_with(MISSED), Vec::<&str>::new());
    other.execute_batch(NO_LONGER).unwrap();
    assert_eq!(journal(&site), [STARTED]);
    let mut next = site.launch();
    next.until_line("this start has its number");
    assert_eq!(journal(&site), [STARTED, WITHOUT_NOTICE]);
}

/// The log of the store is longer than any file of the node may grow, and the test has it open, so that nobody empties
/// it. The stop finds the disk as full.
#[tokio::test(flavor = "multi_thread")]
async fn on_a_full_disk_the_log_has_the_overruns_that_the_journal_misses_and_the_frames_go_on() {
    let site = site().await;
    let mut command = site.command_on_a_full_disk(4096);
    command.envs(site.fault.iter().map(|fault| (FROM_OUTSIDE, fault)));
    let mut node = site.start_by(command);
    let open = Connection::open(site.store()).unwrap();
    open.busy_timeout(LONG).unwrap();
    open.execute_batch(
        "PRAGMA wal_autocheckpoint = 0;
         CREATE TABLE long (words TEXT);
         INSERT INTO long VALUES (hex(randomblob(4000000)));
         DROP TABLE long;",
    )
    .unwrap();
    let frame = a_frame(&node);
    let frame = lose_a_frame(&site, &mut node, frame);
    let missed = node.until_line(MISSED);
    assert!(missed.contains("runs=1 frames=1 error="), "{missed}");
    lose_a_frame(&site, &mut node, frame);
    node.signal(Signal::TERM);
    let end = node.end_within(LONG);
    let left = "INFO the last overruns of a scan thread have no entry in the journal thread=\"kelva-scan-0\" runs=2 frames=2";
    assert_eq!(node.lines_with(left).len(), 1, "{:#?}", node.log);
    assert_eq!(node.lines_with(MISSED).len(), 1, "{:#?}", node.log);
    assert_eq!(end, Some(1), "{:#?}", node.log);
    drop(open);
    assert_eq!(journal(&site), [STARTED]);
}
