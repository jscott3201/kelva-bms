//! A point whose slots are at another place than at the last look for losses: on another device, at another object, or
//! at a device that has the name now. Nothing is known of the slots there before they are read there.
//!
//! The BACnet driver has one device, so only another object can happen on it.

use kelva_base::id::ClaimId;
use kelva_points::command::{
    AskedEnd, ClaimState, EndCause, NodeCommands, Outcome, RequestKey, Slot, WriteRequest,
};
use kelva_points::sample::Value;

use crate::slow_disk::request;
use crate::support::{SECOND, end_of, id};
use crate::two_devices::{A_WHILE, APPLIED, Building, Call, IN_DOUBT, State, place, states};

/// A building with a node that may write to the point 1 and has read its slot on the first device, and then `has_claim`
/// there. Something else holds 21, the value of the claim, in the slot on the second device that goes by this number.
async fn with_one_point(has_claim: bool) -> (Building, NodeCommands, Option<ClaimId>) {
    let building = Building::new();
    building.devices.put(&place(1, 2), 21.0);
    let (commands, _) = building.start(&[1]);
    building.pass(A_WHILE).await;
    let mut claim = None;
    if has_claim {
        let write = commands.write(request(1, AskedEnd::After(60 * SECOND)));
        let answer = building.answer(write).await;
        assert_eq!(answer.outcome, Outcome::Applied);
        claim = answer.claim.map(|claim| claim.id);
        building.pass(A_WHILE).await;
        assert_eq!(states(&commands), [APPLIED]);
    }
    assert!(commands.orphans().found.is_empty());
    building.devices.looked_at();
    (building, commands, claim)
}

/// What is listed as left in the slots of the point 1, without a claim.
fn left(commands: &NodeCommands) -> Vec<Slot> {
    let found = commands.orphans().found.into_iter();
    let found = found.inspect(|orphan| assert_eq!(orphan.point, id(1)));
    found.map(|orphan| orphan.held).collect()
}

/// No slot was on the second device before, and no point at the object 4 of the first.
#[tokio::test(start_paused = true)]
async fn a_slot_that_comes_to_another_place_is_read_there_once_and_what_is_left_there_is_listed() {
    for (at, is_lost, has_claim) in [
        ((1, 2), true, false),
        ((1, 2), false, false),
        ((4, 1), false, false),
        ((1, 2), true, true),
        ((1, 2), false, true),
    ] {
        let case = format!("to {at:?}, lost: {is_lost}, from a claim: {has_claim}");
        let (building, commands, claim) = with_one_point(has_claim).await;
        building.devices.put(&place(at.0, at.1), 19.0);
        building.devices.state().moved.insert(1, at);
        if is_lost {
            building.devices.state().lose(at.1, 1);
        }
        if let Some(claim) = claim {
            // Its slot stays where it was written, and is not read for the move.
            building.pass(A_WHILE).await;
            assert!(building.devices.looked_at().is_empty(), "{case}");
            let ended = building.answer(commands.release(end_of(claim))).await;
            let released = ClaimState::Over(EndCause::Released);
            assert_eq!(ended.unwrap().state, released, "{case}");
        }
        building.pass(A_WHILE).await;
        let there = [place(at.0, at.1).to_string()];
        assert_eq!(building.devices.looked_at(), there, "{case}");
        assert_eq!(left(&commands), [Slot::Holds(Value::Number(19.0))]);
        building.pass(A_WHILE).await;
        assert!(building.devices.looked_at().is_empty(), "{case}");
    }
}

/// The point leaves after the look for losses, and is back while the driver reads. A claim goes by the name of its device.
#[tokio::test(start_paused = true)]
async fn a_read_at_a_place_where_the_point_was_for_a_moment_leaves_the_slot_to_be_read() {
    for (has_claim, has_value, at) in [
        (false, false, (1, 2)),
        (false, false, (4, 1)),
        (false, true, (1, 2)),
        (true, true, (1, 2)),
    ] {
        let (building, commands, _) = with_one_point(has_claim).await;
        if !has_value {
            building.devices.slots.held.lock().unwrap().clear();
        }
        building.devices.state().lose(1, 1);
        building.devices.then(Call::MayWrite(1), move |state| {
            state.moved.insert(1, at);
            state.are_swapped = has_claim;
        });
        building.devices.then(Call::Inspect, |state| {
            state.moved.clear();
            state.are_swapped = false;
        });
        building.pass(A_WHILE).await;
        let both = [place(1, 1), place(at.0, at.1)].map(|place| place.to_string());
        let case = format!("at {at:?}, claim: {has_claim}, value: {has_value}");
        assert_eq!(building.devices.looked_at(), both, "{case}");
        let expected: &[_] = if has_claim { &[APPLIED] } else { &[] };
        assert_eq!(states(&commands), expected);
        assert!(left(&commands).is_empty());
    }
}

/// The driver says that it has released the claim, and what the claim wrote is still on the first device.
#[tokio::test(start_paused = true)]
async fn a_release_where_the_name_was_for_a_moment_leaves_the_slot_to_be_read_and_its_value_is_listed()
 {
    let (building, commands, claim) = with_one_point(true).await;
    building
        .devices
        .then(Call::MayWrite(1), |state| state.are_swapped = true);
    building
        .devices
        .then(Call::Release, |state| state.are_swapped = false);
    let release = commands.release(end_of(claim.unwrap()));
    let ended = building.answer(release).await.unwrap();
    assert_eq!(ended.state, ClaimState::Over(EndCause::Released));
    building.pass(A_WHILE).await;
    assert!(building.devices.is_through());
    assert_eq!(building.devices.looked_at(), [place(1, 1).to_string()]);
    assert_eq!(left(&commands), [Slot::Holds(Value::Number(21.0))]);
}

/// The claim is over then, because the other device does not have its value. What it left is found where it is.
#[tokio::test(start_paused = true)]
async fn a_claim_is_in_doubt_until_it_is_read_at_the_device_that_has_the_name_of_its_own_now() {
    let (building, commands, _) = with_one_point(true).await;
    building.devices.put(&place(1, 2), 19.0);
    building.devices.state().are_swapped = true;
    building.until_it_looks().await;
    assert_eq!(states(&commands), [IN_DOUBT]);
    assert_eq!(building.devices.looked_at(), [place(1, 2).to_string()]);
    building.pass(A_WHILE).await;
    assert!(states(&commands).is_empty());
    assert_eq!(building.devices.looked_at(), [place(1, 1).to_string()]);
    assert_eq!(left(&commands), [Slot::Holds(Value::Number(21.0))]);
}

/// This holds one reading of the rule for a slot that comes to another place. The order was made at the place that the
/// slot keeps, so the slot is known when the call ends. It is unread from the next look on, which finds another place.
#[tokio::test(start_paused = true)]
async fn what_the_driver_reports_counts_also_when_the_place_changes_while_the_order_is_at_the_device()
 {
    for call in [Call::Apply, Call::Release] {
        let (building, commands, claim) = with_one_point(call == Call::Release).await;
        building
            .devices
            .then(call, |state| state.are_swapped = true);
        let (state, reads) = if let Some(claim) = claim {
            let ended = building.answer(commands.release(end_of(claim))).await;
            (ended.unwrap().state, place(1, 1))
        } else {
            let write = commands.write(request(1, AskedEnd::Default));
            let answer = building.answer(write).await;
            assert_eq!(answer.outcome, Outcome::Applied);
            (answer.claim.unwrap().state, place(1, 2))
        };
        let expected = match call {
            Call::Release => ClaimState::Over(EndCause::Released),
            _ => APPLIED,
        };
        assert_eq!(state, expected);
        building.until_it_looks().await;
        let in_doubt: &[_] = if claim.is_some() { &[] } else { &[IN_DOUBT] };
        assert_eq!(states(&commands), in_doubt);
        building.pass(A_WHILE).await;
        assert_eq!(building.devices.looked_at(), [reads.to_string()]);
        assert!(left(&commands).is_empty());
    }
}

/// The look for losses of the order comes after it has its place. What the order writes at the first device is where its
/// claim is. When the other device has the point and the name by then, the claim is there for the node, and nothing but
/// the place of the order tells that its slot was not read.
#[tokio::test(start_paused = true)]
async fn a_claim_is_in_doubt_at_the_next_look_when_its_order_went_to_a_place_that_the_slot_had_left()
 {
    type Change = fn(&mut State);
    let moves: Change = |state| _ = state.moved.insert(1, (1, 2));
    let moves_with_the_name: Change = |state| {
        state.moved.insert(1, (1, 2));
        state.are_swapped = true;
    };
    for (change, on) in [(moves, 1), (moves_with_the_name, 2)] {
        let (building, commands, _) = with_one_point(false).await;
        building.devices.then(Call::AsSent, change);
        building.devices.then(Call::Apply, |state| state.lose(1, 1));
        let write = commands.write(request(1, AskedEnd::Default));
        let answer = building.answer(write).await;
        assert_eq!(answer.outcome, Outcome::Applied);
        assert_eq!(answer.claim.unwrap().state, APPLIED);
        building.until_it_looks().await;
        assert_eq!(states(&commands), [IN_DOUBT]);
        building.pass(A_WHILE).await;
        assert_eq!(building.devices.looked_at(), [place(1, on).to_string()]);
        assert_eq!(states(&commands), [APPLIED]);
    }
}

/// The write itself ends the claim before it, at the first object, and then goes to where the point is. What a later read
/// finds there tells what the device has made of 21, as it does when the point has not moved.
#[tokio::test(start_paused = true)]
async fn a_rounded_value_of_a_write_at_another_place_has_a_claim_that_ends_it_also_when_its_read_got_lost()
 {
    for at in [(1, 1), (4, 1), (1, 2)] {
        let building = Building::new();
        let (commands, _) = building.start(&[1]);
        let first = request(1, AskedEnd::After(5 * SECOND));
        let outcome = building.write(&commands, first).await;
        assert_eq!(outcome, Outcome::Applied);
        building.devices.state().keeps_all = true;
        building.pass(7 * SECOND).await;
        assert_ne!(states(&commands), [APPLIED]);

        building.devices.state().keeps_all = false;
        building.devices.state().moved.insert(1, at);
        building.devices.state().rounds_unseen = true;
        let second = WriteRequest {
            key: RequestKey::new("second").unwrap(),
            ..request(1, AskedEnd::Default)
        };
        let answer = building.answer(commands.write(second)).await;
        assert_eq!(answer.outcome, Outcome::Unknown, "{at:?}");
        building.pass(A_WHILE).await;
        assert_eq!(states(&commands), [APPLIED], "{at:?}");
        assert!(left(&commands).is_empty(), "{at:?}");
        let release = commands.release(end_of(answer.claim.unwrap().id));
        building.answer(release).await.unwrap();
        building.pass(A_WHILE).await;
        let held = building.devices.slots.held.lock().unwrap().clone();
        assert!(held.is_empty(), "{at:?}: {held:?}");
    }
}

/// The slot is known at the second device, and another system has 19 there. For a moment the point and the name are at the
/// first device, and an order takes its place there. Its read after the write gets lost, so the node does not know what
/// the first device made of 21. It was not 19: to take that as its own would empty the slot of the other system later.
#[tokio::test(start_paused = true)]
async fn a_number_at_the_device_that_has_the_name_now_is_not_taken_for_what_another_made_of_the_write()
 {
    let moves_with_the_name = |state: &mut State| {
        state.moved.insert(1, (1, 2));
        state.are_swapped = true;
    };
    let (building, commands, _) = with_one_point(false).await;
    building.devices.put(&place(1, 2), 19.0);
    moves_with_the_name(&mut building.devices.state());
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), [place(1, 2).to_string()]);

    building.devices.state().moved.clear();
    building.devices.state().are_swapped = false;
    building.devices.state().rounds_unseen = true;
    building.devices.then(Call::AsSent, moves_with_the_name);
    let write = commands.write(request(1, AskedEnd::Default));
    let outcome = building.answer(write).await.outcome;
    assert_eq!(outcome, Outcome::Unknown);
    building.pass(A_WHILE).await;
    assert!(states(&commands).is_empty());
    let held = building.devices.slots.held.lock().unwrap().clone();
    let held: Vec<_> = held.into_keys().collect();
    let both = [place(1, 1), place(1, 2)].map(|place| place.to_string());
    assert_eq!(held, both, "the order went to the first device");
    assert_eq!(left(&commands), [Slot::Holds(Value::Number(19.0))]);
}

#[tokio::test(start_paused = true)]
async fn a_loss_of_a_device_without_a_slot_costs_a_claim_that_is_made_there_later_no_read() {
    for is_lost in [false, true] {
        let (building, commands, _) = with_one_point(false).await;
        building.devices.state().moved.insert(1, (1, 2));
        building.pass(A_WHILE).await;
        if is_lost {
            building.devices.state().lose(1, 1);
        }
        building.pass(A_WHILE).await;
        building.devices.state().moved.clear();
        building.devices.looked_at();
        let outcome = building
            .write(&commands, request(1, AskedEnd::Default))
            .await;
        assert_eq!(outcome, Outcome::Applied);
        building.pass(A_WHILE).await;
        assert!(building.devices.looked_at().is_empty(), "{is_lost}");
        assert_eq!(states(&commands), [APPLIED]);
    }
}
