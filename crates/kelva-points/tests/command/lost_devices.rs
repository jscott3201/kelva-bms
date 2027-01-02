//! Answers that are lost, devices that are silent, and devices that are exchanged.

use std::slice::from_ref;

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::Point as Simulated;
use kelva_drivers::contract::DeviceState;
use kelva_points::command::{
    Answered, Claim, ClaimState, EndCause, Outcome, Sent, Slot, WriteRequest,
};
use kelva_points::sample::Value;

use crate::support::{MINUTE, Node, SECOND, SETPOINT, Site, boot, lasting, set, settings, turn};
use crate::wire::{Fate, IN_FLIGHT, INSTANCE, LATE};

const ENDING: ClaimState = ClaimState::Ending {
    is_abandoned: false,
};

/// Writes, and gives the claim when the device has carried it out and its answer was lost. The device is
/// silent from then on.
async fn written_and_not_answered(site: &Site, node: &Node, request: WriteRequest) -> Claim {
    site.device.answer_after(SECOND / 2);
    let before = site.sent().0;
    let answer = tokio::spawn(node.commands.write(request));
    site.pass_until(SECOND / 10, || site.sent().0 > before)
        .await;
    site.device.lose_answers();
    site.finish(answer).await.unwrap().claim.unwrap()
}

fn answer_again(site: &Site) {
    site.device.resume_answering();
    site.device.answer_truly();
}

#[tokio::test(start_paused = true)]
async fn a_write_whose_answer_is_lost_is_unknown_and_sent_once_until_its_slot_tells() {
    let (site, node) = Site::with_node().await;
    let claim = written_and_not_answered(&site, &node, set("a", 21.0)).await;
    assert_eq!(claim.outcome, Outcome::Unknown);
    assert_eq!(claim.write.sent, Sent::Yes);
    assert_eq!(claim.state, ClaimState::Unconfirmed);
    assert_eq!(claim.write.after, None);
    site.pass(10 * MINUTE).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now, claim);
    answer_again(&site);
    site.pass(2 * MINUTE).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.outcome, Outcome::Applied);
    assert_eq!(now.state, ClaimState::Applied);
    assert_eq!(now.write.after, Some(Slot::Holds(Value::Number(21.0))));
    assert_eq!(site.sent(), (1, 0));
    let over = site.release(&node, claim.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);
}

#[tokio::test(start_paused = true)]
async fn a_write_that_is_lost_on_its_way_has_failed_at_the_second_look_and_not_before() {
    let (site, node) = Site::with_node().await;
    site.wire.writes_are(Fate::Lost);
    let claim = site.claim(&node, set("a", 21.0)).await;
    assert_eq!(claim.outcome, Outcome::Unknown);
    assert_eq!(claim.state, ClaimState::Unconfirmed);
    assert_eq!(claim.write.answer, Some(Answered::Nothing));
    // Nothing else is written while that one may land.
    let refused = site.claim(&node, set("too-early", 22.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "earlier_claim_open");
    site.pass(IN_FLIGHT - SECOND).await;
    assert_eq!(site.look_up(&node, claim.id).await, claim);
    site.pass(2 * SECOND).await;
    let claim = site.look_up(&node, claim.id).await;
    let Outcome::Failed(failed) = &claim.outcome else {
        panic!("{claim:?}");
    };
    assert_eq!(failed.cause, EndCause::WriteNotConfirmed);
    let text = "the device did not answer, and slot 8 is empty";
    assert_eq!(failed.text, text);
    assert_eq!(claim.write.sent, Sent::Yes);
    let over = ClaimState::Over(EndCause::WriteNotConfirmed);
    assert_eq!(claim.state, over);
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (1, 0));

    site.wire.writes_are(Fate::Arrives);
    let first = site.claim(&node, set("b", 20.0)).await;
    site.wire.writes_are(Fate::Lost);
    let second = site.claim(&node, set("c", 22.0)).await;
    assert_eq!(second.state, ClaimState::Unconfirmed);
    site.pass(IN_FLIGHT + SECOND).await;
    let second = site.look_up(&node, second.id).await;
    assert_eq!(second.state, over);
    assert_eq!(second.replaces, None);
    let open = node.commands.open_claims();
    assert_eq!(open, from_ref(&first));
    assert!(open[0].is_recorded);
    // It is the same claim with the same end, and can be released.
    site.wire.writes_are(Fate::Arrives);
    let over = site.release(&node, first.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (3, 1));
}

#[tokio::test(start_paused = true)]
async fn a_write_that_lands_after_the_first_look_is_the_nodes_own() {
    let (site, node) = Site::with_node().await;
    site.wire.writes_are(Fate::Late(LATE));
    let claim = site.claim(&node, set("a", 21.0)).await;
    assert_eq!(claim.state, ClaimState::Unconfirmed);
    assert_eq!(claim.outcome, Outcome::Unknown);
    assert_eq!(site.held().await, None);
    site.pass(IN_FLIGHT + SECOND).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.outcome, Outcome::Applied);
    assert_eq!(now.state, ClaimState::Applied);

    // One that is released before it lands does not stay either.
    let claim = site.claim(&node, set("b", 22.0)).await;
    site.wire.writes_are(Fate::Arrives);
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    // The value of the claim before it went at once.
    assert_eq!(site.held().await, None);
    site.pass(LATE).await;
    assert_eq!(site.held().await, Some(22.0));
    site.pass(IN_FLIGHT).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(over.outcome, Outcome::Applied);
    assert_eq!(site.held().await, None);
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (2, 2));
}

#[tokio::test(start_paused = true)]
async fn a_write_that_lands_after_a_crash_belongs_to_its_claim() {
    let (site, node) = Site::with_node().await;
    site.wire.writes_are(Fate::Late(LATE));
    let answer = tokio::spawn(node.commands.write(lasting(MINUTE, set("a", 21.0))));
    site.pass_until(SECOND / 10, || site.sent().0 > 0).await;
    node.crash(&site).await;
    assert!(answer.is_finished());
    site.wire.writes_are(Fate::Arrives);
    let node = site.start_node(boot("first", false)).await;
    let [claim] = &node.commands.open_claims()[..] else {
        panic!("{:?}", site.rows());
    };
    assert_eq!(claim.state, ClaimState::Unconfirmed);
    assert_eq!(claim.write.sent, Sent::Unknown);
    site.pass(IN_FLIGHT).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.outcome, Outcome::Applied);
    site.pass(MINUTE).await;
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_release_whose_answer_is_lost_is_sent_once_and_one_that_is_lost_again_after_a_read() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.device.answer_after(SECOND / 2);
    let request = node.commands.release(crate::support::end_of(claim.id));
    let answer = tokio::spawn(request);
    site.pass_until(SECOND / 10, || site.sent().1 > 0).await;
    site.device.lose_answers();
    let ending = site.finish(answer).await.unwrap().unwrap();
    assert_eq!(ending.state, ENDING);
    assert_eq!(ending.release.sent, Sent::Yes);
    assert_eq!(ending.release.after, None);
    site.pass(10 * MINUTE).await;
    assert_eq!(site.sent(), (1, 1));
    answer_again(&site);
    site.pass(2 * MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(over.release.sent, Sent::Yes);
    assert_eq!(over.release.after, Some(Slot::Empty));
    assert_eq!(site.sent(), (1, 1));

    // It never reaches the device, so the slot is read with the value in it, and it goes out again.
    let claim = site.claim(&node, set("b", 22.0)).await;
    site.wire.writes_are(Fate::Lost);
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    let held = Some(Slot::Holds(Value::Number(22.0)));
    assert_eq!(ending.release.after, held);
    site.pass(MINUTE).await;
    let tries = site.look_up(&node, claim.id).await.release_tries;
    // The wait between them grows.
    assert!((4..=7).contains(&tries), "{tries}");
    site.wire.writes_are(Fate::Arrives);
    site.pass(2 * MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);
}

/// Only what the device answers to every minute is known to be there. What gets lost may come through again.
#[tokio::test(start_paused = true)]
async fn a_release_that_gets_lost_is_tried_again_every_minute_while_the_device_answers() {
    for minutes in [1, 3, 9, 20] {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
        site.wire.writes_are(Fate::Lost);
        site.pass(MINUTE + minutes * MINUTE).await;
        let ending = site.look_up(&node, claim.id).await;
        assert_eq!(ending.state, ENDING);
        // It is not asked all the time either.
        assert!(ending.release_tries <= 7 + minutes, "{ending:?}");
        site.wire.writes_are(Fate::Arrives);
        site.pass(65 * SECOND).await;
        assert_eq!(site.held().await, None, "{minutes}");
    }
}

/// Nothing but the next try ends such a claim: no loss of the device says that it has to be looked at again. So there is a
/// next one also after the second try and the third that got no answer.
#[tokio::test(start_paused = true)]
async fn a_release_that_is_lost_with_the_read_after_it_is_tried_again_also_when_the_device_was_never_lost()
 {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.device.answer_after(SECOND / 2);
    site.wire.writes_are(Fate::Lost);
    let request = node.commands.release(crate::support::end_of(claim.id));
    let answer = tokio::spawn(request);
    for number in 1..=3 {
        site.device.resume_answering();
        site.pass_until(SECOND / 10, || site.sent().1 == number)
            .await;
        site.device.lose_answers();
        // The driver waits for both answers for as long as this together, and the next try comes a second later at least.
        site.pass(IN_FLIGHT + SECOND / 2).await;
        let ending = site.look_up(&node, claim.id).await;
        assert_eq!((ending.state, ending.release.after), (ENDING, None));
        assert_eq!(node.read.health().devices[0].state, DeviceState::Online);
    }
    let ending = site.finish(answer).await.unwrap().unwrap();
    assert_eq!((ending.state, ending.release.after), (ENDING, None));
    site.wire.writes_are(Fate::Arrives);
    answer_again(&site);
    site.pass(2 * MINUTE).await;
    assert_eq!(node.read.health().devices[0].state, DeviceState::Online);
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.held().await, None);
}

#[tokio::test(start_paused = true)]
async fn a_claim_on_a_device_that_stops_is_in_doubt_until_its_slot_was_read_again() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.device.stop_answering();
    site.pass(MINUTE).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Unconfirmed);
    assert_eq!(now.outcome, Outcome::Applied);
    assert!(now.is_recorded);
    site.device.resume_answering();
    site.pass(2 * MINUTE).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    assert_eq!(site.sent(), (1, 0));

    // It restarts and has forgotten the value.
    site.device.stop_answering();
    site.pass(MINUTE).await;
    site.foreign_write(SETPOINT, 8, PropertyValue::Null).await;
    site.device.resume_answering();
    site.pass(2 * MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Lost));
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn what_ends_while_the_device_is_away_is_released_when_it_is_back() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
    let other = site.claim(&node, turn("b", true)).await;
    site.device.stop_answering();
    site.pass(2 * MINUTE).await;
    let ending = site.release(&node, other.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    let open = node.commands.open_claims();
    assert!(open.iter().all(|claim| claim.state == ENDING));
    assert_eq!(open.len(), 2);
    assert_eq!(site.sent(), (2, 0));

    // It stays listed, and after a day it is marked for a person.
    site.clock.advance(24 * 60 * MINUTE);
    site.pass(MINUTE).await;
    let marked = ClaimState::Ending { is_abandoned: true };
    let ending = site.look_up(&node, claim.id).await;
    assert_eq!(ending.state, marked);
    assert!(ending.is_recorded);
    site.device.resume_answering();
    site.pass(2 * MINUTE).await;
    assert_eq!(node.commands.open_claims(), []);
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    let over = site.look_up(&node, other.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.slots(Simulated::SupplyFanCommand).await, []);
    assert_eq!(site.sent(), (2, 2));
}

/// What is still collected is a point that the device never answers for.
#[tokio::test(start_paused = true)]
async fn a_device_that_only_counts_as_lost_is_released_when_a_claim_ends() {
    let (site, node) = Site::with_node().await;
    let claim = site
        .claim(&node, lasting(10 * MINUTE, set("a", 21.0)))
        .await;
    node.crash(&site).await;
    let silent = Simulated::SupplyFanCommand;
    let settings = settings(boot("first", false));
    let node = site.start_node_on(settings, &[silent]).await.unwrap();
    site.device.ignore(silent.object());
    site.pass(5 * MINUTE).await;
    let lost = node.read.health().devices[0].state;
    assert_eq!(lost, DeviceState::Offline);
    // Nobody knows how it stands, and nobody asks before it has to end.
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Unconfirmed);
    assert_eq!(site.held().await, Some(21.0));
    site.pass(5 * MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

/// One try there can take many seconds, in which nothing else is done.
#[tokio::test(start_paused = true)]
async fn a_release_to_a_device_that_counts_as_lost_is_tried_every_five_minutes() {
    let (site, node) = Site::with_node().await;
    let claim = site
        .claim(&node, lasting(10 * MINUTE, set("a", 21.0)))
        .await;
    node.crash(&site).await;
    let silent = Simulated::SupplyFanCommand;
    let settings = settings(boot("first", false));
    let node = site.start_node_on(settings, &[silent]).await.unwrap();
    site.device.ignore(silent.object());
    site.wire.writes_are(Fate::Lost);
    site.pass(10 * MINUTE).await;
    // The waits have grown to their longest by then.
    site.pass(15 * MINUTE).await;
    let before = site.look_up(&node, claim.id).await;
    assert_eq!(before.state, ENDING);
    site.pass(60 * MINUTE).await;
    let after = site.look_up(&node, claim.id).await;
    let tries = after.release_tries - before.release_tries;
    assert!((11..=12).contains(&tries), "{tries}");
}

#[tokio::test(start_paused = true)]
async fn another_device_at_the_address_gets_no_write_and_no_release() {
    let (mut site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.exchange(INSTANCE + 1).await;
    // It holds the very value that the node wrote to the other one.
    let same = PropertyValue::Real(21.0);
    site.device
        .write_slot(SETPOINT, 8, same.clone())
        .await
        .unwrap();
    // Nobody knows of the exchange yet.
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    assert_eq!(ending.release.sent, Sent::No);
    for (key, request) in [("b", set("b", 22.0)), ("c", turn("c", true))] {
        let refused = site.claim(&node, request).await;
        let Outcome::Refused(why) = &refused.outcome else {
            panic!("{refused:?}");
        };
        assert_eq!(why.rule.code(), "another_device", "{key}");
        site.pass(MINUTE).await;
    }
    site.pass(10 * MINUTE).await;
    assert_eq!(site.sent(), (1, 0));
    assert_eq!(site.slots(SETPOINT).await, [(8, same.clone())]);
    // It is not even tried as long as the driver knows that another one is there.
    let waiting = site.look_up(&node, claim.id).await;
    assert_eq!(waiting.state, ENDING);
    assert_eq!(waiting.release_tries, ending.release_tries);

    // The right one is back with what it held.
    site.exchange(INSTANCE).await;
    site.device.write_slot(SETPOINT, 8, same).await.unwrap();
    site.pass(2 * MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn after_an_exchange_a_claim_counts_only_once_its_slot_was_read_on_the_right_device() {
    let (mut site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    // Both exchanges happen between two looks at the slot.
    site.exchange(INSTANCE + 1).await;
    site.pass(10 * SECOND).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Unconfirmed);
    site.exchange(INSTANCE).await;
    site.pass(10 * SECOND).await;
    // The new one was never written to.
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Lost));
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_write_does_not_wait_until_every_other_point_was_read() {
    let site = Site::new().await;
    site.device.refuse_multiple();
    let points = [
        SETPOINT,
        Simulated::SupplyFanCommand,
        Simulated::SupplyAirTemperature,
        Simulated::Freezestat,
        Simulated::SupplyFanStatus,
    ];
    let cycle = points.repeat(20);
    let settings = settings(boot("first", false));
    let node = site.start_node_on(settings, &cycle).await.unwrap();
    site.pass(30 * SECOND).await;
    site.device.answer_after(SECOND / 5);
    site.pass(5 * SECOND).await;
    // One cycle takes 100 requests of a fifth of a second.
    let began = site.now();
    let claim = site.claim(&node, set("a", 21.0)).await;
    assert_eq!(claim.outcome, Outcome::Applied);
    let took = site.now().checked_duration_since(began).unwrap();
    assert!(took < 6 * SECOND, "{took:?}");
    let reads = site.link.sent_by_node().len();
    site.pass(4 * SECOND).await;
    assert!(site.link.sent_by_node().len() > reads + 10);
}
