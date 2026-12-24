//! What the journal has of the starts and the stops of the node.

use std::future::pending;
use std::num::NonZeroUsize;
use std::time::UNIX_EPOCH;

use kelva_base::journal::{PageEnd, Reader};
use kelva_base::supervision::Fence;
use kelva_runtime::rule::engine_version;
use serde_json::{Value as Json, json};
use tokio::sync::{oneshot, watch};

use super::building::{Building, Log, SECOND, on_each_line};
use super::counting::{after, ask};
use crate::node::parts::{Api, Task};
use crate::node::{Part, StartFailed, StepEnd};

/// The body of the last entry, which is that of a stop.
pub fn last(building: &Building) -> Json {
    let last = ask(
        building,
        "SELECT body FROM base_journal WHERE kind = 'node.process.stopped' \
         AND sequence = (SELECT max(sequence) FROM base_journal)",
    );
    serde_json::from_str(&last[0]).unwrap()
}

/// The bodies of the changes of the parts that have an entry.
pub fn changes(building: &Building) -> Vec<Json> {
    let bodies = "SELECT body FROM base_journal WHERE kind = 'node.part.changed' ORDER BY sequence";
    let bodies = ask(building, bodies).into_iter();
    bodies
        .map(|body| serde_json::from_str(&body).unwrap())
        .collect()
}

/// How many claims the last entry has as left on the equipment, and how many ends as not stored.
pub fn counts(building: &Building) -> [Json; 2] {
    let last = last(building);
    ["claims_left", "ends_not_stored"].map(|count| last[count].clone())
}

/// The start and the kind of the last two entries, the newest first.
fn last_two(building: &Building) -> Vec<String> {
    let last = "SELECT concat_ws(' ', start, kind) FROM base_journal WHERE kind GLOB 'node.*' \
                ORDER BY sequence DESC LIMIT 2";
    ask(building, last)
}

const OF_THE_SECOND_START: [&str; 2] = ["2 node.process.stopped", "2 node.process.started"];

/// What each entry of a start says of the run before it.
pub fn runs_before(building: &Building) -> Vec<Json> {
    let bodies =
        "SELECT body FROM base_journal WHERE kind = 'node.process.started' ORDER BY sequence";
    let bodies = ask(building, bodies).into_iter();
    bodies
        .map(|body| serde_json::from_str::<Json>(&body).unwrap()["run_before"].clone())
        .collect()
}

/// Each entry with every one of its fields, in the text that is hashed. The clock of the node goes on so fast here that its
/// scan thread can lose a frame, and that has an entry as well. So has the first look at the clock.
#[tokio::test(start_paused = true)]
async fn a_start_and_its_stop_are_two_entries_of_the_node_itself() {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let bodies = ask(
        &building,
        "SELECT body FROM base_journal WHERE kind GLOB 'node.process.*' ORDER BY sequence",
    );
    let (node, engine) = (env!("CARGO_PKG_VERSION"), engine_version());
    let started = format!(
        r#"{{"node_version":"{node}","engine_version":"{engine}","run_before":{{"ended":"first_start"}}}}"#
    );
    let stopped = r#"{"cause":"asked","part":null,"given_up":{"api":false,"scan_thread":false,"event_recorder":false,"command_authority":false,"driver":false,"collection":false,"loader":false,"state_writer":false},"claims_left":0,"ends_not_stored":0}"#;
    assert_eq!(bodies, [&*started, stopped]);

    let others = "SELECT concat_ws(' ', kind, start, boot, actor_kind, actor_name, actor_known, subject_kind) \
                  FROM base_journal WHERE actor = subject AND actor = (SELECT id FROM base_service WHERE code = 'node') \
                  AND outcome IS NULL AND kind GLOB 'node.process.*' ORDER BY sequence";
    let expected = [
        "node.process.started 1 first node_service Node own node_service",
        "node.process.stopped 1 first node_service Node own node_service",
    ];
    assert_eq!(ask(&building, others), expected);
}

/// A table is altered when the log has a line of the start, so the next part that opens it refuses it. Nobody knows
/// of the claims until the ledger is open.
#[tokio::test(start_paused = true)]
async fn a_start_that_fails_after_it_was_counted_says_at_which_part_and_what_it_knows_of_the_claims()
 {
    for (when, table, part, claims) in [
        (
            "this start has its number",
            "faults_newest_event",
            "event_recorder",
            json!("not_known"),
        ),
        (
            "part=driver before=starting after=running",
            "points_claim",
            "command_authority",
            json!("not_known"),
        ),
        (
            "part=scan thread before=starting after=running",
            "faults_newest_event",
            "api",
            json!(0),
        ),
    ] {
        let (building, node) = Building::with_node().await;
        assert!(node.node.stop().await.is_in_order());
        let path = building.store();
        let spoiling = on_each_line(move |line| {
            if line.contains(when) {
                let store = rusqlite::Connection::open(&path).unwrap();
                let spoil = format!("ALTER TABLE {table} ADD COLUMN colour TEXT");
                store.execute_batch(&spoil).unwrap();
            }
        });
        let not_started = building.try_start("first").await.err().unwrap();
        drop(spoiling);
        let last = last(&building);
        assert_eq!(
            (&last["cause"], &last["part"]),
            (&json!("start_failed"), &json!(part)),
            "{:?}",
            not_started.why
        );
        assert_eq!(counts(&building), [claims.clone(), claims]);
        assert_eq!(last_two(&building), OF_THE_SECOND_START);
    }
}

/// Before any part but the store is there.
#[tokio::test(start_paused = true)]
async fn a_node_that_is_told_to_stop_as_soon_as_its_start_is_counted_says_that_it_stopped() {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let (ask, asked) = watch::channel(false);
    let teller = ask.clone();
    let telling = on_each_line(move |line| {
        if line.contains("this start has its number") {
            teller.send_replace(true);
        }
    });
    let node = building.start_with("first", building.connect(), ask, asked);
    let not_started = node.await.err().unwrap();
    drop(telling);
    assert!(matches!(not_started.why, StartFailed::Asked));
    let last = last(&building);
    assert_eq!(
        (&last["cause"], &last["part"]),
        (&json!("asked"), &json!(null))
    );
    assert_eq!(last_two(&building), OF_THE_SECOND_START);
}

/// No id can have a time before 1970, and a machine without a battery for its clock can begin there.
#[tokio::test(start_paused = true)]
async fn a_first_start_with_a_clock_before_1970_has_its_entry_and_its_service() {
    let building = Building::new().await;
    building.clock.set_civil(UNIX_EPOCH - 3600 * SECOND);
    let node = building.start("first").await;
    assert!(node.node.stop().await.is_in_order());
    let by = "SELECT count(*) || ' ' || max(at_utc_us < 0) FROM base_journal \
              WHERE actor = (SELECT id FROM base_service WHERE code = 'node') AND kind GLOB 'node.process.*'";
    assert_eq!(ask(&building, by), ["2 1"]);
}

/// A task that never ends takes the place of the API.
#[tokio::test(start_paused = true)]
async fn a_part_that_was_given_up_is_named_in_the_last_entry() {
    let (building, mut node) = Building::with_node().await;
    let (stop, _never_heard) = oneshot::channel();
    let task = Task::spawn(pending());
    let fence = Fence::default();
    node.node.parts.api = Some(Api { stop, task, fence });
    let stopped = node.node.stop().await;
    assert_eq!(stopped.steps[0], (Part::Api, StepEnd::TookTooLong));
    let last = last(&building);
    assert_eq!(last["cause"], "asked");
    let given_up = last["given_up"].as_object().unwrap().iter();
    let given_up: Vec<_> = given_up
        .filter(|(_, is_so)| **is_so != json!(false))
        .collect();
    assert_eq!(given_up, [(&"api".to_owned(), &json!(true))]);
}

/// A store of a node that had no journal yet, and one in which the last start has no entry while the one before it has
/// both.
#[tokio::test(start_paused = true)]
async fn a_start_says_that_it_does_not_know_how_a_run_without_an_entry_ended() {
    let without_a_journal =
        "DROP TABLE base_journal_subject; DROP TABLE base_journal; DROP TABLE base_service";
    let counted_only = "INSERT INTO base_start DEFAULT VALUES";
    for does in [without_a_journal, counted_only] {
        let building = after(does).await;
        let _ = building.start("first").await.node.stop().await;
        let runs = runs_before(&building);
        assert_eq!(runs.last(), Some(&json!({"ended": "not_known"})), "{does}");
    }
}

/// Also in a store from before a journal had an id, and in one whose id somebody took away. Whoever reads gets every
/// entry of the node, and hears of each start.
#[tokio::test(start_paused = true)]
async fn the_journal_keeps_the_id_of_its_first_start_and_gets_one_when_it_has_none() {
    let id = |building: &Building| ask(building, "SELECT id FROM base_journal_identity");
    for (does, is_kept) in [
        ("", true),
        ("DELETE FROM base_journal_identity", false),
        ("DROP TABLE base_journal_identity", false),
    ] {
        let (building, node) = Building::with_node().await;
        assert!(node.node.stop().await.is_in_order());
        let first = id(&building);
        let store = rusqlite::Connection::open(building.store()).unwrap();
        store.execute_batch(does).unwrap();
        drop(store);
        let _ = building.start("first").await.node.stop().await;
        let second = id(&building);
        assert_eq!((first.len(), second.len()), (1, 1), "{does}");
        assert_eq!(first == second, is_kept, "{does}");

        let reader = Reader::open(&building.store()).unwrap();
        let beginning = reader.beginning().unwrap();
        assert_eq!(beginning.journal.to_string(), second[0]);
        let page = reader.page(beginning, NonZeroUsize::MAX).unwrap();
        let read = page.entries.iter();
        let read = read.filter(|entry| entry.kind.starts_with("node.process."));
        let read = read.map(|entry| (entry.start, &*entry.kind, entry.is_first_of_start));
        let expected = [
            (Some(1), "node.process.started", true),
            (Some(1), "node.process.stopped", false),
            (Some(2), "node.process.started", true),
            (Some(2), "node.process.stopped", false),
        ];
        assert_eq!(read.collect::<Vec<_>>(), expected);
        assert_eq!(page.end, PageEnd::Newest);
    }
}

/// The store is away when the last entry is written. The rest of the stop goes on, and the next start misses the entry.
#[tokio::test(start_paused = true)]
async fn a_last_entry_that_is_not_stored_is_told_and_the_store_is_closed_all_the_same() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    building.take_store_away();
    let stopped = node.node.stop().await;
    let [.., (Part::Journal, StepEnd::NotStored(why)), store] = &*stopped.steps else {
        panic!("{:?}", stopped.steps);
    };
    assert_eq!(*store, (Part::Store, StepEnd::InOrder));
    assert!(!stopped.parts_are_in_order());
    let told = log.with("the journal may not have the entry of this stop");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(
        told[0].starts_with("ERROR") && told[0].contains(why),
        "{told:?}"
    );
    drop(stopped);

    building.bring_store_back();
    let _ = building.start("first").await.node.stop().await;
    let expected = [
        json!({"ended": "first_start"}),
        json!({"ended": "without_notice"}),
    ];
    assert_eq!(runs_before(&building), expected);
}
