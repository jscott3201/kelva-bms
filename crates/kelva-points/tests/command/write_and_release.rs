//! A write that lands, and each way in which it ends on a device that answers.

use std::slice::from_ref;

use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_points::command::{
    Answered, AskedEnd, Boot, Claim, ClaimState, CommandSettings, EndCause, LedgerError, Level,
    Outcome, PersonName, ReleaseRefused, RequestKey, Sent, Slot, WriteRequest, Writer,
};
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::Value;
use kelva_points::text::FieldText;

use crate::support::{
    FAN, MINUTE, SECOND, SETPOINT, Site, ada, boot, end_of, lasting, set, setpoint, settings,
    synchronise_after, turn,
};

fn holds(number: f64) -> Option<Slot> {
    Some(Slot::Holds(Value::Number(number)))
}

#[tokio::test(start_paused = true)]
async fn a_write_lands_in_slot_8_and_its_end_gives_the_point_back_to_the_value_beneath() {
    let (site, node) = Site::with_node().await;
    let beneath = PropertyValue::Real(14.0);
    site.foreign_write(SETPOINT, 16, beneath.clone()).await;
    let answer = site.write(&node, lasting(MINUTE, set("a", 21.0))).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    assert_eq!(answer.sent, Sent::Yes);
    let claim = answer.claim.unwrap();
    assert_eq!(claim.state, ClaimState::Applied);
    assert!(claim.is_recorded);
    assert_eq!(claim.write.before, Some(Slot::Empty));
    assert_eq!(claim.write.after, holds(21.0));
    assert_eq!(claim.write.in_control, Some(8));
    let hold = claim.hold.as_ref().unwrap();
    assert_eq!(hold.place, "bacnet:1001/2:1/85");
    assert_eq!(hold.length, MINUTE);
    assert_eq!(hold.ends_at, None);
    let value = || site.device.value(SETPOINT);
    assert_eq!(value().await.unwrap(), PropertyValue::Real(21.0));
    let in_use = vec![(8, PropertyValue::Real(21.0)), (16, beneath.clone())];
    assert_eq!(site.slots(SETPOINT).await, in_use);
    let id = claim.id.to_string();
    let row = |state: &str, over: &str| [&id, state, "applied", over].map(str::to_owned);
    assert_eq!(site.rows(), [row("applied", "")]);

    // Up to the last second nothing changes.
    let left = site.left(&claim, "first");
    site.pass(left - SECOND).await;
    assert_eq!(site.slots(SETPOINT).await, in_use);
    site.pass(3 * SECOND).await;
    assert_eq!(site.slots(SETPOINT).await, [(16, beneath.clone())]);
    assert_eq!(value().await.unwrap(), beneath);
    assert_eq!(site.rows(), [row("over", "expired")]);
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(over.outcome, Outcome::Applied);
    assert_eq!(over.write, claim.write);
    assert_eq!(over.ending.unwrap().by, None);
    assert_eq!(over.release.sent, Sent::Yes);
    assert_eq!(over.release.before, holds(21.0));
    assert_eq!(over.release.after, Some(Slot::Empty));
    assert_eq!(over.release.in_control, Some(16));
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (1, 1));
}

/// A clock that is synchronised while the node runs counts from the next write on.
#[tokio::test(start_paused = true)]
async fn each_write_has_the_trust_in_the_clock_of_its_own_moment() {
    let site = Site::new().await;
    let clock = SimulatedTrust::untrusted();
    let settings = Boot {
        clock: clock.trust(),
        ..boot("first", false)
    };
    let node = site.start_node(settings).await;
    let mut claims = vec![site.claim(&node, set("a", 21.0)).await];
    clock.set(SimulatedTrust::trusted().trust().now());
    claims.push(site.claim(&node, set("b", 22.0)).await);
    let has_an_end = |claim: &Claim| claim.hold.as_ref().unwrap().ends_at.is_some();
    let found = claims.iter();
    let found: Vec<_> = found
        .map(|it| (it.made.clock_was_trusted, has_an_end(it)))
        .collect();
    assert_eq!(found, [(false, false), (true, true)]);
}

/// The clock is 20 minutes fast at the beginning. Each round it is put right one reading later.
#[tokio::test(start_paused = true)]
async fn a_synchronisation_anywhere_in_a_write_gives_a_time_from_before_it_no_trust() {
    let mut found = Vec::new();
    for readings in 1.. {
        let (site, trust) = (Site::new().await, SimulatedTrust::untrusted());
        let clock = trust.trust();
        let node = site.start_node(Boot {
            clock: clock.clone(),
            ..boot("first", false)
        });
        let node = node.await;
        let begins = site.clock.clock().now().civil();
        synchronise_after(&site, readings, &trust);
        let claim = site.claim(&node, set("a", 21.0)).await;
        if !clock.now().is_trusted() {
            break;
        }
        let made = &claim.made;
        let ends_at = claim.hold.as_ref().unwrap().ends_at;
        assert_eq!(ends_at.is_some(), made.clock_was_trusted, "{readings}");
        assert_eq!(made.at < begins, made.clock_was_trusted, "{readings}");
        found.push(made.clock_was_trusted);
    }
    let has_both = found.contains(&true) && found.contains(&false);
    assert!(has_both, "it came before a write and in the middle of one");
}

#[tokio::test(start_paused = true)]
async fn a_person_ends_a_write_by_its_id_and_may_ask_for_it_again() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, turn("a", true)).await;
    assert_eq!(claim.state, ClaimState::Applied);
    let on = vec![(8, PropertyValue::Enumerated(1))];
    assert_eq!(site.slots(FAN).await, on);

    let mut request = end_of(claim.id);
    request.reason = Some(FieldText::new("it is warm again"));
    let over = site.finish(node.commands.release(request.clone())).await;
    let over = over.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(over.release.before, Some(Slot::Holds(Value::Boolean(true))));
    assert_eq!(over.release.after, Some(Slot::Empty));
    let ending = over.ending.as_ref().unwrap();
    assert_eq!(ending.by, Some(ada()));
    assert_eq!(ending.reason, request.reason);
    assert_eq!(site.slots(FAN).await, []);
    assert_eq!(site.sent(), (1, 1));

    // What is over is not open any more, and nothing is sent. Its end can be looked up.
    let again = site.release(&node, claim.id).await;
    assert_eq!(again, Err(ReleaseRefused::NotOpen(claim.id)));
    assert_eq!(site.look_up(&node, claim.id).await, over);
    let unknown = kelva_base::id::ClaimId::mint(std::time::UNIX_EPOCH, [9; 10]).unwrap();
    let refused = site.release(&node, unknown).await;
    assert_eq!(refused, Err(ReleaseRefused::NotOpen(unknown)));
    let commands = node.commands.clone();
    let found: Result<Option<Claim>, LedgerError> = site
        .finish(async move { commands.claim(unknown).await })
        .await;
    assert_eq!(found, Ok(None));
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_value_of_somebody_else_in_the_slot_stays_and_the_claim_says_so() {
    let (site, node) = Site::with_node().await;
    let theirs = PropertyValue::Real(25.0);
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.foreign_write(SETPOINT, 8, theirs.clone()).await;
    let over = site.release(&node, claim.id).await.unwrap();
    let replaced = ClaimState::Over(EndCause::ReplacedByAnotherWriter);
    assert_eq!(over.state, replaced);
    assert_eq!(over.release.sent, Sent::No);
    assert_eq!(over.release.before, holds(25.0));
    assert_eq!(over.release.after, None);
    assert_eq!(site.slots(SETPOINT).await, [(8, theirs.clone())]);
    assert_eq!(site.sent(), (1, 0));
    // The slot has a value and no claim.
    let orphans = node.commands.orphans().found;
    assert_eq!(orphans.len(), 1);
    assert_eq!((orphans[0].point, orphans[0].slot), (setpoint().id, 8));
    assert_eq!(Some(orphans[0].held.clone()), holds(25.0));

    // It stands in the way of another write, for as long as it is there.
    let refused = site.claim(&node, set("b", 22.0)).await;
    let Outcome::Refused(why) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(why.rule.code(), "held_by_another_system");
    let text = "slot 8 holds 25, and the node has no claim there";
    assert_eq!(why.text, text);
    assert_eq!(refused.write.sent, Sent::No);
    assert_eq!(refused.write.before, holds(25.0));
    assert_eq!(site.sent(), (1, 0));
    site.foreign_write(SETPOINT, 8, PropertyValue::Null).await;
    let claim = site.claim(&node, set("c", 22.0)).await;
    assert_eq!(claim.outcome, Outcome::Applied);

    // A look finds it too, without anybody asking.
    site.foreign_write(SETPOINT, 8, theirs.clone()).await;
    site.pass(61 * SECOND).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, replaced);
    assert_eq!(over.release, kelva_points::command::Attempt::none(Sent::No));
    assert_eq!(site.slots(SETPOINT).await, [(8, theirs)]);
    assert_eq!(site.sent(), (2, 0));
}

#[tokio::test(start_paused = true)]
async fn a_claim_whose_value_vanished_is_lost_and_is_not_written_again() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    site.foreign_write(SETPOINT, 8, PropertyValue::Null).await;
    site.pass(61 * SECOND).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Lost));
    site.pass(5 * MINUTE).await;
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_stronger_slot_shadows_the_claim_by_name_and_the_release_empties_the_nodes_own() {
    let (site, node) = Site::with_node().await;
    let stronger = PropertyValue::Real(18.0);
    site.foreign_write(SETPOINT, 5, stronger.clone()).await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    assert_eq!(claim.outcome, Outcome::Shadowed { by: 5 });
    assert_eq!(claim.state, ClaimState::Shadowed { by: 5 });
    assert_eq!(claim.write.after, holds(21.0));
    assert_eq!(claim.write.in_control, Some(5));
    let value = site.device.value(SETPOINT).await.unwrap();
    assert_eq!(value, stronger);
    let in_use = [(5, stronger.clone()), (8, PropertyValue::Real(21.0))];
    assert_eq!(site.slots(SETPOINT).await, in_use);

    // The claim follows the device, and its outcome stays what it was.
    site.foreign_write(SETPOINT, 5, PropertyValue::Null).await;
    site.pass(61 * SECOND).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    assert_eq!(now.outcome, claim.outcome);
    site.foreign_write(SETPOINT, 5, stronger.clone()).await;
    let over = site.release(&node, claim.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(over.release.in_control, Some(5));
    assert_eq!(site.slots(SETPOINT).await, [(5, stronger)]);
}

#[tokio::test(start_paused = true)]
async fn the_node_knows_its_own_value_on_a_device_that_rounds() {
    let (site, node) = Site::with_node().await;
    site.wire.round_to(Some(0.5));
    let claim = site.claim(&node, set("a", 21.3)).await;
    assert_eq!(claim.outcome, Outcome::Applied);
    assert_eq!(claim.write.after, holds(21.5));
    assert_eq!(claim.hold.unwrap().sent, Value::Number(f64::from(21.3_f32)));
    site.pass(5 * MINUTE).await;
    let now = site.look_up(&node, claim.id).await;
    assert_eq!(now.state, ClaimState::Applied);
    let over = site.release(&node, claim.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(over.release.before, holds(21.5));
    assert_eq!(site.held().await, None);
    assert_eq!(site.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_value_that_the_device_refuses_has_failed_and_the_claim_before_it_goes_on() {
    let site = Site::new().await;
    let selector = site.device.add_mode_selector(1).await.unwrap();
    // The device has the modes 1 to 4, and nobody told the node so.
    let mode = Point {
        accepts: Accepts::Multistate { range: Some(1..=9) },
        ..setpoint()
    };
    let settings = CommandSettings {
        allowed: vec![mode],
        ..settings(boot("first", false))
    };
    let node = site.start_node_for(settings, &[selector]).await.unwrap();
    let choose = |key, mode| WriteRequest {
        value: Value::Multistate(mode),
        unit: None,
        ..set(key, 0.0)
    };
    let first = site.claim(&node, choose("a", 3)).await;
    assert_eq!(first.outcome, Outcome::Applied);
    let refused = site.claim(&node, choose("b", 7)).await;
    let Outcome::Failed(failed) = &refused.outcome else {
        panic!("{refused:?}");
    };
    assert_eq!(failed.cause, EndCause::WriteFailed);
    assert!(
        failed.text.ends_with("slot 8 holds the state 3"),
        "{}",
        failed.text
    );
    assert!(matches!(refused.write.answer, Some(Answered::Refused(_))));
    assert_eq!(refused.state, ClaimState::Over(EndCause::WriteFailed));
    assert_eq!(node.commands.open_claims(), from_ref(&first));
    let over = site.release(&node, first.id).await.unwrap();
    assert_eq!(over.state, ClaimState::Over(EndCause::Released));
    assert_eq!(over.release.before, Some(Slot::Holds(Value::Multistate(3))));
    assert_eq!(over.release.after, Some(Slot::Empty));
    assert_eq!(site.sent(), (2, 1));
}

#[tokio::test(start_paused = true)]
async fn a_later_write_takes_the_place_of_the_claim_before_without_an_empty_slot_between() {
    let (site, node) = Site::with_node().await;
    let first = site.claim(&node, set("a", 21.0)).await;
    let second = site.claim(&node, set("b", 23.0)).await;
    assert_eq!(second.outcome, Outcome::Applied);
    assert_eq!(second.replaces, Some(first.id));
    assert_eq!(second.write.before, holds(21.0));
    let first = site.look_up(&node, first.id).await;
    assert_eq!(first.state, ClaimState::Over(EndCause::Replaced));
    assert_eq!(site.sent(), (2, 0));
    assert_eq!(site.held().await, Some(23.0));
    assert_eq!(node.commands.open_claims(), [second]);
}

#[tokio::test(start_paused = true)]
async fn two_people_at_the_same_time_leave_one_value_one_claim_in_force_and_two_rows() {
    let (site, node) = Site::with_node().await;
    let first = node.commands.write(set("a", 21.0));
    let second = node.commands.write(set("b", 23.0));
    // Whoever asked later counts, whoever waits for an answer.
    let (second, first) = site
        .finish(async move { tokio::join!(second, first) })
        .await;
    let (first, second) = (first.claim.unwrap(), second.claim.unwrap());
    assert_eq!(first.outcome, Outcome::Applied);
    assert_eq!(second.outcome, Outcome::Applied);
    assert_eq!(second.replaces, Some(first.id));
    assert_eq!(site.held().await, Some(23.0));
    assert_eq!(node.commands.open_claims(), from_ref(&second));
    let rows = [
        [&first.id.to_string(), "over", "applied", "replaced"].map(str::to_owned),
        [&second.id.to_string(), "applied", "applied", ""].map(str::to_owned),
    ];
    assert_eq!(site.rows(), rows);
}

#[tokio::test(start_paused = true)]
async fn the_same_key_gives_the_same_claim_and_sends_nothing_more() {
    let (site, node) = Site::with_node().await;
    // The second comes while the first is under way.
    let first = node.commands.write(set("a", 21.0));
    let again = node.commands.write(set("a", 21.0));
    let (first, again) = site.finish(async move { tokio::join!(first, again) }).await;
    assert_eq!(first, again);
    assert_eq!(site.sent(), (1, 0));

    let other = site.write(&node, set("a", 22.0)).await;
    let Outcome::Refused(why) = &other.outcome else {
        panic!("{other:?}");
    };
    assert_eq!(why.rule.code(), "key_of_another_request");
    assert_eq!(other.sent, Sent::No);
    assert_eq!(other.claim.as_ref().unwrap().key, None);
    assert_ne!(other.claim.unwrap().id, first.claim.as_ref().unwrap().id);

    // It is remembered when the claim is over, for longer than a day and across a restart.
    let id = first.claim.unwrap().id;
    let over = site.release(&node, id).await.unwrap();
    site.clock.advance(25 * 60 * MINUTE);
    site.pass(SECOND).await;
    let again = site.write(&node, set("a", 21.0)).await;
    assert_eq!(again.claim, Some(over.clone()));
    node.crash(&site).await;
    let node = site.start_node(boot("second", true)).await;
    let again = site.write(&node, set("a", 21.0)).await;
    assert_eq!(again.claim, Some(over));
    assert_eq!(site.sent(), (1, 1));
}

/// A repeat is told its open claim without waiting for the command path, and only a repeat of the same request is.
#[tokio::test(start_paused = true)]
async fn a_repeat_finds_its_open_claim_at_once_and_only_for_the_same_request() {
    let (site, node) = Site::with_node().await;
    let commands = &node.commands;
    assert_eq!(commands.repeat_of_open(&set("a", 21.0)), None);
    site.device.answer_after(2 * SECOND);
    let first = tokio::spawn(commands.write(set("a", 21.0)));
    // The claim is stored before the device hears of it, and the device takes its time.
    site.pass_until(SECOND / 20, || commands.open_claims().len() == 1)
        .await;
    let repeat = commands.repeat_of_open(&set("a", 21.0)).unwrap();
    let claim = repeat.claim.clone().unwrap();
    assert_eq!(repeat.outcome, Outcome::Unknown);
    assert_eq!(claim.state, ClaimState::Pending);
    assert_eq!(repeat.sent, claim.write.sent);
    // Every other request is the command path's to decide.
    let same_but = |change: fn(&mut WriteRequest)| {
        let mut request = set("a", 21.0);
        change(&mut request);
        request
    };
    for other in [
        set("a", 22.0),
        same_but(|request| request.reason = FieldText::new("the room is too warm")),
        same_but(|request| {
            request.writer = Writer::PersonAsNamed(PersonName::new("Grace").unwrap());
        }),
        same_but(|request| request.level = Level::Demand),
        same_but(|request| request.unit = None),
        same_but(|request| {
            let (unit, scale) = (Unit::DegreesCelsius, Scale::Difference);
            request.unit = Some(PointUnit { unit, scale });
        }),
        same_but(|request| {
            let (unit, scale) = (Unit::DegreesFahrenheit, Scale::Absolute);
            request.unit = Some(PointUnit { unit, scale });
        }),
        lasting(MINUTE, set("a", 21.0)),
        turn("a", true),
        set("b", 21.0),
    ] {
        assert_eq!(commands.repeat_of_open(&other), None, "{other:?}");
    }
    assert!(site.sent().0 <= 1);

    let first = site.finish(async move { first.await.unwrap() }).await;
    assert_eq!(first.outcome, Outcome::Applied);
    // It answers what the command path answers, and sends nothing for it.
    let repeat = commands.repeat_of_open(&set("a", 21.0));
    let again = site.write(&node, set("a", 21.0)).await;
    assert_eq!(repeat, Some(again.clone()));
    assert_eq!(again, first);
    assert_eq!(site.sent(), (1, 0));

    // A claim that was refused, and one that is over, are never open: the command path answers for them. That
    // holds while the disk does not have them yet, and memory still does.
    let refused = site.write(&node, set("r", 99.0)).await;
    assert!(
        matches!(refused.outcome, Outcome::Refused(_)),
        "{refused:?}"
    );
    assert_eq!(commands.repeat_of_open(&set("r", 99.0)), None);
    site.take_file_away();
    let over = site.release(&node, claim.id).await.unwrap();
    assert!(!over.is_open() && !over.is_recorded, "{over:?}");
    assert_eq!(commands.repeat_of_open(&set("a", 21.0)), None);
    let again = site.write(&node, set("a", 21.0)).await;
    assert_eq!(again.claim, Some(over));
    site.bring_file_back(Some(&node)).await;
    assert_eq!(site.sent(), (1, 1));
}

/// Memory still shows the claim open once the command path has ended, and nobody keeps it any more.
#[tokio::test(start_paused = true)]
async fn a_repeat_finds_no_claim_once_the_command_path_has_ended() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await;
    let commands = node.commands.clone();
    assert!(commands.repeat_of_open(&set("a", 21.0)).is_some());
    let _driver = node.end_the_path(&site).await;
    let open = commands.open_claims();
    assert!(open.iter().any(|open| open.id == claim.id), "{open:?}");
    assert_eq!(commands.repeat_of_open(&set("a", 21.0)), None);
    let answer = site.finish(commands.write(set("a", 21.0))).await;
    assert_eq!((answer.outcome, answer.claim), (Outcome::Unknown, None));
    assert_eq!(site.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn whoever_hangs_up_takes_nothing_back() {
    let (site, node) = Site::with_node().await;
    drop(node.commands.write(lasting(MINUTE, set("a", 21.0))));
    let abandoned = tokio::spawn(node.commands.write(turn("b", true)));
    tokio::task::yield_now().await;
    abandoned.abort();
    site.pass(5 * SECOND).await;
    assert_eq!(site.held().await, Some(21.0));
    assert_eq!(node.commands.open_claims().len(), 2);
    let found = site.write(&node, lasting(MINUTE, set("a", 21.0))).await;
    assert_eq!(found.outcome, Outcome::Applied);
    assert_eq!(site.sent(), (2, 0));
    drop(node.commands.release(end_of(found.claim.unwrap().id)));
    site.pass(5 * SECOND).await;
    assert_eq!(site.held().await, None);

    // Nobody can ask any more, and the node still ends what it began.
    let claim = site.claim(&node, lasting(MINUTE, set("c", 21.0))).await;
    assert_eq!(claim.state, ClaimState::Applied);
    let _running = node.without_callers();
    site.pass(MINUTE + SECOND).await;
    assert_eq!(site.held().await, None);
}

#[tokio::test(start_paused = true)]
async fn ends_come_by_the_boot_clock_whatever_the_civil_clock_does() {
    let (site, node) = Site::with_node().await;
    let mut until = set("a", 21.0);
    until.end = AskedEnd::At(site.date() + 30 * MINUTE);
    until.key = RequestKey::new("until").unwrap();
    let claim = site.claim(&node, until).await;
    let length = claim.hold.as_ref().unwrap().length;
    assert!((30 * MINUTE - SECOND..=30 * MINUTE).contains(&length));
    site.pass_quickly(10 * MINUTE).await;
    // The first time sync after a cold start.
    let years = 3 * 365 * 24 * 60 * MINUTE;
    site.clock.set_civil(site.date() + years);
    site.pass_quickly(10 * MINUTE).await;
    assert_eq!(site.held().await, Some(21.0));
    site.clock.set_civil(site.date() - 2 * years);
    site.pass_quickly(9 * MINUTE).await;
    assert_eq!(site.held().await, Some(21.0));
    site.pass_quickly(2 * MINUTE).await;
    assert_eq!(site.held().await, None);
}

#[tokio::test(start_paused = true)]
async fn a_confirmed_loss_of_ten_minutes_leaves_twenty_of_thirty() {
    let (site, node) = Site::with_node().await;
    let claim = site
        .claim(&node, lasting(30 * MINUTE, set("a", 21.0)))
        .await;
    let lost = |length| {
        let commands = node.commands.clone();
        site.finish(async move { commands.time_was_lost(length).await })
    };
    let before = site.left(&claim, "first");
    lost(10 * MINUTE).await.unwrap();
    let now = site.look_up(&node, claim.id).await;
    let left = site.left(&now, "first");
    let passed = before - left - 10 * MINUTE;
    assert!(passed < SECOND, "{passed:?}");
    assert_eq!(now.hold.as_ref().unwrap().length, 30 * MINUTE);
    site.pass_quickly(left - 2 * SECOND).await;
    assert_eq!(site.held().await, Some(21.0));
    site.pass_quickly(5 * SECOND).await;
    assert_eq!(site.held().await, None);

    // More than is left ends it at once.
    let claim = site.claim(&node, set("b", 21.0)).await;
    lost(24 * 60 * MINUTE).await.unwrap();
    site.pass(3 * SECOND).await;
    let over = site.look_up(&node, claim.id).await;
    assert_eq!(over.state, ClaimState::Over(EndCause::Expired));
    assert_eq!(site.held().await, None);
}
