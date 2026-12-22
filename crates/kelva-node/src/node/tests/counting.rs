//! The number of a start: who has it, and that a node without one of its own does not run.

use std::collections::BTreeMap;
use std::fs;
use std::time::Duration;

use kelva_base::journal::NotAppended;
use kelva_base::store::start::NotRaised;
use kelva_base::store::{ChangeError, StoreError};
use tokio::time::sleep;

use super::building::{Building, Running, SECOND, fan, tables};
use crate::node::start::TABLES;
use crate::node::{NotCounted, Part, StartFailed, StepEnd};

/// The answers to a question to the store, each as a text.
pub fn ask(building: &Building, question: &str) -> Vec<String> {
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let mut question = store.prepare(question).unwrap();
    let answers = question.query_map([], |row| row.get(0)).unwrap();
    answers.map(Result::unwrap).collect()
}

/// The numbers of the starts that the store has counted.
fn counted(building: &Building) -> Vec<String> {
    ask(
        building,
        "SELECT CAST(start AS TEXT) FROM base_start ORDER BY start",
    )
}

/// The start that a sample of this node has in the API.
async fn start_of_a_sample(node: &Running) -> u64 {
    let (status, point) = node.api.get(&format!("/api/v0/points/{}", fan())).await;
    assert_eq!(status, 200, "{point}");
    point["last_sample"]["start"].as_u64().unwrap()
}

/// Every file beside the store and the store itself, with what is in it.
fn files(building: &Building) -> BTreeMap<String, Vec<u8>> {
    let folder = fs::read_dir(building.store().parent().unwrap()).unwrap();
    let files = folder.map(|file| {
        let file = file.unwrap();
        let name = file.file_name().into_string().unwrap();
        (name, fs::read(file.path()).unwrap())
    });
    files.collect()
}

/// A building whose node ran and was stopped, after somebody did this to its store.
pub async fn after(does: &str) -> Building {
    let (building, node) = Building::with_node().await;
    assert!(node.node.stop().await.is_in_order());
    let store = rusqlite::Connection::open(building.store()).unwrap();
    store.execute_batch(does).unwrap();
    building
}

/// A node that does not get past its store: it says why, sends nothing and leaves the files as they were.
async fn refused(building: &Building) -> StartFailed {
    let before = files(building);
    let sent = building.link.sent_by_node().len();
    let not_started = building.try_start("first").await.err().unwrap();
    sleep(60 * SECOND).await;
    assert_eq!(building.link.sent_by_node().len(), sent);
    let steps = &not_started.stopped.steps;
    assert_eq!(*steps, [(Part::Store, StepEnd::InOrder)]);
    assert!(files(building) == before, "the files changed");
    not_started.why
}

/// All of it is in one run of the boot clock, and the wall clock is a year behind at each start.
#[tokio::test(start_paused = true)]
async fn the_samples_of_a_later_start_have_a_higher_number_also_when_the_clock_was_set_back() {
    let building = Building::new().await;
    for expected in 1..=3 {
        let node = building.start("first").await;
        assert_eq!(start_of_a_sample(&node).await, expected);
        node.turn_on_the_fan().await;
        assert!(node.node.stop().await.is_in_order());
        let now = building.clock.clock().now().civil();
        let year = Duration::from_secs(365 * 24 * 60 * 60);
        building.clock.set_civil(now - year);
    }
    assert_eq!(counted(&building), ["1", "2", "3"]);
    // The boot id tells runs of the boot clock apart, and there was one.
    let boots = "SELECT made_in_boot FROM points_claim";
    assert_eq!(ask(&building, boots), ["first"; 3]);
}

/// Also when the table belongs to a part that would start much later. Nothing is written then, so the start is not
/// counted either.
#[tokio::test(start_paused = true)]
async fn a_table_of_another_shape_is_refused_by_its_name_before_anything_is_written() {
    for (table, does) in [
        ("base_start", "ALTER TABLE base_start ADD COLUMN note TEXT"),
        (
            "faults_event",
            "ALTER TABLE faults_event ADD COLUMN note TEXT",
        ),
        (
            "points_claim",
            "ALTER TABLE points_claim ADD COLUMN note TEXT",
        ),
        (
            "base_journal",
            "ALTER TABLE base_journal ADD COLUMN note TEXT",
        ),
    ] {
        let building = after(does).await;
        let why = refused(&building).await;
        let is_named =
            matches!(why, StartFailed::Store(StoreError::OtherShape(name)) if name == table);
        assert!(is_named, "{table}: {why:?}");
        let words = why.to_string();
        assert!(words.contains(&format!("the table {table} ")), "{words}");
        assert_eq!(counted(&building), ["1"], "{table}");
    }
}

/// A crate with a new table that is missing in the list would have its table compared only when it opens it, after
/// the start is counted.
#[tokio::test(start_paused = true)]
async fn every_table_of_a_running_node_is_one_that_its_start_compares() {
    let (building, node) = Building::with_node().await;
    let mut compared = TABLES.map(|shape| shape.name);
    compared.sort_unstable();
    assert_eq!(tables(&building.store()), compared);
    assert!(node.node.stop().await.is_in_order());
}

#[tokio::test(start_paused = true)]
async fn a_node_that_gets_no_number_does_not_run() {
    let highest = format!("UPDATE base_start SET start = {}", i64::MAX);
    let building = after(&highest).await;
    for _ in 0..2 {
        let why = refused(&building).await;
        let no_number = ChangeError::NotStored(NotCounted::Number(NotRaised::NoNumberLeft));
        assert!(
            matches!(&why, StartFailed::NotCounted(it) if *it == no_number),
            "{why:?}"
        );
        let words = why.to_string();
        assert!(words.contains("this start cannot be counted"), "{words}");
    }

    let building = after("UPDATE sqlite_sequence SET seq = 'many'").await;
    let why = refused(&building).await;
    let StartFailed::NotCounted(ChangeError::NotStored(NotCounted::Number(NotRaised::Store(_)))) =
        why
    else {
        panic!("{why:?}");
    };
}

/// The number would be there, and the journal cannot take the entry of the start. So neither is stored.
#[tokio::test(start_paused = true)]
async fn a_node_whose_start_gets_no_entry_does_not_run_and_is_not_counted() {
    let highest = format!(
        "UPDATE base_journal SET sequence = {} WHERE sequence = 2",
        i64::MAX
    );
    let damaged = "PRAGMA ignore_check_constraints = ON; UPDATE base_journal SET hash = x'00' WHERE sequence = 2";
    for (does, expected) in [
        (&*highest, NotAppended::NoNumberLeft),
        (damaged, NotAppended::LastIsDamaged),
    ] {
        let building = after(does).await;
        let why = refused(&building).await;
        let words = why.to_string();
        let StartFailed::NotCounted(ChangeError::NotStored(NotCounted::Entry(why))) = why else {
            panic!("{why:?}");
        };
        assert_eq!(why, expected);
        assert!(
            words.contains("the last entry of the node journal"),
            "{words}"
        );
        assert_eq!(counted(&building), ["1"]);
    }
}

/// The id that is made for a start that is not stored is nobody's. The next start makes another one, and every start
/// after it has that one.
#[tokio::test(start_paused = true)]
async fn the_node_writes_by_the_id_that_the_store_has_for_it_also_after_a_start_that_was_not_stored()
 {
    let highest = i64::MAX;
    let building = after(&format!(
        "DELETE FROM base_service; UPDATE base_journal SET sequence = {highest} WHERE sequence = 2"
    ))
    .await;
    let why = refused(&building).await;
    assert!(matches!(why, StartFailed::NotCounted(_)), "{why:?}");
    let in_the_store = "SELECT id FROM base_service";
    assert_eq!(ask(&building, in_the_store), [""; 0]);

    let store = rusqlite::Connection::open(building.store()).unwrap();
    let back = format!("UPDATE base_journal SET sequence = 2 WHERE sequence = {highest}");
    store.execute_batch(&back).unwrap();
    drop(store);
    for _ in 0..2 {
        let node = building.start("first").await;
        assert!(node.node.stop().await.is_in_order());
    }
    let by = ask(
        &building,
        "SELECT concat_ws(' ', actor, subject) FROM base_journal WHERE sequence > 2",
    );
    let [id] = &*ask(&building, in_the_store) else {
        panic!("not one id");
    };
    assert_eq!(by, vec![format!("{id} {id}"); 4]);
}
