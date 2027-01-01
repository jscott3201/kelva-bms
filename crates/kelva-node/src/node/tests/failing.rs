//! A core part that fails: the process ends, and its claims stay on the equipment and in the ledger.

use kelva_base::supervision::faults::Fault;
use kelva_bench_device::Point as Simulated;
use serde_json::json;
use tokio::select;
use tokio::time::{Instant, sleep};

use super::building::{Building, Log, ON, SECOND, until};
use super::recording::runs_before;
use super::watching::{WAYS, take_away};
use crate::node::{CoreFault, Node, Part, StepEnd, Why};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// The parts that the node cannot go on without and that run by themselves. The store does not.
pub const CORE: [Part; 4] = [Part::Commands, Part::Driver, Part::Collection, Part::Scan];

/// Runs a node until it ends its process, and gives why. The supervisor looks as often as the clock of the node moves.
async fn until_the_exit(node: &mut Node, building: &Building) -> Vec<CoreFault> {
    let looker = node.parts.supervisor.looker();
    let ends = until("the process ends", || {
        looker.look_now();
        building.exits.has_one()
    });
    select! {
        biased;
        why = node.until_it_is_to_stop() => panic!("{why:?}, and no stop was asked for"),
        () = ends => building.exits.take(),
    }
}

/// The claim is as it was, on the device and in the ledger, and the next start in the same run of the boot clock goes on
/// with it.
pub async fn assert_the_next_start_goes_on(building: &Building, claim: &str) {
    assert_eq!(building.slot(FAN).await, Some(ON));
    // Without its driver the node cannot say of a value that it is still there. No end is decided.
    let ledger = building.ledger();
    assert!(
        matches!(&*ledger[0], "applied - - -" | "unconfirmed - - -") && ledger.len() == 1,
        "{ledger:?}"
    );
    let next = building.start("first").await;
    let began = Instant::now();
    loop {
        let (_, shown) = next.api.get(&format!("/api/v0/claims/{claim}")).await;
        if shown["state"]["is"] == "applied" {
            break;
        }
        // It asks the device first what the slot holds.
        assert!(began.elapsed() < 30 * SECOND, "{shown}");
        sleep(SECOND / 10).await;
    }
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert!(next.node.stop().await.is_in_order());
    assert_eq!(building.slot(FAN).await, None);
}

/// Has `part` end, panic and hang. The fourth fault, one that blocks its thread, has a test of its own in
/// `supervisor/tests/blocked_workers.rs`, because this one could not go on beside it.
async fn each_fault_ends_the_process_and_the_next_start_has_the_claims(part: Part) {
    for way in WAYS.into_iter().chain([Some(Fault::Stall)]) {
        let log = Log::new();
        let (building, mut running) = Building::with_node().await;
        let claim = running.turn_on_the_fan().await;
        let node = &mut running.node;
        node.parts.supervisor.judge_only(&[part]);
        let (hangs, expected) = if way == Some(Fault::Stall) {
            let hangs = node.parts.supervisor.put_in(part, Fault::Stall);
            until("the part hangs", || hangs.is_taken()).await;
            (Some(hangs), CoreFault::Silent(part))
        } else {
            take_away(part, way, &building, &mut node.parts).await;
            (None, CoreFault::Ended(part))
        };
        let exits = until_the_exit(node, &building).await;
        assert_eq!(exits, [expected], "{part} {way:?}");
        // Only whoever saw the end knows the cause, and says it before the line of the exit.
        let told = log.with("ended without being asked");
        assert_eq!(told.len(), usize::from(hangs.is_none()), "{told:?}");
        let words = format!("part={part} before=running cause=");
        assert!(told.iter().all(|line| line.contains(&words)), "{told:?}");
        // No stop has begun.
        assert_eq!(log.with("releasing every claim"), Vec::<String>::new());
        assert_eq!(log.with("node_stops"), Vec::<String>::new());
        drop(hangs);
        building.exits.let_go();
        running.crash().await;
        assert_the_next_start_goes_on(&building, &claim).await;
        // It says what it found.
        let before = runs_before(&building);
        assert_eq!(before[1], json!({"ended": "without_notice"}));
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_authority_that_ends_or_panics_or_hangs_ends_the_process_and_keeps_its_claims() {
    each_fault_ends_the_process_and_the_next_start_has_the_claims(Part::Commands).await;
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_ends_or_panics_or_hangs_ends_the_process_and_the_claims_are_kept() {
    each_fault_ends_the_process_and_the_next_start_has_the_claims(Part::Driver).await;
}

#[tokio::test(start_paused = true)]
async fn a_collection_that_ends_or_panics_or_hangs_ends_the_process_and_the_claims_are_kept() {
    each_fault_ends_the_process_and_the_next_start_has_the_claims(Part::Collection).await;
}

#[tokio::test(start_paused = true)]
async fn a_scan_thread_that_ends_or_panics_or_hangs_ends_the_process_and_the_claims_are_kept() {
    each_fault_ends_the_process_and_the_next_start_has_the_claims(Part::Scan).await;
}

/// The stop goes on without the part, and says so. Each time the part is found by the stop itself.
#[tokio::test(start_paused = true)]
async fn a_core_part_that_fails_after_a_stop_was_asked_for_does_not_end_the_process() {
    for part in CORE {
        for way in WAYS {
            let (building, mut running) = Building::with_node().await;
            running.turn_on_the_fan().await;
            running.ask.send_replace(true);
            let node = &mut running.node;
            take_away(part, way, &building, &mut node.parts).await;
            assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
            for _ in 0..5 {
                let (looker, clock) = (node.parts.supervisor.looker(), &building.clock);
                assert!(looker.look_after(SECOND, clock, &building.exits));
            }
            let stopped = running.node.stop().await;
            let steps = stopped.steps.iter();
            let died: Vec<_> = steps.filter(|(_, end)| *end != StepEnd::InOrder).collect();
            assert!(
                matches!(&*died, [(it, StepEnd::Died(_))] if *it == part),
                "{part} {way:?}: {died:?}"
            );
            assert!(!stopped.is_in_order());
            // Only these two are needed for a release.
            let is_released = !matches!(part, Part::Commands | Part::Driver);
            let expected = (!is_released).then_some(ON);
            assert_eq!(building.slot(FAN).await, expected, "{part} {way:?}");
            drop(stopped);
            let next = building.start("second").await;
            building.until_slot(FAN, None).await;
            assert!(next.node.stop().await.is_in_order());
        }
    }
}

/// Somebody asks after the node has seen that the part is gone, and before the supervisor has. That one leaves the process
/// alone then, and the stop goes on.
#[tokio::test(start_paused = true)]
async fn a_stop_that_is_asked_for_before_the_supervisor_looks_goes_on_without_the_part() {
    let (building, mut running) = Building::with_node().await;
    running.turn_on_the_fan().await;
    running.ask.send_replace(true);
    let node = &mut running.node;
    take_away(Part::Collection, None, &building, &mut node.parts).await;
    let ended = node.parts.until_one_ends().await;
    assert_eq!(ended.part, Part::Collection);
    node.parts.lost(ended, &mut node.asked).await;
    let looker = node.parts.supervisor.looker();
    assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    let stopped = running.node.stop().await;
    assert_eq!(stopped.claims.as_ref().map(|it| it.claims.len()), Ok(0));
    assert_eq!(building.slot(FAN).await, None);
}
