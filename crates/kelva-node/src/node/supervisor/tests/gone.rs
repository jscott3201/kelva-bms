//! A node whose supervisor is gone, before something fails or while it ends the process for that. Whoever waits for it to
//! do that ends the process in its place.

use kelva_base::supervision::dying::die_again;
use tokio::time::{sleep, timeout};

use super::*;
use crate::node::Node;
use crate::node::tests::building::until_it_ends_the_process;
use crate::node::tests::failing::assert_the_next_start_goes_on;
use crate::node::tests::watching::take_away;

const FAN: Simulated = Simulated::SupplyFanCommand;

/// Nobody would see a part that hangs, so this counts as a part that the node cannot go on without.
#[tokio::test(start_paused = true)]
async fn a_node_whose_supervisor_is_gone_ends_the_process_and_keeps_its_claims() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    end_of_the_supervisor(&mut node.node.parts).await;
    until_it_ends_the_process(node.node.until_it_is_to_stop()).await;
    assert_eq!(building.exits.take(), [CoreFault::Unwatched]);
    let told = "ERROR nobody watches the parts of the node any more, so it ends now and keeps its claims; start it again";
    assert_eq!(log.with("nobody watches"), [told]);
    assert_eq!(building.ledger(), ["applied - - -"]);
    node.crash().await;

    let next = building.start("second").await;
    building.until_slot(FAN, None).await;
    assert!(next.node.stop().await.is_in_order());
    let before = runs_before(&building);
    assert_eq!(before[1], json!({"ended": "without_notice"}));
}

/// The node sees the end of the part each time, and tells the supervisor. That one is gone by then, or it fails in the look
/// that would end the process.
#[tokio::test(start_paused = true)]
async fn a_core_part_that_ends_with_the_supervisor_ends_the_process_and_keeps_its_claims() {
    for is_gone_before in [true, false] {
        let (building, mut running) = Building::with_node().await;
        let claim = running.turn_on_the_fan().await;
        let node = &mut running.node;
        let mut expected = vec![CoreFault::Unwatched];
        if is_gone_before {
            end_of_the_supervisor(&mut node.parts).await;
        } else {
            building.exits.fail_in_the_supervisor();
            expected.insert(0, CoreFault::Ended(Part::Commands));
        }
        take_away(Part::Commands, None, &building, &mut node.parts).await;
        assert_eq!(node.parts.until_one_ends().await.part, Part::Commands);
        until_it_ends_the_process(node.until_it_is_to_stop()).await;
        assert!(node.parts.ended.is_some(), "it did not come to the part");
        assert_eq!(building.exits.take(), expected);
        running.crash().await;
        assert_the_next_start_goes_on(&building, &claim).await;
    }
}

/// The supervisor has said why the process ends, and somebody asks for a stop then. That one could release the claim,
/// because the collection is not needed for it.
#[tokio::test(start_paused = true)]
async fn a_stop_releases_nothing_while_the_process_ends_and_does_not_come_back() {
    for supervisor_fails in [false, true] {
        let (building, mut running) = Building::with_node().await;
        let claim = running.turn_on_the_fan().await;
        let mut expected = vec![CoreFault::Ended(Part::Collection)];
        if supervisor_fails {
            building.exits.fail_in_the_supervisor();
            expected.push(CoreFault::Unwatched);
        }
        let node = &mut running.node;
        take_away(Part::Collection, None, &building, &mut node.parts).await;
        let ended = node.parts.until_one_ends().await;
        assert!(node.parts.supervisor.ended_unasked(&ended));
        until("the supervisor ends the process", || {
            building.exits.has_one()
        })
        .await;

        running.ask.send_replace(true);
        assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
        let stop = running.node.stop();
        if supervisor_fails {
            until_it_ends_the_process(stop).await;
        } else {
            let stopped = timeout(3600 * SECOND, stop).await;
            assert!(stopped.is_err(), "{stopped:?}");
        }
        assert_eq!(building.exits.take(), expected);
        // What the disk is at ends by itself.
        sleep(SECOND).await;
        assert_the_next_start_goes_on(&building, &claim).await;
    }
}

/// The stop needs nobody who watches.
#[tokio::test(start_paused = true)]
async fn a_stop_that_was_asked_for_goes_before_the_end_of_the_supervisor() {
    for is_lost in [false, true] {
        let (building, mut node) = Building::with_node().await;
        node.turn_on_the_fan().await;
        end_of_the_supervisor(&mut node.node.parts).await;
        node.ask.send_replace(true);
        let Node { parts, asked, .. } = &mut node.node;
        if is_lost {
            // The node has seen the end of a part before the request.
            take_away(Part::Collection, None, &building, parts).await;
            let ended = parts.until_one_ends().await;
            parts.lost(ended, asked).await;
        }
        assert_eq!(node.node.until_it_is_to_stop().await, Why::Asked);
        assert_eq!(node.node.stop().await.is_in_order(), !is_lost);
        assert_eq!(building.slot(FAN).await, None);
    }
}

/// Nobody has the thread of a supervisor. Whoever waits for its end hears of it.
#[tokio::test]
async fn a_look_that_dies_of_what_panics_again_ends_no_process_by_itself_and_is_the_end_of_the_supervisor()
 {
    let supervisor = alone(Clock::system());
    let (tells, is_gone) = channel();
    supervisor.reads("kelva-scan-0", move || die_again(tells.clone()));
    supervisor.look_now();
    timeout(30 * SECOND, supervisor.end()).await.unwrap();
    is_gone.recv_timeout(30 * SECOND).unwrap();
}
