//! What the journal has when a node is killed, and when its store never answers.

use std::thread;
use std::time::{Duration, Instant};

use kelva_base::time_zone::{SystemZones, ZoneName, choose};
use rusqlite::Connection;
use rustix::process::Signal;

use crate::made_up_zones::{LATER, MadeUpZones};
use crate::site::{LONG, Node, PAUSE, Site};

/// Makes the next entry of the journal one that is never written, as a disk does that never answers. The connection
/// that writes it keeps the store to itself meanwhile. An event of the recorder is given up after two seconds, and is the
/// recorder's own doing, because this computes.
pub const NEVER: &str = "\
CREATE VIEW endless AS WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n;
CREATE TRIGGER never BEFORE INSERT ON base_journal BEGIN SELECT count(*) FROM endless; END;";

pub const NO_LONGER: &str = "DROP TRIGGER never; DROP VIEW endless";

/// How often a start is tried that has to be at one place at a certain moment.
const TRIES: u32 = 6;

pub fn ask(site: &Site, question: &str) -> Vec<String> {
    let store = Connection::open(site.store()).unwrap();
    let mut question = store.prepare(question).unwrap();
    let answers = question.query_map([], |row| row.get(0)).unwrap();
    answers.map(Result::unwrap).collect()
}

/// Each entry: the start in which it was, what it is, and how the run before ended or why this one does. Those of the fault
/// rules are not among them, because their events come at any time, and those of the clock are not, because they hang on the machine that runs
/// the test. What the node runs by has entries of its own, [`RECORDS`].
pub fn journal(site: &Site) -> Vec<String> {
    let entries = "SELECT concat_ws(' ', start, kind, body ->> 'run_before', body ->> 'cause') \
                   FROM base_journal \
                   WHERE kind NOT GLOB 'faults.*' AND kind NOT GLOB 'node.clock.*' \
                   AND kind NOT GLOB 'runtime.*.stored' AND kind NOT GLOB 'model.*' \
                   AND kind NOT IN ('node.zone_data.changed', 'node.file_authority.changed') \
                   ORDER BY sequence";
    ask(site, entries)
}

/// The entries of the zone data, of the site revisions, of what the file alone decides and of what a rule runs with, and the
/// start in which each was.
const RECORDS: &str = "SELECT concat_ws(' ', start, kind) FROM base_journal \
                       WHERE kind GLOB 'runtime.*.stored' OR kind GLOB 'model.*' \
                       OR kind IN ('node.zone_data.changed', 'node.file_authority.changed') \
                       ORDER BY sequence";

/// The recorder waits for the store meanwhile, and may do so for longer than a part without which the node cannot go on.
#[tokio::test(flavor = "multi_thread")]
async fn a_store_that_is_held_for_fifteen_seconds_is_told_and_no_part_counts_as_hanging() {
    let site = Site::new().await;
    let mut node = site.launch();
    // Before the first frame of the rule, whose event waits then.
    node.until_line("the node runs");
    let other = Connection::open(site.store()).unwrap();
    other.busy_timeout(LONG).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    thread::sleep(Duration::from_secs(15));
    other.execute_batch("ROLLBACK").unwrap();
    node.until_line("a program outside of the node held the store for long");
    node.until_line("a fault event is stored");
    let changes = node.lines_with("a part has changed");
    assert!(
        changes
            .iter()
            .all(|line| line.contains("cause=\"started\"")),
        "{changes:?}"
    );
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
}

/// Starts a node that is killed as soon as it is counted.
fn start_and_kill(site: &Site) {
    let mut node = site.launch();
    node.until_line("this start has its number");
    kill(&mut node);
}

pub fn kill(node: &mut Node) {
    node.signal(Signal::KILL);
    assert_eq!(node.end_within(LONG), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_after_a_stop_names_it_and_one_after_a_kill_says_that_there_was_no_notice() {
    let site = Site::new().await;
    let mut node = site.start();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
    start_and_kill(&site);
    start_and_kill(&site);
    // Its number hangs on the machine too: the clock has one entry more before it when it is synchronised.
    let stop =
        "SELECT CAST(sequence AS TEXT) FROM base_journal WHERE kind = 'node.process.stopped'";
    let [stop] = &ask(&site, stop)[..] else {
        panic!("one start was stopped")
    };
    let after_it = format!(r#"2 node.process.started {{"ended":"stopped","entry":{stop}}}"#);
    let expected = [
        r#"1 node.process.started {"ended":"first_start"}"#,
        "1 node.process.stopped asked",
        &after_it,
        r#"3 node.process.started {"ended":"without_notice"}"#,
    ];
    assert_eq!(journal(&site), expected);
    let of_the_first = [
        "1 node.zone_data.changed",
        "1 model.draft.opened",
        "1 model.revision.published",
        "1 node.file_authority.changed",
        "1 runtime.program.stored",
        "1 runtime.binding.stored",
    ];
    assert_eq!(ask(&site, RECORDS), of_the_first);
    // The three of them were by one and the same service.
    let by = "SELECT DISTINCT actor FROM base_journal WHERE kind GLOB 'node.*'";
    assert_eq!(
        ask(&site, by),
        ask(&site, "SELECT id FROM base_service WHERE code = 'node'")
    );
}

/// The site revision is stored then, and nothing runs by it yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_right_after_the_file_is_published_is_finished_by_a_start_that_publishes_nothing() {
    let site = Site::new().await;
    let mut node = site.launch();
    node.until_line("the node file has changed the site");
    kill(&mut node);
    let mut node = site.launch();
    node.until_line("the node runs");
    let of_the_file = "this site revision is in force revision=1 published_by=\"the node file\"";
    assert_eq!(node.lines_with(of_the_file).len(), 1, "{:#?}", node.log);
    let changed = node.lines_with("the node file has changed the site");
    assert_eq!(changed, [""; 0]);
    kill(&mut node);
    assert_eq!(revisions_and_open_drafts(&site), ["1 0"]);
}

/// How many site revisions the store has, and how many drafts that nobody has closed.
pub fn revisions_and_open_drafts(site: &Site) -> Vec<String> {
    let counts = "SELECT concat_ws(' ', (SELECT count(*) FROM model_revision), \
                  (SELECT count(*) FROM model_draft WHERE state = 'open'))";
    ask(site, counts)
}

/// Waits until the rule has been clear for a frame more than its last event says.
fn until_it_goes_on_being_clear(node: &Node) {
    let end = Instant::now() + 2 * LONG;
    loop {
        let (_, page) = node.get("/api/v0/events?limit=100");
        let last = page["events"].as_array().and_then(|it| it.last());
        if let Some(event) = last
            && event["answer"]["says"] == "clear"
            && page["rules"][0]["last_evaluated_at"] != event["read_at"]
        {
            return;
        }
        assert!(Instant::now() < end, "{page:#}");
        thread::sleep(PAUSE);
    }
}

/// Two nodes at the same time, because the rule needs half a minute until it is clear.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_knows_the_last_answer_of_a_rule_exactly_after_a_stop_and_from_its_last_event_after_a_kill()
 {
    let sites = [Site::new().await, Site::new().await];
    let nodes = sites.each_ref().map(Site::start);
    for ((site, mut node), is_killed) in sites.iter().zip(nodes).zip([false, true]) {
        until_it_goes_on_being_clear(&node);
        if is_killed {
            kill(&mut node);
        } else {
            node.signal(Signal::TERM);
            assert_eq!(node.end_within(LONG), Some(0), "{:#?}", node.log);
        }
        let mut node = site.launch();
        node.until_line("a fault event is stored");
        kill(&mut node);
        let last_answer = |of: &str| {
            let entries = format!(
                "SELECT body ->> 'last_evaluated_utc_us' || '' FROM base_journal WHERE kind = 'faults.rule.{of}"
            );
            ask(site, &entries)
        };
        let event = last_answer("answered' AND start = 1 ORDER BY sequence DESC LIMIT 1");
        let stop = last_answer("stopped'");
        let next = last_answer("answered' AND start = 2 ORDER BY sequence LIMIT 1");
        assert_eq!((event.len(), stop.len()), (1, usize::from(!is_killed)));
        assert_eq!(next, if is_killed { &event } else { &stop }[..]);
        // Both have as many digits.
        assert!(
            stop.iter().all(|stop| *stop > event[0]),
            "{event:?} {stop:?}"
        );
    }
}

/// Whoever starts a node can have `TZ` and `TZDIR` set for a program of their own. The reason in the entry tells a node that
/// never looks at the installed files from one that found others in use, but not on a machine that has none.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_uses_the_zone_data_that_is_installed_whatever_its_environment_says() {
    let site = Site::new().await;
    let zones = ["Etc/UTC", "Asia/Tokyo"];
    let copy = MadeUpZones::at(site.folder.join("zones"), LATER, &zones);
    let mut command = site.command();
    command.env("TZ", "Asia/Tokyo").env("TZDIR", &copy.0);
    let mut node = site.start_by(command);
    kill(&mut node);
    let expected = choose(&ZoneName::utc(), &SystemZones::installed()).unwrap();
    let data = expected.data();
    let (source, reason) = (data.source().code(), data.reason().code());
    let entries = "SELECT concat_ws(' ', body ->> 'zone', body ->> 'source', body ->> 'release', body ->> 'reason') \
                   FROM base_journal WHERE kind = 'node.zone_data.changed'";
    let expected = format!("Etc/UTC {source} {} {reason}", data.release());
    assert_eq!(ask(&site, entries), [expected]);
}

/// Another program has the store while the node compares its tables, and lets go of it when the node waits to write. In
/// what it leaves there the entry of the start is never done, so the node is killed after its number and before that.
#[tokio::test(flavor = "multi_thread")]
async fn a_kill_between_the_number_of_a_start_and_its_entry_leaves_neither() {
    let site = Site::new().await;
    start_and_kill(&site);
    let other = Connection::open(site.store()).unwrap();
    other.busy_timeout(Duration::ZERO).unwrap();
    let is_free = || other.execute_batch("BEGIN IMMEDIATE; ROLLBACK").is_ok();
    let at_its_entry = (1..=TRIES).find_map(|number| {
        let holds = format!("BEGIN IMMEDIATE; {NEVER}");
        other.execute_batch(&holds).unwrap();
        let mut node = site.launch();
        node.until_line("the node starts");
        // The node waits for five seconds.
        thread::sleep(number * Duration::from_millis(500));
        other.execute_batch("COMMIT").unwrap();
        while is_free() {
            if node.has_ended() {
                // It was not as far yet, and has found what is not its own in the store.
                other.execute_batch(NO_LONGER).unwrap();
                return None;
            }
            thread::sleep(PAUSE);
        }
        Some(node)
    });
    let mut node = at_its_entry.unwrap();
    // The number takes some microseconds.
    thread::sleep(Duration::from_millis(200));
    assert!(!is_free() && !node.has_ended(), "{:#?}", node.log);
    kill(&mut node);
    other.execute_batch(NO_LONGER).unwrap();
    assert!(node.lines_with("this start has its number").is_empty());
    let counted = "SELECT CAST(start AS TEXT) FROM base_start";
    assert_eq!(ask(&site, counted), ["1"]);
    let first = r#"1 node.process.started {"ended":"first_start"}"#;
    assert_eq!(journal(&site), [first]);

    start_and_kill(&site);
    let second = r#"2 node.process.started {"ended":"without_notice"}"#;
    assert_eq!(journal(&site), [first, second]);
}

/// The last entry has ten seconds, and the process ends without it.
#[tokio::test(flavor = "multi_thread")]
async fn a_store_that_never_answers_does_not_keep_a_node_from_its_end() {
    let site = Site::new().await;
    let mut node = site.start();
    let other = Connection::open(site.store()).unwrap();
    other.busy_timeout(LONG).unwrap();
    other.execute_batch(NEVER).unwrap();
    drop(other);
    let began = Instant::now();
    node.signal(Signal::TERM);
    assert_eq!(node.end_within(LONG), Some(1), "{:#?}", node.log);
    let took = began.elapsed().as_secs();
    assert!((10..20).contains(&took), "{took} s");
    let given_up = "ERROR it did not stop in time, and is given up part=";
    assert_eq!(node.lines_with(given_up).len(), 1, "{:#?}", node.log);
    let journal_is = format!("{given_up}journal");
    assert_eq!(node.lines_with(&journal_is).len(), 1, "{:#?}", node.log);
    let last = node.log.last().unwrap();
    let words = "ERROR the node has stopped, and not as it should was_asked=true parts_in_order=false \
                 claims_left=0 unrecorded=0";
    assert!(last.ends_with(words), "{last}");

    let other = Connection::open(site.store()).unwrap();
    other.execute_batch(NO_LONGER).unwrap();
    drop(other);
    start_and_kill(&site);
    let last = journal(&site).pop().unwrap();
    assert_eq!(last, r#"2 node.process.started {"ended":"without_notice"}"#);
}
