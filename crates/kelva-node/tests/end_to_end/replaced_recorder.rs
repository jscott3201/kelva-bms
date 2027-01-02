//! A start after the event recorder was replaced. The journal of the next node has every entry that both recorders and
//! their node have stored, and the events of the next node are of a later session.

use std::collections::BTreeSet;
use std::time::Duration;

use kelva_base::journal::StoredEntry;
use kelva_base::supervision::faults::{Fault, put_into};
use kelva_node::node::Part;
use kelva_runtime::frame::Answer;

use crate::building::Building;
use crate::outside_checker::{body, check, entries};
use crate::whole_log::WholeLog;

const ANSWERED: &str = "faults.rule.answered";

/// The sessions of the events that the node of this start has stored.
fn sessions(entries: &[StoredEntry], start: u64) -> BTreeSet<u64> {
    entries
        .iter()
        .filter(|it| &*it.kind == ANSWERED && it.start == Some(start))
        .map(|it| body(it)["session"].as_u64().unwrap())
        .collect()
}

/// Lets time pass until the log has so many lines with `words`.
async fn until_lines(building: &Building, log: &WholeLog, count: usize, words: &str) {
    let has_them = async || (log.with(words).len() >= count).then_some(());
    building.until(words, has_them).await;
}

/// Lets time pass until the journal has an event of this start, of session `least` or a later one.
async fn until_an_event(building: &Building, start: u64, least: u64) {
    let store = building.store();
    let has_it = async || {
        let newest = sessions(&entries(&store), start).pop_last();
        newest.filter(|newest| *newest >= least)
    };
    building.until("an event", has_it).await;
}

async fn stop(building: &mut Building) {
    let stopped = building.stop().await;
    assert!(stopped.is_in_order(), "{stopped:#?}");
}

#[tokio::test(start_paused = true)]
async fn a_start_after_the_recorder_was_replaced_keeps_the_events_of_both_recorders_and_begins_a_later_session()
 {
    let log = WholeLog::begin();
    let mut building = Building::new().await;
    building.is_synchronised();
    building.start("first").await;
    building.until_the_engine_is_made();
    building
        .until_it_says("clear", |answer| *answer == Answer::Clear)
        .await;

    // The recorder dies while the clock stands before a frame. Nobody records that frame, and the next recorder runs a
    // second later at the earliest.
    building.hold_the_frames().await;
    let fault = put_into(Part::Recorder.code(), Fault::Panic);
    let is_down = "part=event recorder before=running after=";
    until_lines(&building, &log, 1, is_down).await;
    assert!(fault.is_taken());
    building.frames_are_recorded(false);
    building.run_a_frame().await;
    let is_back = "part=event recorder before=starting after=running";
    until_lines(&building, &log, 2, is_back).await;
    building.frames_are_recorded(true);
    building.let_the_frames_run();
    until_an_event(&building, 1, 2).await;
    stop(&mut building).await;
    let before = check(&building.store());
    assert_eq!(sessions(&before, 1), BTreeSet::from([1, 2]));

    building.clock.advance(Duration::from_secs(1));
    building.start_between_frames("first").await;
    building.until_the_engine_is_made();
    building.until_the_first_frame().await;
    until_an_event(&building, 2, 0).await;
    stop(&mut building).await;

    // Whole entries are compared: the check from outside does not see that the newest ones were cut off.
    let after = entries(&building.store());
    let lost: Vec<_> = before.iter().filter(|it| !after.contains(it)).collect();
    assert!(lost.is_empty(), "lost by the start: {lost:#?}");
    assert_eq!(sessions(&after, 2), BTreeSet::from([3]));
    check(&building.store());
}
