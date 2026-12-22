//! What the journal has of the starts and the stops of the node.

use std::future::pending;

use kelva_runtime::rule::engine_version;
use serde_json::{Value as Json, json};
use tokio::sync::oneshot;

use super::building::{Building, Log, on_each_line};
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

/// How many claims the last entry has as left on the equipment, and how many ends as not stored.
pub fn counts(building: &Building) -> [Json; 2] {
    let last = last(building);
    ["claims_on_equipment", "ends_not_stored"].map(|count| last[count].clone())
}

/// What each entry of a start says of the run before it.
fn runs_before(building: &Building) -> Vec<Json> {
    let bodies =
        "SELECT body FROM base_journal WHERE kind = 'node.process.started' ORDER BY sequence";
    let bodies = ask(building, bodies).into_iter();
    bodies
        .map(|body| serde_json::from_str::<Json>(&body).unwrap()["run_before"].clone())
        .collect()
}

/// Each entry with every one of its fields, in the text that is hashed.
#[tokio::test(start_paused = true)]
async fn a_start_and_its_stop_are_two_entries_of_the_node_itself() {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let bodies = ask(&building, "SELECT body FROM base_journal ORDER BY sequence");
    let (node, engine) = (env!("CARGO_PKG_VERSION"), engine_version());
    let started = format!(
        r#"{{"node_version":"{node}","engine_version":"{engine}","run_before":{{"ended":"first_start"}}}}"#
    );
    let stopped = r#"{"cause":"asked","part":null,"given_up":{"api":false,"scan_thread":false,"event_recorder":false,"command_authority":false,"driver":false,"collection":false},"claims_on_equipment":0,"ends_not_stored":0}"#;
    assert_eq!(bodies, [&*started, stopped]);

    let others = "SELECT concat_ws(' ', sequence, kind, start, boot, actor_kind, actor_name, actor_known, subject_kind) \
                  FROM base_journal WHERE actor = subject AND actor = (SELECT id FROM base_service) \
                  AND outcome IS NULL ORDER BY sequence";
    let expected = [
        "1 node.process.started 1 first node_service Node own node_service",
        "2 node.process.stopped 1 first node_service Node own node_service",
    ];
    assert_eq!(ask(&building, others), expected);
}

/// The ledger is altered after the start is counted, so the start fails with the store and the driver up.
#[tokio::test(start_paused = true)]
async fn a_start_that_fails_after_it_was_counted_says_at_which_part_and_that_nothing_is_known_of_the_claims()
 {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let path = building.store();
    let spoiling = on_each_line(move |line| {
        if line.contains("started part=store") {
            let store = rusqlite::Connection::open(&path).unwrap();
            let spoil = "ALTER TABLE points_claim ADD COLUMN colour TEXT";
            store.execute_batch(spoil).unwrap();
        }
    });
    let not_started = building.try_start("first").await.err().unwrap();
    drop(spoiling);
    assert!(matches!(not_started.why, StartFailed::Commands(_)));
    let last = last(&building);
    assert_eq!(last["cause"], "start_failed");
    assert_eq!(last["part"], "command_authority");
    assert_eq!(counts(&building), [json!("not_known"), json!("not_known")]);
    let starts =
        "SELECT concat_ws(' ', start, kind) FROM base_journal ORDER BY sequence DESC LIMIT 2";
    assert_eq!(
        ask(&building, starts),
        ["2 node.process.stopped", "2 node.process.started"]
    );
}

/// A task that never ends takes the place of the API.
#[tokio::test(start_paused = true)]
async fn a_part_that_was_given_up_is_named_in_the_last_entry() {
    let (building, mut node) = Building::with_node().await;
    let (stop, _never_heard) = oneshot::channel();
    let task = Task::spawn(pending());
    node.node.parts.api = Some(Api { stop, task });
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
