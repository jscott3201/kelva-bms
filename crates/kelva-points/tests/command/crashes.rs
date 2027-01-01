//! A node that loses its power at any moment, and what it does when it starts again.

use std::time::UNIX_EPOCH;

use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::id::ClaimId;
use kelva_points::command::{
    Boot, ClaimState, CommandSettings, EndCause, Level, LevelTable, Orphans, Outcome, PersonName,
    Sent, StartRefused,
};
use kelva_points::point::Point;

use crate::support::{
    FAN, Halt, MINUTE, Node, SECOND, SETPOINT, Site, boot, end_of, fan, lasting, set, setpoint,
    settings, synchronise_after, turn,
};
use crate::wire::IN_FLIGHT;

/// Asks for `request`, and takes the power from the node at `halt`. Gives the claim that is in the ledger.
async fn crashed_at(
    site: &Site,
    node: Node,
    halt: Halt,
    request: kelva_points::command::WriteRequest,
) -> ClaimId {
    node.halt(halt);
    let answer = tokio::spawn(node.commands.write(request));
    site.pass(SECOND).await;
    assert!(!answer.is_finished());
    node.crash(site).await;
    let [id, state, outcome, _] = site.rows().pop().unwrap();
    assert_eq!((&*state, &*outcome), ("pending", "unknown"));
    id.parse().unwrap()
}

/// A test that went on would have the killed node beside the next one.
#[tokio::test(start_paused = true)]
#[should_panic(expected = "the store is still open after 10s. Handles and writers that have it: ")]
async fn a_crash_fails_the_test_when_something_keeps_the_store_of_the_node_open() {
    let (site, node) = Site::with_node().await;
    let _keeps_it_open = node.commands.clone();
    node.crash(&site).await;
}

#[tokio::test(start_paused = true)]
async fn after_a_crash_between_commit_and_write_the_claim_says_that_it_never_landed() {
    let (site, node) = Site::with_node().await;
    let claim = crashed_at(&site, node, Halt::BeforeWrite, set("a", 21.0)).await;
    assert_eq!(site.sent(), (0, 0));
    let node = site.start_node(boot("first", false)).await;
    // For all that the node knows it has sent it just before, and it is still on its way.
    let now = site.look_up(&node, claim).await;
    assert_eq!(now.state, ClaimState::Unconfirmed);
    let refused = site.claim(&node, set("b", 22.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "earlier_claim_open");
    site.pass(6 * SECOND).await;
    let over = site.look_up(&node, claim).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::WriteNotConfirmed));
    let Outcome::Failed(failed) = &over.outcome else {
        panic!("{over:?}");
    };
    let text = "it is not known whether the write was sent, and slot 8 is empty";
    assert_eq!(failed.text, text);
    // The node cannot know that any more.
    assert_eq!(over.write.sent, Sent::Unknown);
    assert_eq!(site.sent(), (0, 0));
    assert_eq!(node.commands.open_claims(), []);
    // Asking again with the same key tells the same, and writes nothing.
    let again = site.write(&node, set("a", 21.0)).await;
    assert_eq!(again.claim, Some(over));
    assert_eq!(site.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn after_a_crash_before_a_later_write_the_claim_before_is_in_force_again() {
    let (site, node) = Site::with_node().await;
    let first = site
        .claim(&node, lasting(10 * MINUTE, set("a", 20.0)))
        .await;
    let second = crashed_at(&site, node, Halt::BeforeWrite, set("b", 22.0)).await;
    let node = site.start_node(boot("first", false)).await;
    site.pass(6 * SECOND).await;
    let over = site.look_up(&node, second).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::WriteNotConfirmed));
    let now = site.look_up(&node, first.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    assert_eq!(now.hold, first.hold);
    assert_eq!(site.held().await, Some(20.0));
    site.pass_quickly(10 * MINUTE).await;
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn after_a_crash_behind_the_write_the_claim_is_in_force_and_ends_in_time() {
    let (site, node) = Site::with_node().await;
    let request = lasting(10 * MINUTE, set("a", 21.0));
    let claim = crashed_at(&site, node, Halt::AfterWrite, request).await;
    assert_eq!(site.held().await, Some(21.0));
    let node = site.start_node(boot("first", false)).await;
    let now = site.look_up(&node, claim).await;
    assert_eq!(now.outcome, Outcome::Applied);
    assert_eq!(now.state, ClaimState::Applied);
    let left = site.left(&now, "first");
    assert!(left < 10 * MINUTE - 2 * SECOND, "{left:?}");
    site.pass_quickly(left - 2 * SECOND).await;
    assert_eq!(site.held().await, Some(21.0));
    site.pass_quickly(4 * SECOND).await;
    let over = site.look_up(&node, claim).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_crash_in_the_middle_of_a_release_leaves_one_that_is_finished_after_the_start() {
    for (halt, tries) in [(Halt::BeforeRelease, 0), (Halt::AfterRelease, 1)] {
        let (site, node) = Site::with_node().await;
        let claim = site.claim(&node, set("a", 21.0)).await;
        node.halt(halt);
        let answer = tokio::spawn(node.commands.release(end_of(claim.id)));
        site.pass(SECOND).await;
        assert!(!answer.is_finished());
        node.crash(&site).await;
        assert_eq!(site.sent(), (1, tries));
        let [_, state, _, _] = site.rows().pop().unwrap();
        assert_eq!(state, "ending");

        // Another run of the boot clock changes nothing about an end that was decided.
        let node = site.start_node(boot("second", false)).await;
        assert_eq!(site.held().await, None);
        // Nobody knows whether the one that the node may have sent before it stopped is still on its way.
        let ending = site.look_up(&node, claim.id).await;
        assert!(matches!(ending.state, ClaimState::Ending { .. }));
        site.pass(IN_FLIGHT).await;
        let over = site.look_up(&node, claim.id).await;
        assert_eq!(over.state, ClaimState::Over(EndCause::Released));
        assert_eq!(over.ending.as_ref().unwrap().by, Some(claim.writer.clone()));
        assert_eq!(site.held().await, None);
        assert_eq!(site.sent(), (1, 1), "{halt:?}");
        let sent = if tries == 0 { Sent::Yes } else { Sent::Unknown };
        assert_eq!(over.release.sent, sent);
    }
}

#[tokio::test(start_paused = true)]
async fn in_another_boot_the_civil_end_decides_only_if_the_clock_was_and_is_trusted() {
    for (was_trusted, is_trusted) in [(true, true), (true, false), (false, true)] {
        let site = Site::new().await;
        let node = site.start_node(boot("first", was_trusted)).await;
        let request = lasting(30 * MINUTE, set("a", 21.0));
        let claim = site.claim(&node, request).await;
        assert_eq!(claim.hold.as_ref().unwrap().ends_at.is_some(), was_trusted);
        node.crash(&site).await;
        site.pass_quickly(10 * MINUTE).await;
        let node = site.start_node(boot("second", is_trusted)).await;
        let now = site.look_up(&node, claim.id).await;
        if was_trusted && is_trusted {
            assert_eq!(now.state, ClaimState::Applied);
            let left = site.left(&now, "second");
            assert!(left > 19 * MINUTE && left < 20 * MINUTE, "{left:?}");
            site.pass_quickly(20 * MINUTE).await;
            assert_eq!(site.held().await, None);
        } else {
            assert_eq!(now.state, ClaimState::Over(EndCause::Restarted));
            assert_eq!(site.held().await, None);
        }
        assert_eq!(site.sent(), (1, 1));
    }
}

/// The clock is 20 minutes fast at the second start. Each round it is put right one reading later, until that comes right
/// after the start has read it.
#[tokio::test(start_paused = true)]
async fn a_synchronisation_while_the_ledger_opens_lets_no_claim_be_judged_by_the_time_from_before()
{
    for readings in 1.. {
        let site = Site::new().await;
        let node = site.start_node(boot("first", true)).await;
        let claim = site
            .claim(&node, lasting(30 * MINUTE, set("a", 21.0)))
            .await;
        node.crash(&site).await;
        site.pass_quickly(MINUTE).await;
        let trust = SimulatedTrust::untrusted();
        let fast = site.clock.clock().now().civil() + 20 * MINUTE;
        site.clock.set_civil(fast);
        synchronise_after(&site, readings, &trust);
        let second = Boot {
            clock: trust.trust(),
            ..boot("second", false)
        };
        let node = site.start_node(second).await;
        assert!(trust.trust().now().is_trusted());
        let now = site.look_up(&node, claim.id).await;
        if now.state == ClaimState::Over(EndCause::Restarted) {
            assert!(
                readings > 1,
                "it never came before the start has read the clock"
            );
            break;
        }
        // It came before the start has read the clock, so nothing of the 30 minutes is lost.
        assert_eq!(now.state, ClaimState::Applied, "{readings}");
        assert_eq!(now.hold.unwrap().ends, claim.hold.as_ref().unwrap().ends);
    }
}

/// It would give the claim its whole time again at each start.
#[tokio::test(start_paused = true)]
async fn a_trusted_clock_that_is_behind_the_time_of_the_claim_lets_it_go() {
    let site = Site::new().await;
    let node = site.start_node(boot("first", true)).await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    node.crash(&site).await;
    site.pass(MINUTE).await;
    site.clock.set_civil(claim.made.at - SECOND);
    let node = site.start_node(boot("second", true)).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Restarted));
    assert_eq!(site.held().await, None);
}

#[tokio::test(start_paused = true)]
async fn what_expired_without_power_is_released_at_the_start_before_anything_new_is_written() {
    let (site, node) = Site::with_node().await;
    let expired = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
    let held = site.claim(&node, turn("b", true)).await;
    node.crash(&site).await;
    site.pass(2 * MINUTE).await;
    let before = site.wire.written().len();
    let mut settings = settings(boot("first", false));
    // Neither may be written any more. Their claims are ended all the same.
    settings.allowed = vec![fan()];
    let node = site.start_node_with(settings).await.unwrap();
    let over = site.look_up(&node, expired.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.held().await, None);
    let now = site.look_up(&node, held.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    site.write(&node, turn("c", false)).await;
    let written = site.wire.written().split_off(before);
    let objects: Vec<_> = written.iter().map(|one| (one.object, &one.value)).collect();
    let (empty, off) = (PropertyValue::Null, PropertyValue::Enumerated(0));
    let expected = [(SETPOINT.object(), &empty), (FAN.object(), &off)];
    assert_eq!(objects, expected);
}

#[tokio::test(start_paused = true)]
async fn what_somebody_wrote_while_the_node_was_away_stays() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
    node.crash(&site).await;
    let theirs = PropertyValue::Real(25.0);
    site.foreign_write(SETPOINT, 8, theirs.clone()).await;
    site.pass(2 * MINUTE).await;
    let node = site.start_node(boot("first", false)).await;
    let over = site.look_up(&node, claim.id).await;
    let replaced = ClaimState::Over(EndCause::ReplacedByAnotherWriter);
    assert_eq!(over.state, replaced);
    assert_eq!(site.slots(SETPOINT).await, [(8, theirs)]);
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn slots_of_the_nodes_levels_without_a_claim_are_listed_and_never_released() {
    let site = Site::new().await;
    for (slot, value) in [(3, 11.0), (8, 12.0), (10, 13.0), (16, 14.0)] {
        let value = PropertyValue::Real(value);
        site.foreign_write(SETPOINT, slot, value).await;
    }
    let before = site.slots(SETPOINT).await;
    for boot in [boot("first", false), boot("second", true)] {
        let node = site.start_node(boot).await;
        let found = node.commands.orphans().found;
        let found: Vec<_> = found.iter().map(|one| (one.level, one.slot)).collect();
        assert_eq!(found, [(Level::Operator, 8), (Level::Demand, 10)]);
        site.pass(10 * MINUTE).await;
        assert_eq!(site.slots(SETPOINT).await, before);
        node.crash(&site).await;
    }
    assert_eq!(site.sent(), (0, 0));
    // None that is known is not the same as none.
    site.device.stop_answering();
    let node = site.start_node(boot("second", true)).await;
    let unknown = Orphans {
        found: Vec::new(),
        not_read: vec![setpoint().id, fan().id],
    };
    assert_eq!(node.commands.orphans(), unknown);
    site.device.resume_answering();
    site.pass(MINUTE).await;
    let now = node.commands.orphans();
    assert_eq!((now.found.len(), now.not_read), (2, Vec::new()));
    site.foreign_write(SETPOINT, 8, PropertyValue::Null).await;
    site.foreign_write(SETPOINT, 10, PropertyValue::Null).await;
    site.pass(61 * SECOND).await;
    assert_eq!(node.commands.orphans(), Orphans::default());
}

#[tokio::test(start_paused = true)]
async fn a_claim_on_a_point_that_is_somewhere_else_now_is_released_where_it_was_written() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, turn("a", true)).await;
    node.crash(&site).await;
    // The ids have changed places.
    let allowed = Point {
        accepts: setpoint().accepts,
        ..fan()
    };
    let changed = CommandSettings {
        allowed: vec![allowed],
        ..settings(boot("first", false))
    };
    let node = site.start_node_on(changed, &[FAN, SETPOINT]).await;
    let node = node.unwrap();
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    let on = [(8, PropertyValue::Enumerated(1))];
    assert_eq!(site.slots(FAN).await, on);

    // To write to the new place would leave the value at the old one without a claim.
    let request = || kelva_points::command::WriteRequest {
        point: fan().id,
        ..set("b", 21.0)
    };
    let refused = site.claim(&node, request()).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "point_moved");
    assert!(why.text.contains("bacnet:1001/4:1/85"), "{}", why.text);
    assert_eq!(site.sent(), (1, 0));
    let over = site.release(&node, claim.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(site.slots(FAN).await, []);
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.sent(), (1, 1));
    // Now the new place is as good as any.
    let mut again = request();
    again.key = set("c", 0.0).key;
    let claim = site.claim(&node, again).await;
    assert_eq!(claim.outcome, Outcome::Applied);
    assert_eq!(site.held().await, Some(21.0));
}

/// To write to the new slot would leave the value in the old one, with nobody to release it.
#[tokio::test(start_paused = true)]
async fn a_claim_in_another_slot_than_its_level_has_now_is_released_there_first() {
    let (site, node) = Site::with_node().await;
    let claim = site
        .claim(&node, lasting(10 * MINUTE, set("a", 20.0)))
        .await;
    node.crash(&site).await;
    let table = LevelTable::new([7, 9, 10, 12, 13, 14, 15]).unwrap();
    let grace = PersonName::new("Grace").unwrap();
    let changed = CommandSettings {
        table: table.confirmed(grace, UNIX_EPOCH),
        ..settings(boot("first", false))
    };
    let node = site.start_node_with(changed).await.unwrap();
    let refused = site.claim(&node, set("b", 22.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "point_moved");
    let text = "this write goes to slot 9 at bacnet:1001/2:1/85, and the claim on the point is in slot 8 at \
                bacnet:1001/2:1/85: it has to be released there first";
    assert_eq!(why.text, text);
    assert_eq!(site.sent(), (1, 0));
    assert_eq!(
        site.look_up(&node, claim.id).await.state,
        ClaimState::Applied
    );
    site.release(&node, claim.id).await.unwrap();
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.sent(), (1, 1));
}

/// As when the number of the device was corrected in the settings.
#[tokio::test(start_paused = true)]
async fn a_claim_on_a_device_that_has_another_number_now_keeps_the_point_and_says_where_it_is() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, lasting(MINUTE, set("a", 20.0))).await;
    node.crash(&site).await;
    let changed = site.edit_ledger("UPDATE points_claim SET place = 'bacnet:7/2:1/85'");
    assert_eq!(changed, 1);
    let node = site.start_node(boot("first", false)).await;
    for key in ["b", "c"] {
        let refused = site.claim(&node, set(key, 22.0)).await;
        let Outcome::Refused(why) = &refused.outcome else {
            panic!("{refused:?}");
        };
        assert_eq!(why.rule.code(), "point_moved");
        assert!(why.text.contains("slot 8 at bacnet:7/2:1/85"), "{why:?}");
        // The second one comes when the claim is to end, and cannot.
        site.pass(MINUTE).await;
    }
    let now = site.look_up(&node, claim.id).await;
    assert!(matches!(now.state, ClaimState::Ending { .. }), "{now:?}");
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_claim_on_a_point_that_nobody_collects_any_more_ends_in_time() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, lasting(MINUTE, set("a", 21.0))).await;
    node.crash(&site).await;
    let nothing = CommandSettings {
        allowed: Vec::new(),
        ..settings(boot("first", false))
    };
    let node = site.start_node_on(nothing, &[]).await.unwrap();
    site.pass(MINUTE).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn settings_that_nobody_could_write_by_do_not_start() {
    let site = Site::new().await;
    let start = |allowed: Vec<Point>| {
        let settings = CommandSettings {
            allowed,
            ..settings(boot("first", false))
        };
        site.start_node_with(settings)
    };
    let twice = start(vec![setpoint(), fan(), setpoint()]).await;
    let id = setpoint().id;
    assert_eq!(twice.err(), Some(StartRefused::AllowedTwice(id)));
    let disabled = Point {
        enabled: false,
        ..setpoint()
    };
    let refused = start(vec![disabled]).await;
    assert_eq!(refused.err(), Some(StartRefused::NotWritable(id)));
}
