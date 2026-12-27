//! What the whole node says of its starts, in the log and in its registry.

use std::fs::OpenOptions;
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};

use kelva_base::meter::{Answer, Meter, Said};
use kelva_base::store::faults::At;

use super::*;
use crate::node::tests::building::{Building, Log};
use crate::node::tests::counting::ask;

/// What the registry has of the starts now.
fn registry(meter: &Meter) -> Said {
    let readings = meter.readings(Duration::from_secs(30));
    let mut parts = readings.parts.into_iter();
    parts.find(|part| part.name == "starts").unwrap().said
}

fn said(starts: Result<Starts, Reason>) -> Said {
    Said::Answered(Ok(Answer::Starts(starts)))
}

/// The clock of the building goes on by a few seconds from one start to the next.
#[tokio::test(start_paused = true)]
async fn the_third_start_within_an_hour_has_a_warning_until_its_run_is_an_hour_old_and_then_a_plain_line()
 {
    let building = Building::new().await;
    for (boot, start) in [("first", 1), ("first", 2), ("second", 3)] {
        let log = Log::new();
        let mut node = building.start(boot).await;
        let meter = node.node.meter().clone();
        node.run_for(1).await;
        let reboots = u32::from(boot == "second");
        assert_eq!(registry(&meter), said(all_of(start, reboots)));
        let says = format!(
            "starts within an hour part=\"starts\" within_an_hour={start} at_least=false across_reboots={reboots}"
        );
        let plain = format!("INFO {says}");
        let first = if start == 3 {
            format!("WARN too many {says}")
        } else {
            plain.clone()
        };
        let lines = || log.with("starts within an hour");
        assert_eq!(lines(), std::slice::from_ref(&first));
        if start < 3 {
            node.end().await;
            continue;
        }
        node.run_for(3600).await;
        assert_eq!(lines(), [&*first, &*plain]);
        node.end().await;
        assert_eq!(lines(), [&*first, &*plain, &*plain]);
    }
}

/// The node says that it does not know, and does all the rest.
#[tokio::test(start_paused = true)]
async fn a_node_starts_and_runs_although_nobody_can_read_its_starts() {
    let building = Building::new().await;
    for _ in 0..3 {
        building.start("first").await.end().await;
    }
    let starts = "SELECT CAST(sequence AS TEXT) FROM base_journal WHERE kind = 'node.process.started' \
                  ORDER BY sequence";
    let starts = ask(&building, starts);
    spoil_the_index(&building.store(), starts[1].parse().unwrap());
    let log = Log::new();
    let mut node = building.start("first").await;
    node.run_for(5).await;
    node.turn_on_the_fan().await;
    let unknown = "WARN a part does not say what it uses part=\"starts\" reason=\"not_read\"";
    assert_eq!(log.with("part=\"starts\""), [unknown]);
    assert_eq!(registry(node.node.meter()), said(Err(Reason::NotRead)));
    node.end().await;
}

/// The look opens a connection of its own, soon after the start. In a first run the log has the whole store, and SQLite deletes
/// it beside an empty database.
#[tokio::test(start_paused = true)]
async fn the_look_leaves_the_log_of_a_store_whose_database_was_emptied_and_the_stop_brings_all_of_it_back()
 {
    let building = Building::new().await;
    let log = Log::new();
    let mut node = building.try_start("first").await.unwrap();
    let database = OpenOptions::new().write(true).open(building.store());
    database.unwrap().set_len(0).unwrap();
    node.run_for(5).await;
    let unknown = "WARN a part does not say what it uses part=\"starts\" reason=\"not_read\"";
    assert_eq!(log.with("part=\"starts\""), [unknown]);
    assert!(building.store().with_file_name("node.db-wal").exists());
    node.end().await;
    let mut node = building.start("first").await;
    node.run_for(1).await;
    assert_eq!(registry(node.node.meter()), said(all_of(2, 0)));
    node.end().await;
}

/// What would look at the starts keeps the store open until then.
#[tokio::test(start_paused = true)]
async fn a_node_that_stops_before_it_has_looked_closes_its_store_and_says_that_it_has_no_answer() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    node.end().await;
    let unknown = "WARN a part does not say what it uses part=\"starts\" reason=\"no_answer\"";
    assert_eq!(log.with("part=\"starts\""), [unknown]);
    // Whoever closes a store last takes its log away.
    assert!(!building.store().with_file_name("node.db-wal").exists());
}

/// The disk is slow when the node looks for the first time. Neither the node nor its first lines wait for it, and the line of
/// the starts comes once they are there.
#[tokio::test(start_paused = true)]
async fn starts_that_are_counted_too_late_for_the_first_lines_are_told_when_they_are_there() {
    let building = Building::new().await;
    for _ in 0..2 {
        building.start("first").await.end().await;
    }
    let log = Log::new();
    let mut node = building.start("first").await;
    let (goes_on, may_go_on) = mpsc::channel::<()>();
    let may_go_on = Mutex::new(may_go_on);
    let store = node.node.health.sources.store.clone();
    store.put_in(At::TheReading, move || {
        // Whoever comes after the first one does not wait, because the other end is gone.
        let _ = may_go_on
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv();
    });
    drop(store);
    node.run_for(10).await;
    let missing = "WARN a part does not say what it uses part=\"starts\" reason=\"no_answer\"";
    assert_eq!(log.with("part=\"starts\""), [missing]);
    drop(goes_on);
    // This waits for the look that is under way.
    assert_eq!(registry(node.node.meter()), said(all_of(3, 0)));
    node.run_for(2).await;
    let flag = "WARN too many starts within an hour part=\"starts\" within_an_hour=3 at_least=false across_reboots=0";
    assert_eq!(log.with("part=\"starts\""), [missing, flag]);
    // It is told once, and the others are not told again.
    node.run_for(10).await;
    assert_eq!(log.with("part=\"starts\""), [missing, flag]);
    assert_eq!(log.with("memory of the process").len(), 1);
    node.end().await;
}
