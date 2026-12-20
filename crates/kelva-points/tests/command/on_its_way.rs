//! What a request may still do when the node has given up waiting for it: a write that lands later, a
//! release that empties the slot later, and a device that shows later what it took.

use std::time::Duration;

use bacnet_types::primitives::PropertyValue;
use kelva_points::command::{Claim, ClaimState, EndCause, Outcome, Slot};
use kelva_points::sample::Value;

use crate::support::{Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, lasting, set};
use crate::wire::{Fate, IN_FLIGHT, LATE};

const ENDING: ClaimState = ClaimState::Ending {
    is_abandoned: false,
};
const RELEASED: ClaimState = ClaimState::Over(EndCause::Released);

fn holds(number: f64) -> Option<Slot> {
    Some(Slot::Holds(Value::Number(number)))
}

/// Why the node refuses to write now, and in how many seconds it may be asked again.
async fn refused_for_seconds(site: &Site, node: &Node, key: &str) -> u64 {
    let refused = site.claim(node, set(key, 24.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "earlier_claim_open");
    let (_, again) = why.text.split_once("try again in ").expect(&why.text);
    let seconds = again.split_once(" s").expect(again).0.parse().unwrap();
    assert_eq!(why.try_again_in, Some(Duration::from_secs(seconds)));
    seconds
}

/// The time counts from the answer, so nobody finds it in the ledger later.
#[tokio::test(start_paused = true)]
async fn after_the_time_that_a_refusal_names_the_same_request_goes_through() {
    let (site, node) = Site::with_node().await;
    site.wire.round_to(Some(0.5));
    site.claim(&node, set("a", 21.25)).await;
    site.pass(SECOND * 13 / 10).await;
    let refused = site.write(&node, set("b", 24.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    let wait = why.try_again_in.unwrap();
    // It was less, and a part of a second counts as one.
    assert_eq!(wait, 5 * SECOND);
    let claim = refused.claim.unwrap();
    assert_eq!(claim.outcome, refused.outcome);
    let stored = site.look_up(&node, claim.id).await;
    let again = site.write(&node, set("b", 24.0)).await;
    assert_eq!(again.claim, Some(stored.clone()));
    let Outcome::Refused(later) = &stored.outcome else {
        panic!("{stored:?}");
    };
    assert_eq!((later.rule, &later.text), (why.rule, &why.text));
    assert_eq!(later.try_again_in, None);
    // Also not while the disk does not take it.
    site.take_file_away();
    let refused = site.write(&node, set("kept", 24.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert!(why.try_again_in.is_some(), "{why:?}");
    let kept = site.look_up(&node, refused.claim.unwrap().id).await;
    assert!(!kept.is_recorded);
    assert!(
        matches!(&kept.outcome, Outcome::Refused(why) if why.try_again_in.is_none()),
        "{kept:?}"
    );
    site.bring_file_back(Some(&node)).await;

    site.pass(wait).await;
    let next = site.claim(&node, set("c", 24.0)).await;
    assert_eq!(next.state, ClaimState::Applied);
}

/// Nobody knows when a device that is silent answers again, so no time is named for that.
#[tokio::test(start_paused = true)]
async fn when_only_an_answer_of_the_device_is_missing_a_refusal_says_so_and_names_no_time() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.wire.writes_are(Fate::Lost);
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    assert_eq!(refused_for_seconds(&site, &node, "b").await, 6);
    // From now on the device is asked in vain what is in the slot, and the time passes.
    site.device.stop_answering();
    let left = refused_for_seconds(&site, &node, "c").await;
    assert!((1..6).contains(&left), "{left}");
    let refused = site.write(&node, set("d", 24.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "earlier_claim_open");
    assert_eq!(why.try_again_in, None);
    assert!(
        why.text.ends_with(": the device has to answer first"),
        "{why:?}"
    );
    // It does, and that was all.
    site.device.resume_answering();
    site.wire.writes_are(Fate::Arrives);
    let next = site.claim(&node, set("e", 24.0)).await;
    assert_eq!(next.state, ClaimState::Applied, "{next:?}");
}

#[tokio::test(start_paused = true)]
async fn the_same_value_again_is_no_proof_that_it_landed_and_goes_when_it_lands_after_its_release()
{
    let (site, node) = Site::with_node().await;
    site.claim(&node, set("a", 21.0)).await;
    site.wire.fates_are(Fate::Late(LATE), Fate::Arrives);
    let again = site.claim(&node, set("b", 21.0)).await;
    assert_eq!(again.outcome, Outcome::Unknown);
    assert_eq!(again.state, ClaimState::Unconfirmed);
    let ending = site.release(&node, again.id).await.unwrap();
    assert_eq!(site.held().await, None);
    assert_eq!(ending.state, ENDING);
    site.pass(LATE).await;
    assert_eq!(site.held().await, Some(21.0));
    site.pass(IN_FLIGHT).await;
    assert_eq!(site.held().await, None);
    let over = site.look_up(&node, again.id).await;
    assert_eq!(over.state, RELEASED);
    assert_eq!(over.outcome, Outcome::Applied);
    assert_eq!(site.sent(), (2, 2));
}

#[tokio::test(start_paused = true)]
async fn the_same_value_again_cannot_come_back_over_the_one_that_the_next_person_writes() {
    let (site, node) = Site::with_node().await;
    site.claim(&node, set("a", 21.0)).await;
    for (key, fate) in [("b", Fate::Late(LATE)), ("d", Fate::ShownLate(LATE))] {
        site.wire.fates_are(fate, Fate::Arrives);
        site.claim(&node, set(key, 21.0)).await;
        site.wire.writes_are(Fate::Arrives);
        let seconds = refused_for_seconds(&site, &node, &format!("{key}-early")).await;
        assert!((1..=6).contains(&seconds), "{seconds}");
        site.pass(u32::try_from(seconds).unwrap() * SECOND).await;
        let next = site.claim(&node, set(&format!("{key}-next"), 24.0)).await;
        assert_eq!(next.outcome, Outcome::Applied, "{next:?}");
        site.pass(MINUTE).await;
        assert_eq!(site.held().await, Some(24.0));
        let first = site.claim(&node, set(&format!("{key}-first"), 21.0)).await;
        assert_eq!(first.outcome, Outcome::Applied);
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_that_the_device_had_already_and_shows_again_later_goes_after_its_release() {
    for is_restarted in [false, true] {
        let (site, mut node) = Site::with_node().await;
        site.claim(&node, set("a", 21.0)).await;
        site.wire.fates_are(Fate::ShownLate(LATE), Fate::Arrives);
        // The device took it and holds it, so there is nothing to wait for.
        let again = site.claim(&node, set("b", 21.0)).await;
        assert_eq!(again.outcome, Outcome::Applied);
        if is_restarted {
            node.crash(&site).await;
            node = site.start_node(boot("first", false)).await;
        }
        let ending = site.release(&node, again.id).await.unwrap();
        assert_eq!(site.held().await, None);
        assert_eq!(ending.state, ENDING);
        site.pass(LATE).await;
        site.pass(IN_FLIGHT).await;
        assert_eq!(site.held().await, None);
        let over = site.look_up(&node, again.id).await;
        assert_eq!(over.state, RELEASED);
        assert_eq!(site.sent(), (2, 2));
    }
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_the_value_of_the_claim_before_is_still_the_nodes_to_release() {
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 21.0)).await;
    site.wire.writes_are(Fate::Lost);
    let second = site.claim(&node, set("b", 24.0)).await;
    assert_eq!(second.state, ClaimState::Unconfirmed);
    let ending = site.release(&node, second.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    // By now the node knows that the second value never landed. The first one is still there.
    site.pass(20 * SECOND).await;
    let ending = site.look_up(&node, second.id).await;
    assert!(matches!(ending.outcome, Outcome::Failed(_)), "{ending:?}");
    assert_eq!(site.held().await, Some(21.0));
    node.crash(&site).await;
    site.wire.writes_are(Fate::Arrives);
    let node = site.start_node(boot("first", false)).await;
    site.pass(10 * SECOND).await;
    assert_eq!(site.held().await, None);
    let over = site.look_up(&node, second.id).await;
    assert_eq!(over.state, RELEASED);
    let first = site.look_up(&node, first.id).await;
    assert_eq!(first.state, ClaimState::Over(EndCause::Replaced));
    assert_eq!(node.commands.orphans().found, []);
}

#[tokio::test(start_paused = true)]
async fn whoever_ends_a_claim_in_whose_place_a_later_one_may_be_ends_it_for_good() {
    for (has_landed, is_restarted) in [(false, false), (false, true), (true, false), (true, true)] {
        let (site, mut node) = Site::with_node().await;
        let first = site.claim(&node, set("a", 21.0)).await;
        let fate = if has_landed {
            Fate::Late(LATE)
        } else {
            Fate::Lost
        };
        site.wire.writes_are(fate);
        let second = site.claim(&node, set("b", 24.0)).await;
        assert_eq!(second.state, ClaimState::Unconfirmed);
        for _ in 0..2 {
            let ending = site.release(&node, first.id).await.unwrap();
            assert_eq!(ending.state, ENDING);
            let end = ending.ending.unwrap();
            assert_eq!(
                (end.cause, end.by),
                (EndCause::Released, Some(first.writer.clone()))
            );
        }
        // The second claim may be in its slot, and nobody has ended that one.
        assert_eq!(site.sent().1, 0);
        site.wire.writes_are(Fate::Arrives);
        if is_restarted {
            node.crash(&site).await;
            node = site.start_node(boot("first", false)).await;
        }
        site.pass(LATE + IN_FLIGHT).await;
        let first = site.look_up(&node, first.id).await;
        let second = site.look_up(&node, second.id).await;
        assert_eq!(first.ending.unwrap().by, Some(second.writer.clone()));
        if has_landed {
            assert_eq!(first.state, ClaimState::Over(EndCause::Replaced));
            assert_eq!(second.state, ClaimState::Applied);
            assert_eq!(site.held().await, Some(24.0));
        } else {
            assert_eq!(first.state, RELEASED);
            let never = ClaimState::Over(EndCause::WriteNotConfirmed);
            assert_eq!(second.state, never);
            assert_eq!(site.held().await, None);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_release_without_an_answer_cannot_empty_the_slot_under_the_next_claim() {
    for (late, is_restarted) in [
        (Fate::Late(LATE), false),
        (Fate::Late(LATE), true),
        (Fate::ShownLate(LATE), false),
    ] {
        let (site, mut node) = Site::with_node().await;
        let claim = site.claim(&node, set("a", 21.0)).await;
        site.wire.writes_are(late);
        let ending = site.release(&node, claim.id).await.unwrap();
        assert_eq!(ending.state, ENDING);
        // The next try empties the slot at once, and the first is still on its way.
        site.wire.writes_are(Fate::Arrives);
        if is_restarted {
            node.crash(&site).await;
            node = site.start_node(boot("first", false)).await;
        } else {
            site.pass(3 * SECOND / 2).await;
        }
        assert_eq!(site.held().await, None);
        let ending = site.look_up(&node, claim.id).await;
        assert_eq!(ending.state, ENDING);
        let seconds = refused_for_seconds(&site, &node, "early").await;
        assert!((1..=6).contains(&seconds), "{seconds}");
        site.pass(u32::try_from(seconds).unwrap() * SECOND).await;
        let next = site.claim(&node, set("next", 24.0)).await;
        assert_eq!(next.outcome, Outcome::Applied, "{next:?}");
        site.pass(MINUTE).await;
        assert_eq!(site.held().await, Some(24.0));
        assert_eq!(site.look_up(&node, claim.id).await.state, RELEASED);
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_that_the_device_takes_and_shows_later_is_in_doubt_until_then_and_ends_in_time() {
    for has_earlier in [false, true] {
        let (site, node) = Site::with_node().await;
        if has_earlier {
            site.claim(&node, set("a", 21.0)).await;
        }
        site.wire
            .fates_are(Fate::ShownLate(2 * SECOND), Fate::Arrives);
        let claim = site.claim(&node, lasting(MINUTE, set("b", 24.0))).await;
        assert_eq!(claim.outcome, Outcome::Unknown);
        assert_eq!(claim.state, ClaimState::Unconfirmed);
        site.pass(IN_FLIGHT + SECOND).await;
        let now = site.look_up(&node, claim.id).await;
        assert_eq!(now.outcome, Outcome::Applied);
        assert_eq!(now.state, ClaimState::Applied);
        site.pass(MINUTE).await;
        let over = site.look_up(&node, claim.id).await;
        assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
        assert_eq!(site.held().await, None);
        assert_eq!(node.commands.orphans().found, []);
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_that_the_device_takes_and_never_shows_has_failed_at_the_second_look() {
    let (site, node) = Site::with_node().await;
    let failed = |claim: &Claim| match &claim.outcome {
        Outcome::Failed(failed) => (failed.cause, failed.text.clone()),
        other => panic!("{other:?}"),
    };
    site.wire
        .fates_are(Fate::ShownLate(1_000 * MINUTE), Fate::Arrives);
    let alone = site.claim(&node, set("a", 24.0)).await;
    assert_eq!(alone.state, ClaimState::Unconfirmed);
    site.pass(IN_FLIGHT + SECOND).await;
    let alone = site.look_up(&node, alone.id).await;
    let text = "the device took the write, and slot 8 is empty".to_owned();
    assert_eq!(failed(&alone), (EndCause::WriteFailed, text));

    site.wire.writes_are(Fate::Arrives);
    let first = site.claim(&node, set("b", 21.0)).await;
    // The device makes the value from before of the next one. That is no proof that it took it.
    site.wire.round_to(Some(3.0));
    let second = site.claim(&node, set("c", 22.0)).await;
    assert_eq!(second.state, ClaimState::Unconfirmed);
    site.pass(IN_FLIGHT + SECOND).await;
    let second = site.look_up(&node, second.id).await;
    let text = "the device took the write, and slot 8 holds 21".to_owned();
    assert_eq!(failed(&second), (EndCause::WriteFailed, text));
    let open = node.commands.open_claims();
    assert_eq!(open, std::slice::from_ref(&first));
    site.release(&node, first.id).await.unwrap();
    assert_eq!(site.held().await, None);
}

#[tokio::test(start_paused = true)]
async fn beside_the_number_that_the_device_reported_the_one_that_was_sent_is_the_nodes_too() {
    let (site, node) = Site::with_node().await;
    site.wire.round_to(Some(0.5));
    let claim = site.claim(&node, set("a", 21.25)).await;
    assert_eq!(claim.write.after, holds(21.5));
    // It reported a number for the display, and holds the one that it was given.
    site.foreign_write(SETPOINT, 8, PropertyValue::Real(21.25))
        .await;
    site.pass(2 * MINUTE).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    assert_eq!(now.write.after, holds(21.5));
    let over = site.release(&node, claim.id).await.unwrap();
    assert_eq!(over.state, RELEASED);
    assert_eq!(site.held().await, None);
}

/// Writes a number that the device changes, and whose read-back gets lost.
async fn changed_and_not_read_back(site: &Site, node: &Node) -> Claim {
    site.wire.round_to(Some(0.5));
    site.wire.writes_are(Fate::ReadBackLost);
    let claim = site
        .claim(node, lasting(10 * MINUTE, set("a", 21.25)))
        .await;
    assert_eq!(claim.outcome, Outcome::Unknown);
    assert_eq!(claim.state, ClaimState::Unconfirmed);
    assert_eq!(claim.write.after, None);
    claim
}

/// The device may have been lost right before: it was read again for the write.
#[tokio::test(start_paused = true)]
async fn the_first_read_after_a_lost_read_back_tells_what_the_device_made_of_the_number() {
    for was_lost in [false, true] {
        let (site, node) = Site::with_node().await;
        site.pass(5 * SECOND).await;
        if was_lost {
            node.device_was_lost();
        }
        let claim = changed_and_not_read_back(&site, &node).await;
        site.pass(3 * SECOND).await;
        let now = site.look_up(&node, claim.id).await;
        assert_eq!(now.outcome, Outcome::Applied, "{was_lost}");
        assert_eq!(now.write.after, holds(21.5));
        site.pass(10 * MINUTE).await;
        assert_eq!(site.held().await, None);
        assert_eq!(node.commands.orphans().found, []);
    }
}

/// The device may have made the number of the one that it was sent, and may not have taken that one yet.
#[tokio::test(start_paused = true)]
async fn another_number_than_the_one_that_was_sent_is_no_proof_that_the_write_landed() {
    for has_stopped in [false, true] {
        let (site, mut node) = Site::with_node().await;
        site.device.answer_after(SECOND / 2);
        site.wire.fates_are(Fate::ShownLate(LATE), Fate::Arrives);
        let answer = tokio::spawn(node.commands.write(set("a", 21.0)));
        site.pass_until(SECOND / 20, || site.sent().0 > 0).await;
        // Somebody else writes after the device said yes, and before the node reads the slot.
        site.pass(SECOND * 6 / 10).await;
        site.foreign_write(SETPOINT, 8, PropertyValue::Real(26.0))
            .await;
        let claim = site.finish(answer).await.unwrap().claim.unwrap();
        assert_eq!(claim.state, ClaimState::Applied);
        assert_eq!(claim.write.after, holds(26.0));
        site.device.answer_after(Duration::ZERO);
        if has_stopped {
            node.crash(&site).await;
            node = site.start_node(boot("first", false)).await;
        }
        let ending = site.release(&node, claim.id).await.unwrap();
        assert_eq!(ending.state, ENDING);
        assert_eq!(site.held().await, None);
        // It lands now, and is released as well.
        site.pass(IN_FLIGHT + 2 * SECOND).await;
        let over = site.look_up(&node, claim.id).await;
        assert_eq!(over.state, RELEASED);
        assert_eq!(site.held().await, None);
        assert_eq!(site.sent(), (1, 2));
        assert_eq!(node.commands.orphans().found, []);
    }
}

/// That is what it costs: nothing tells that number from the one of somebody else.
#[tokio::test(start_paused = true)]
async fn on_a_device_that_rounds_a_claim_is_in_force_at_once_and_its_slot_free_a_little_later() {
    let (site, node) = Site::with_node().await;
    site.wire.round_to(Some(0.5));
    let claim = site.claim(&node, set("a", 21.25)).await;
    assert_eq!(claim.state, ClaimState::Applied);
    let seconds = refused_for_seconds(&site, &node, "early").await;
    assert_eq!(seconds, IN_FLIGHT.as_secs());
    let ending = site.release(&node, claim.id).await.unwrap();
    assert_eq!(ending.state, ENDING);
    assert_eq!(site.held().await, None);
    site.pass(IN_FLIGHT + SECOND).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, RELEASED);
    let next = site.claim(&node, set("b", 22.0)).await;
    assert_eq!(next.state, ClaimState::Applied);
    assert_eq!(site.sent(), (2, 1));
}

/// Nobody can tell the number from the one of somebody else by then.
#[tokio::test(start_paused = true)]
async fn a_changed_number_that_was_not_read_back_in_time_is_listed_and_left_alone() {
    for has_stopped in [false, true] {
        let (site, mut node) = Site::with_node().await;
        if has_stopped {
            site.wire.round_to(Some(0.5));
            node.halt(Halt::AfterWrite);
            drop(node.commands.write(set("a", 21.25)));
            site.pass(3 * SECOND).await;
            node.crash(&site).await;
            node = site.start_node(boot("first", false)).await;
        } else {
            changed_and_not_read_back(&site, &node).await;
            node.device_was_lost();
        }
        site.pass(IN_FLIGHT + SECOND).await;
        let replaced = EndCause::ReplacedByAnotherWriter.code();
        let rows = site.rows();
        assert_eq!(rows[0][1..], ["over", "failed", replaced], "{rows:?}");
        let orphans = node.commands.orphans().found;
        assert_eq!(orphans.len(), 1);
        assert_eq!(Some(orphans[0].held.clone()), holds(21.5));
        site.pass(10 * MINUTE).await;
        assert_eq!(site.held().await, Some(21.5));
        assert_eq!(site.sent(), (1, 0));
    }
}

#[tokio::test(start_paused = true)]
async fn a_write_that_never_landed_is_looked_for_once_more_also_when_its_claim_was_released() {
    for is_released in [false, true] {
        let (site, node) = Site::with_node().await;
        site.wire.writes_are(Fate::Lost);
        let claim = site.claim(&node, set("a", 21.0)).await;
        if is_released {
            site.release(&node, claim.id).await.unwrap();
        }
        site.pass(IN_FLIGHT + SECOND).await;
        assert_eq!(node.commands.open_claims(), []);
        assert_eq!(node.commands.orphans().found, []);
        // Later than the driver says that it can.
        site.device
            .write_slot(SETPOINT, 8, PropertyValue::Real(21.0))
            .await
            .unwrap();
        site.pass(MINUTE).await;
        let orphans = node.commands.orphans().found;
        assert_eq!(orphans.len(), 1, "{is_released}");
        assert_eq!(Some(orphans[0].held.clone()), holds(21.0));
    }
}
