//! What a start stores of the rule that it runs, and what it does when the store does not take that or has it damaged.

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use kelva_base::digest::Digest;
use kelva_base::id::{BindingId, PointId};
use kelva_base::journal::NotAppended;
use kelva_base::store::{ChangeError, StoreError};
use kelva_bench_device::Point as Simulated;
use kelva_faults::recorder::Now;
use kelva_runtime::record::Refused;
use rusqlite::Connection;
use serde_json::{Value as Json, json};
use tokio::join;
use tokio::sync::{Notify, watch};
use tokio::time::{advance, sleep};

use super::building::{
    Building, Log, ON, Running, SECOND, fan, mode, move_store, on_each_line, status, until,
};
use super::counting::ask;
use super::order::STOP;
use super::recording::last;
use crate::node::{NotRecorded, Part, StartFailed, StepEnd};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// The lines of the log about what is damaged.
const DAMAGED_BINDING: &str = "ERROR the newest binding in the store cannot be read";
const DAMAGED_PROGRAM: &str = "ERROR what the store has of the fault rule's program cannot be read";

/// The line after which the start stores the records.
const RECORDER_RUNS: &str = "part=event recorder before=starting after=running";

/// How many programs, revisions and bindings the store has.
const COUNTS: &str = "SELECT concat_ws(' ', (SELECT count(*) FROM runtime_program), \
                      (SELECT count(*) FROM runtime_program_revision), (SELECT count(*) FROM runtime_binding))";

/// Each entry of a record: the start that has stored it, what it is, and for a binding whether the one before could not be
/// read.
const ENTRIES: &str = "SELECT concat_ws(' ', start, kind, body ->> 'previous_unreadable') \
                       FROM base_journal WHERE kind GLOB 'runtime.*.stored' ORDER BY sequence";

/// The id of the binding that was saved last.
const NEWEST: &str = "SELECT id FROM runtime_binding ORDER BY number DESC LIMIT 1";

/// Leaves nothing of the program, as in a store that never had it.
const NO_PROGRAM: &str = "DELETE FROM runtime_program_file; DELETE FROM runtime_program_engine; \
                          DELETE FROM runtime_program_revision; DELETE FROM runtime_program;";

/// Another first byte for what `column` holds, whichever it has.
fn altered(column: &str) -> String {
    format!(
        "{column} = CAST(CASE substr({column}, 1, 1) WHEN x'00' THEN x'01' ELSE x'00' END \
         || substr({column}, 2) AS BLOB)"
    )
}

/// Another program that keeps the store busy until this is dropped.
fn hold(store: &Path) -> Connection {
    let other = Connection::open(store).unwrap();
    other.busy_timeout(5 * SECOND).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    other
}

/// The answer of a rule that is parked because what the store has of its program cannot be read.
fn unreadable() -> Json {
    let why = json!({"code": "parked", "because": "program_unreadable", "engine_message": null});
    json!({"says": "not_evaluated", "reason": why, "out_of_service_input": false})
}

impl Building {
    fn counts(&self) -> String {
        ask(self, COUNTS).concat()
    }

    /// Does something to the store that no node does, while none runs.
    pub fn damage(&self, does: &str) {
        let store = Connection::open(self.store()).unwrap();
        store.pragma_update(None, "foreign_keys", false).unwrap();
        store
            .pragma_update(None, "ignore_check_constraints", true)
            .unwrap();
        store.execute_batch(does).unwrap();
    }

    /// Makes the first page of this table one that nobody can read, as a disk does that fails.
    pub fn break_table(&self, name: &str) {
        let store = Connection::open(self.store()).unwrap();
        let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
        store.query_row(checkpoint, [], |_| Ok(())).unwrap();
        let page =
            "SELECT (rootpage - 1) * page_size FROM sqlite_schema, pragma_page_size WHERE name = ?";
        let at: u32 = store.query_row(page, [name], |row| row.get(0)).unwrap();
        drop(store);
        let file = fs::File::options().write(true).open(self.store()).unwrap();
        file.write_all_at(&[0xFF; 64], at.into()).unwrap();
    }

    /// Runs a node until its rule has said something, and stops it. Gives what it said.
    async fn hear(&self) -> Json {
        let node = self.start("first").await;
        let says = node.says().await;
        assert!(node.node.stop().await.is_in_order());
        says
    }

    /// Starts a node and stops it.
    async fn run_once(&self) {
        let node = self.start("first").await;
        assert!(node.node.stop().await.is_in_order());
    }
}

impl Running {
    /// What the rule says in its first frame, or in the last one after that. The API is asked only when there is an answer:
    /// a request over a socket may have the paused clock run on, and enough of them meet a limit of the API that way.
    async fn says(&self) -> Json {
        for _ in 0..10 {
            let says = || matches!(self.node.health().rule.now, Now::Says { .. });
            until("the rule says something", says).await;
            let (status, events) = self.api.get("/api/v0/events").await;
            assert_eq!(status, 200, "{events}");
            let answer = &events["rules"][0]["now"]["answer"];
            // The clock is faster here than the rule can be, so it can have fallen silent again.
            if !answer.is_null() {
                return answer.clone();
            }
        }
        panic!("the rule falls silent each time that the API is asked");
    }

    /// The claim is as it was before the start, on the device and with command authority.
    async fn holds(&self, building: &Building, claim: &str) {
        let mut shown = Json::Null;
        for _ in 0..60 {
            shown = self.api.get(&format!("/api/v0/claims/{claim}")).await.1;
            if shown["state"]["is"] == "applied" {
                assert_eq!(building.slot(FAN).await, Some(ON));
                return;
            }
            // It asks the device first what the slot holds.
            sleep(SECOND).await;
        }
        panic!("{shown}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_first_start_stores_program_revision_and_binding_of_the_file_as_the_node_before_a_frame()
{
    let building = Building::new().await;
    building.hear().await;
    assert_eq!(building.counts(), "1 1 1");
    let entries = "SELECT kind FROM base_journal \
                   WHERE kind GLOB 'runtime.*.stored' OR kind = 'faults.rule.answered' ORDER BY sequence LIMIT 3";
    let expected = [
        "runtime.program.stored",
        "runtime.binding.stored",
        "faults.rule.answered",
    ];
    assert_eq!(ask(&building, entries), expected);
    let by = "SELECT DISTINCT concat_ws(' ', actor_kind, actor_name, \
              actor = (SELECT id FROM base_service WHERE code = 'node'), boot, start) \
              FROM base_journal WHERE kind GLOB 'runtime.*.stored'";
    assert_eq!(ask(&building, by), ["node_service Node 1 first 1"]);

    let configuration = building.configuration();
    let site = configuration.site();
    let file = Digest::of(building.file().as_bytes()).to_string();
    let key = site.rule().identity().key;
    let expected = [format!("{} {file} AHU-0039", site.equipment())];
    let binding = "SELECT concat_ws(' ', equipment, lower(hex(saved_by_file)), bundle_id) FROM runtime_binding \
                   JOIN runtime_program_revision USING (program_key) JOIN runtime_program ON runtime_program.id = program";
    assert_eq!(ask(&building, binding), expected);
    let stored = "SELECT lower(hex(program_key)) FROM runtime_program_revision";
    let digest = Digest::from_bytes(*key.as_bytes());
    assert_eq!(ask(&building, stored), [digest.to_string()]);
    let inputs = "SELECT concat_ws(' ', input, point, lower(hex(chosen_by_file))) FROM runtime_binding_input \
                  ORDER BY ordinal";
    let input = |name: &str, point: PointId| format!("{name} {point} {file}");
    let expected = [
        input("Fan_On_Off_Status__Supply_Fan", status()),
        input("Start_Stop_Command__Supply_Fan", fan()),
    ];
    assert_eq!(ask(&building, inputs), expected);
}

/// The log is written by the thread that starts the parts, so each line is a moment of the start.
#[tokio::test(start_paused = true)]
async fn the_records_are_stored_after_the_claims_from_before_are_taken_up_and_before_a_rule_runs() {
    let building = Building::new().await;
    let store = building.store();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sees = Arc::clone(&seen);
    let guard = on_each_line(move |line| {
        for part in ["command authority", "event recorder", "scan thread"] {
            if line.contains(&format!("part={part} before=starting after=running")) {
                let store = Connection::open(&store).unwrap();
                let counts: String = store.query_row(COUNTS, [], |row| row.get(0)).unwrap();
                sees.lock().unwrap().push((part, counts));
            }
        }
    });
    let node = building.start("first").await;
    drop(guard);
    assert!(node.node.stop().await.is_in_order());
    let none = "0 0 0".to_owned();
    let expected = [
        ("command authority", none.clone()),
        ("event recorder", none),
        ("scan thread", "1 1 1".to_owned()),
    ];
    assert_eq!(*seen.lock().unwrap(), expected);
}

/// The binding of before has the highest number that there is, so there can be no other. The store takes the program, and
/// gives it up with the binding. It does not answer at first, and meanwhile the clock passes an
/// instant of the rule. A frame would have an entry at the stop.
#[tokio::test(start_paused = true)]
async fn a_store_that_refuses_the_binding_refuses_the_start_and_leaves_no_record_no_frame_and_no_claim()
 {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.crash().await;
    assert_eq!(building.slot(FAN).await, Some(ON));
    let highest = i64::MAX;
    building.damage(&format!(
        "{NO_PROGRAM} UPDATE runtime_binding SET number = {highest}"
    ));

    let period = Duration::from_secs(building.configuration().site().rule().period().seconds());
    let (store, clock) = (building.store(), building.clock.clone());
    let guard = on_each_line(move |line| {
        if line.contains(RECORDER_RUNS) {
            let other = hold(&store);
            let clock = clock.clone();
            thread::spawn(move || {
                let mut passed = Duration::ZERO;
                while passed <= period {
                    // A thread that has a frame to run takes it.
                    thread::sleep(Duration::from_millis(50));
                    clock.advance(SECOND);
                    passed += SECOND;
                }
                thread::sleep(Duration::from_millis(50));
                other.execute_batch("ROLLBACK").unwrap();
            });
        }
    });
    let not_started = building.try_start("first").await.err().unwrap();
    drop(guard);
    let why = &not_started.why;
    let refused = NotRecorded::Change(ChangeError::NotStored(Refused::NoNumberLeft));
    assert!(
        matches!(why, StartFailed::NotRecorded(why) if *why == refused),
        "{why:?}"
    );
    let words = not_started.to_string();
    let says = "the store does not take what the fault rule runs with: not stored: the newest binding in the node store \
                has the highest number of all; a copy of the store from before helps, and the guide has the steps";
    assert!(words.starts_with(says), "{words}");

    // There is no state writer and no scan thread to stop, and the claim was released in order.
    let started = STOP
        .iter()
        .filter(|part| !matches!(part, Part::Api | Part::Scan | Part::StateWriter));
    let expected: Vec<_> = started.map(|part| (*part, StepEnd::InOrder)).collect();
    assert_eq!(not_started.stopped.steps, expected);
    // The recorder ran already, and nothing was found.
    assert_eq!(not_started.stopped.events, Some(Default::default()));
    assert_eq!(building.slot(FAN).await, None);
    let stopped = last(&building);
    let said = ["cause", "part", "claims_left"].map(|field| stopped[field].clone());
    assert_eq!(
        said,
        [json!("start_failed"), json!("scan_thread"), json!(0)]
    );
    assert_eq!(building.counts(), "0 0 1");
    let of_the_rule = "SELECT kind FROM base_journal \
                       WHERE start = 2 AND (kind GLOB 'runtime.*.stored' OR kind = 'faults.rule.answered')";
    assert_eq!(ask(&building, of_the_rule), [""; 0]);
    drop(not_started);

    building.damage("UPDATE runtime_binding SET number = 1");
    building.run_once().await;
    assert_eq!(building.counts(), "1 1 1");
}

/// A stop in the last moment before the change leaves the store as it is, so the start after it has everything to store.
#[tokio::test(start_paused = true)]
async fn a_stop_that_is_asked_for_before_the_records_are_stored_stores_none() {
    let building = Building::new().await;
    let (ask, asked) = watch::channel(false);
    let asks = ask.clone();
    let guard = on_each_line(move |line| {
        if line.contains(RECORDER_RUNS) {
            asks.send_replace(true);
        }
    });
    let node = building.start_with("first", building.connect(), ask, asked);
    let not_started = node.await.err().unwrap();
    drop(guard);
    assert!(matches!(not_started.why, StartFailed::Asked));
    drop(not_started);
    assert_eq!(building.counts(), "0 0 0");
    building.run_once().await;
    assert_eq!(building.counts(), "1 1 1");
}

/// Another program has the store. A recorder of fault events would wait for it, and a rule may not run on that alone.
#[tokio::test(start_paused = true)]
async fn a_store_that_another_program_keeps_busy_refuses_the_start_and_the_next_one_stores_it_all()
{
    let building = Building::new().await;
    let store = building.store();
    let holds = Mutex::new(None);
    let guard = on_each_line(move |line| {
        if line.contains(RECORDER_RUNS) {
            *holds.lock().unwrap() = Some(hold(&store));
        } else if line.contains("before=running") {
            // The start is given up, and the node stops its parts.
            holds.lock().unwrap().take();
        }
    });
    let not_started = building.try_start("first").await.err().unwrap();
    drop(guard);
    let words = not_started.to_string();
    let says = "the store does not take what the fault rule runs with: not stored: another connection keeps the node store \
                busy; see that the disk has room and that no other program uses the store, and start the node again";
    assert!(words.starts_with(says), "{words}");
    let steps = &not_started.stopped.steps;
    assert!(!steps.iter().any(|(part, _)| *part == Part::Scan));
    drop(not_started);
    assert_eq!(building.counts(), "0 0 0");
    building.run_once().await;
    assert_eq!(building.counts(), "1 1 1");
}

/// The start waits for the store beside the other parts and not in their place. The one who has the store lets go of it
/// only when the node has asked its device for something meanwhile. A start that kept the thread of all parts would wait
/// for as long as it waits for a store, and be refused.
#[tokio::test(start_paused = true)]
async fn the_other_parts_go_on_while_the_start_waits_for_the_store() {
    let building = Building::new().await;
    let (held, is_held) = (Arc::new(Mutex::new(None)), Arc::new(Notify::new()));
    let (store, holds, tells) = (building.store(), Arc::clone(&held), Arc::clone(&is_held));
    let guard = on_each_line(move |line| {
        if line.contains(RECORDER_RUNS) {
            *holds.lock().unwrap() = Some(hold(&store));
            tells.notify_one();
        }
    });
    let others = async {
        is_held.notified().await;
        let requests = || building.link.sent_by_node().len();
        let before = requests();
        // No clock goes on by itself while a thread waits for the disk. The device is read each five seconds.
        for _ in 0..160 {
            advance(SECOND / 20).await;
            if requests() > before {
                break;
            }
        }
        held.lock().unwrap().take();
        requests() - before
    };
    let (node, asked) = join!(building.try_start("first"), others);
    drop(guard);
    let node = node.unwrap();
    assert!(asked > 0, "nothing was asked of the device meanwhile");
    assert!(node.node.stop().await.is_in_order());
    assert_eq!(building.counts(), "1 1 1");
}

/// No start can store a binding there, and none after that. So the words say what helps, and the binding that cannot be
/// read is in the log all the same.
#[tokio::test(start_paused = true)]
async fn a_store_whose_bindings_are_broken_refuses_each_start_and_the_log_says_why_and_what_helps()
{
    for table in ["runtime_binding", "runtime_binding_input"] {
        let (building, node) = Building::with_node().await;
        node.turn_on_the_fan().await;
        node.crash().await;
        building.break_table(table);
        for _ in 0..2 {
            let log = Log::new();
            let not_started = building.try_start("first").await.err().unwrap();
            let words = not_started.to_string();
            let says = "the store does not take what the fault rule runs with: not stored: the node store: database \
                        disk image is malformed; a copy of the store from before helps, and the guide has the steps";
            assert!(words.starts_with(says), "{table}: {words}");
            let damaged = log.with(DAMAGED_BINDING);
            let [line] = &damaged[..] else {
                panic!("{table}: {damaged:?}");
            };
            let why = "error=the node store: database disk image is malformed";
            assert!(line.ends_with(why), "{table}: {line}");
            assert_eq!(log.with(DAMAGED_PROGRAM), [""; 0], "{table}");
            assert_eq!(building.slot(FAN).await, None, "{table}");
        }
    }
}

/// To start the node again helps only with what goes away by itself or by the hand of a person.
#[test]
fn a_refused_start_says_what_helps_against_its_cause() {
    let again = "; see that the disk has room and that no other program uses the store, and start the node again";
    let copy = "; a copy of the store from before helps, and the guide has the steps";
    let malformed = || StoreError::Sqlite("database disk image is malformed".to_owned());
    let refused = |why| NotRecorded::Change(ChangeError::NotStored(why));
    let journal = |why| refused(Refused::Journal(why));
    let rows = [
        (NotRecorded::Store(StoreError::Busy), again),
        (refused(Refused::Store(StoreError::Busy)), again),
        (refused(Refused::Store(StoreError::Full)), again),
        (journal(NotAppended::Store(StoreError::Full)), again),
        (
            NotRecorded::Change(ChangeError::NotKnown(StoreError::Full)),
            again,
        ),
        (NotRecorded::Store(malformed()), copy),
        (NotRecorded::Store(StoreError::Gone), copy),
        (refused(Refused::Store(malformed())), copy),
        (journal(NotAppended::Store(malformed())), copy),
        (journal(NotAppended::LastIsDamaged), copy),
        (refused(Refused::NoNumberLeft), copy),
        (
            NotRecorded::Change(ChangeError::NotKnown(malformed())),
            copy,
        ),
        // Nothing in the store is the cause of these.
        (NotRecorded::NoId, ""),
        (NotRecorded::NoRule("AHU-0039".to_owned()), ""),
    ];
    for (why, helps) in rows {
        let words = StartFailed::NotRecorded(why.clone()).to_string();
        let help = words.find(';').map_or("", |at| &words[at..]);
        assert_eq!(help, helps, "{why:?}");
    }
}

/// The binding could still be read from the file that is open, and nothing can be stored there any more.
#[tokio::test(start_paused = true)]
async fn a_store_that_is_gone_refuses_the_start_and_the_next_one_goes_on_with_it() {
    let building = Building::new().await;
    building.run_once().await;
    let (from, to) = (building.store(), building.store().with_file_name("away"));
    let guard = on_each_line(move |line| {
        if line.contains(RECORDER_RUNS) {
            move_store(&from, &to);
        }
    });
    let not_started = building.try_start("first").await.err().unwrap();
    drop(guard);
    let why = &not_started.why;
    let is_gone = matches!(
        why,
        StartFailed::NotRecorded(NotRecorded::Store(StoreError::Gone))
    );
    assert!(is_gone, "{why:?}");
    let steps = &not_started.stopped.steps;
    assert!(!steps.iter().any(|(part, _)| *part == Part::Scan));
    drop(not_started);
    building.bring_store_back();
    building.run_once().await;
    assert_eq!(building.counts(), "1 1 1");
}

/// The digest of the file is another one after an edit, and the file is the author of the binding all the same.
#[tokio::test(start_paused = true)]
async fn a_start_with_the_same_file_or_with_an_edit_that_is_not_about_the_rule_adds_nothing() {
    let mut building = Building::new().await;
    building.run_once().await;
    let first = "1 runtime.program.stored,1 runtime.binding.stored 0";
    let address = "address = \"127.0.0.1:8080\"";
    let more = format!("{address}\ncommands_per_minute = 7");
    for (old, new) in [(address, address), (address, &more)] {
        building.edits = vec![(old.to_owned(), new.to_owned())];
        let log = Log::new();
        building.run_once().await;
        assert_eq!(building.counts(), "1 1 1", "{new}");
        assert_eq!(ask(&building, ENTRIES).join(","), first, "{new}");
        assert_eq!(log.with("binding"), [""; 0], "{new}");
    }
}

/// It goes from each file to the next, and the second one is the first file again.
#[tokio::test(start_paused = true)]
async fn another_point_or_reason_or_flag_setting_gives_one_new_binding_and_so_does_the_old_file() {
    let mut building = Building::new().await;
    building.run_once().await;
    let point = format!("point = \"{}\"", status());
    let edits = |pairs: &[(&str, &str)]| {
        let edits = pairs
            .iter()
            .map(|(old, new)| ((*old).to_owned(), (*new).to_owned()));
        edits.collect::<Vec<_>>()
    };
    let with = |more: &str| edits(&[(&point, &format!("{point}\n{more}"))]);
    let passes = |reason: &str| {
        with(&format!(
            "device_fault = \"pass\"\ndevice_fault_reason = \"{reason}\""
        ))
    };
    let another_point = [
        (
            format!("\nid = \"{}\"", status()),
            format!("\nid = \"{}\"", mode(1)),
        ),
        (point.clone(), format!("point = \"{}\"", mode(1))),
    ];
    let files = [
        ("another point", another_point.to_vec()),
        ("the old file", Vec::new()),
        ("a fault passes", passes("The sensor is old")),
        ("another reason", passes("The sensor is new")),
        ("out of service holds", with("out_of_service = \"hold\"")),
    ];
    let mut ids = ask(&building, NEWEST);
    for (before, (which, edits)) in (1..).zip(files) {
        building.edits = edits;
        // The second start with it adds nothing.
        for _ in 0..2 {
            let log = Log::new();
            building.run_once().await;
            let count = before + 1;
            assert_eq!(building.counts(), format!("1 1 {count}"), "{which}");
            let entries = ask(&building, ENTRIES);
            assert_eq!(entries.len(), 1 + count, "{which}");
            let start = 2 * before;
            assert_eq!(
                entries[count],
                format!("{start} runtime.binding.stored 0"),
                "{which}"
            );
            let newest = ask(&building, NEWEST).remove(0);
            let is_new = !ids.contains(&newest);
            let line =
                format!("INFO the store has a new binding of the fault rule binding={newest}");
            let expected = if is_new { vec![line] } else { Vec::new() };
            assert_eq!(log.with("binding"), expected, "{which}");
            ids.push(newest);
        }
    }
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 6);
}

#[tokio::test(start_paused = true)]
async fn a_damaged_binding_is_named_and_replaced_once_and_its_rule_runs() {
    let a_byte = format!("UPDATE runtime_binding SET {}", altered("digest"));
    let rows = [
        ("a byte of the binding", &a_byte[..], "2"),
        (
            "a byte of an input",
            "UPDATE runtime_binding_input SET input = 'G' || substr(input, 2) WHERE ordinal = 1",
            "2",
        ),
        (
            "an input is gone",
            "DELETE FROM runtime_binding_input WHERE ordinal = 2",
            "2",
        ),
        (
            "all of it is gone",
            "DELETE FROM runtime_binding_input; DELETE FROM runtime_binding",
            "1",
        ),
    ];
    for (which, does, bindings) in rows {
        let building = Building::new().await;
        building.run_once().await;
        building.damage(does);
        let log = Log::new();
        let says = building.hear().await;
        assert_ne!(says, unreadable(), "{which}");
        let counts = format!("1 1 {bindings}");
        assert_eq!(building.counts(), counts, "{which}");
        let entries = ask(&building, ENTRIES);
        assert_eq!(entries[2..], ["2 runtime.binding.stored 1"], "{which}");
        let newest: BindingId = ask(&building, NEWEST)[0].parse().unwrap();
        let lines = log.with("binding");
        let [line] = &lines[..] else {
            panic!("{which}: {lines:?}");
        };
        let is_named = line.starts_with(DAMAGED_BINDING)
            && line.contains("error=the ")
            && line.ends_with(&format!(" saved_instead={newest}"));
        assert!(is_named, "{which}: {line}");

        building.run_once().await;
        assert_eq!(building.counts(), counts, "{which}");
        assert_eq!(ask(&building, ENTRIES), entries, "{which}");
        assert_eq!(log.with("binding"), lines, "{which}");
    }
}

/// The value stays on the equipment, and whoever looks after the building can still command it. The copy is from the stop
/// before the damage.
#[tokio::test(start_paused = true)]
async fn a_damaged_program_parks_its_rule_until_the_copy_from_before_is_back_and_the_claims_go_on()
{
    let a_byte = format!("UPDATE runtime_program_revision SET {}", altered("cxf"));
    let rows = [
        ("a byte of the source", &a_byte[..], "the program revision "),
        (
            "the program is gone",
            "DELETE FROM runtime_program",
            "is gone from the node store",
        ),
    ];
    for (which, does, named) in rows {
        let building = Building::new().await;
        building.run_once().await;
        let copy = building.store().with_file_name("copy");
        fs::copy(building.store(), &copy).unwrap();
        let node = building.start("first").await;
        let claim = node.turn_on_the_fan().await;
        node.crash().await;
        building.damage(does);
        let entries = ask(&building, ENTRIES);
        let counts = building.counts();

        let log = Log::new();
        let mut node = building.start("first").await;
        node.holds(&building, &claim).await;
        assert_eq!(node.says().await, unreadable(), "{which}");
        node.run_for(60).await;
        assert_eq!(node.says().await, unreadable(), "{which}");
        node.holds(&building, &claim).await;
        node.set(21.0).await;
        let lines = log.with(DAMAGED_PROGRAM);
        assert!(
            lines.len() == 1 && lines[0].contains(named),
            "{which}: {lines:?}"
        );
        let parked = "ERROR a fault rule is parked until the node starts again rule=\"AHU-0039\" run=1 \
                      why=what the store has of its program cannot be read";
        assert_eq!(log.with("is parked"), [parked], "{which}");
        assert!(node.node.stop().await.is_in_order(), "{which}");
        assert_eq!(building.slot(FAN).await, None);

        assert_eq!(building.hear().await, unreadable(), "{which}");
        assert_eq!(building.counts(), counts, "{which}");
        assert_eq!(ask(&building, ENTRIES), entries, "{which}");
        let answers = "SELECT DISTINCT body ->> 'not_running' FROM base_journal \
                       WHERE kind = 'faults.rule.answered' AND start > 2";
        assert_eq!(ask(&building, answers), ["program_unreadable"], "{which}");

        fs::copy(&copy, building.store()).unwrap();
        assert_ne!(building.hear().await, unreadable(), "{which}");
        assert_eq!(building.counts(), "1 1 1", "{which}");
    }
}

/// What this start reads beside the revision parks it too, and so does any program that cannot be read while the bundle of
/// the rule has none. A revision that is gone names nothing wrong: its bytes are there again after the start.
#[tokio::test(start_paused = true)]
async fn what_belongs_to_the_program_parks_its_rule_when_it_is_damaged_and_a_lost_revision_does_not()
 {
    let alter = |kind: &str| {
        let content = altered("content");
        format!("UPDATE runtime_program_file SET {content} WHERE kind = '{kind}'")
    };
    let engine = "UPDATE runtime_program_engine SET content_id = 'X' || substr(content_id, 2)";
    let without_the_revision = format!(
        "{NO_PROGRAM} INSERT INTO runtime_program VALUES ('x', 'fault_rule', 'x', 'x', x'00')"
    );
    let rows = [
        (engine.to_owned(), true),
        (alter("card"), true),
        (alter("vectors"), true),
        (without_the_revision, true),
        ("DELETE FROM runtime_program_revision".to_owned(), false),
    ];
    for (does, is_parked) in rows {
        let building = Building::new().await;
        building.run_once().await;
        building.damage(&does);
        let counts = building.counts();
        let log = Log::new();
        assert_eq!(building.hear().await == unreadable(), is_parked, "{does}");
        assert_eq!(
            log.with(DAMAGED_PROGRAM).len(),
            usize::from(is_parked),
            "{does}"
        );
        let more = &ask(&building, ENTRIES)[2..];
        if is_parked {
            assert_eq!(building.counts(), counts, "{does}");
            assert_eq!(more, [""; 0], "{does}");
        } else {
            assert_eq!(building.counts(), "1 1 1", "{does}");
            assert_eq!(more, ["2 runtime.program.stored"], "{does}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn with_a_damaged_binding_and_a_damaged_program_both_are_named_and_no_binding_is_saved() {
    let building = Building::new().await;
    building.run_once().await;
    building.damage(&format!(
        "UPDATE runtime_program_revision SET {}; UPDATE runtime_binding SET {}",
        altered("cxf"),
        altered("digest")
    ));
    for _ in 0..2 {
        let log = Log::new();
        assert_eq!(building.hear().await, unreadable());
        let (binding, program) = (log.with(DAMAGED_BINDING), log.with(DAMAGED_PROGRAM));
        assert_eq!((binding.len(), program.len()), (1, 1));
        assert!(!binding[0].contains("saved_instead"), "{binding:?}");
        assert_eq!(building.counts(), "1 1 1");
        assert_eq!(ask(&building, ENTRIES).len(), 2);
    }
}
