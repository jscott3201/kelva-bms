//! Two devices on one driver, which counts the losses of each: what one loses is no matter of the other.
//!
//! The points 1 and 2 are on the first device, 3 and 4 on the second, and the odd ones have a claim.

use std::collections::BTreeSet;

use kelva_points::command::{AskedEnd, ClaimState, Outcome, RequestKey, WriteRequest};

use crate::slow_disk::request;
use crate::support::{SECOND, id};
use crate::two_devices::{
    A_WHILE, APPLIED, Building, Call, IN_DOUBT, claims, device, place, run, states,
};

/// The places of the points of `devices`, sorted.
fn places_on(devices: &[u8]) -> Vec<String> {
    let points = [(1, 1), (2, 1), (3, 2), (4, 2)].into_iter();
    let points = points.filter(|(_, on)| devices.contains(on));
    points.map(|(at, on)| place(at, on).to_string()).collect()
}

/// A link that fails is a loss of both.
#[tokio::test(start_paused = true)]
async fn a_loss_puts_the_claims_on_its_device_alone_in_doubt_and_has_its_slots_read_again_once() {
    for (lost, times) in [(&[1][..], 1), (&[2], 1), (&[1, 2], 1), (&[1], 2), (&[2], 2)] {
        let case = format!("{lost:?} lost {times} times");
        let (building, commands, _path) = Building::with_claims().await;
        let before = claims(&commands);
        for device in lost {
            building.devices.state().lose(*device, times);
        }
        building.until_it_looks().await;
        for ((claim, before), on) in claims(&commands).iter().zip(&before).zip([1, 2]) {
            if lost.contains(&on) {
                assert_eq!(claim.state, IN_DOUBT, "{case}");
            } else {
                assert_eq!(claim, before, "{case}");
            }
        }
        building.pass(A_WHILE).await;
        assert_eq!(building.devices.looked_at(), places_on(lost), "{case}");
        assert_eq!(states(&commands), [APPLIED, APPLIED], "{case}");
        // It was heard, and it is not heard again. The path looks at each claim every minute in any case.
        building.pass(A_WHILE).await;
        assert!(building.devices.looked_at().is_empty(), "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn while_one_device_is_away_the_other_is_written_to_and_nothing_there_is_read_again() {
    let (building, commands, _path) = Building::with_claims().await;
    building.devices.state().away.push(1);
    building.devices.state().lose(1, 1);
    building.pass(A_WHILE).await;
    assert_eq!(states(&commands), [IN_DOUBT, APPLIED]);
    let outcome = building
        .write(&commands, request(4, AskedEnd::Default))
        .await;
    assert_eq!(outcome, Outcome::Applied);
    assert_eq!(states(&commands), [IN_DOUBT, APPLIED, APPLIED]);
    assert!(building.devices.looked_at().is_empty());

    // It comes back with the slots that it had, and one more that nobody has a claim for.
    building.devices.put(&place(2, 1), 19.0);
    building.devices.state().away.clear();
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1]));
    assert_eq!(states(&commands), [APPLIED, APPLIED, APPLIED]);
    let orphans = commands.orphans().found;
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].point, id(2));
}

/// The driver goes on while the path looks at one slot after the other.
#[tokio::test(start_paused = true)]
async fn a_loss_while_the_path_asks_about_the_devices_is_heard_by_every_slot_at_the_next_look() {
    for lost in [1, 2] {
        let (building, commands, _path) = Building::with_claims().await;
        let call = Call::MayWrite(lost);
        building
            .devices
            .then(call, move |state| state.lose(lost, 1));
        building.pass(2 * A_WHILE).await;
        assert!(building.devices.is_through());
        assert_eq!(building.devices.looked_at(), places_on(&[lost]));
        assert_eq!(states(&commands), [APPLIED, APPLIED]);
    }
}

/// The counts are above zero by then. Every slot is read after a start in any case, so what shows that a loss this early
/// is heard by its count is that the path has asked for the counts when it opened.
#[tokio::test(start_paused = true)]
async fn a_path_that_opens_takes_the_counts_and_reads_every_slot_once_after_a_loss_before_its_first_look()
 {
    let (building, commands, path) = Building::with_claims().await;
    building.devices.state().lose(1, 3);
    building.devices.state().lose(2, 3);
    path.abort();
    assert!(path.await.unwrap_err().is_cancelled());
    drop(commands);
    building.devices.state().counted.clear();

    let (path, commands) = building.open(&[1, 2, 3, 4]);
    let counted = building.devices.state().counted.clone();
    assert_eq!(counted, BTreeSet::from([device(1), device(2)]));
    building.devices.state().lose(1, 1);
    let _path = run(path);
    building.pass(2 * A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1, 2]));
    assert_eq!(states(&commands), [APPLIED, APPLIED]);
}

/// The settings name the first device no more.
#[tokio::test(start_paused = true)]
async fn a_claim_on_a_device_that_the_driver_does_not_have_stays_as_it_is_whatever_the_other_loses()
{
    let (building, commands, path) = Building::with_claims().await;
    path.abort();
    assert!(path.await.unwrap_err().is_cancelled());
    drop(commands);
    building.devices.state().unknown = Some(1);
    let (commands, _path) = building.start(&[3, 4]);
    building.pass(A_WHILE).await;
    let before = claims(&commands);
    assert_eq!(states(&commands), [IN_DOUBT, APPLIED]);
    building.devices.looked_at();
    building.devices.state().lose(2, 1);
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[2]));
    assert_eq!(claims(&commands)[0], before[0]);
}

/// It was lost before, which is no matter of this path.
#[tokio::test(start_paused = true)]
async fn a_device_that_the_driver_has_only_later_is_read_once_and_each_loss_from_then_on_is_heard()
{
    let building = Building::new();
    building.devices.state().unknown = Some(1);
    building.devices.state().lose(1, 4);
    let (_commands, _path) = building.start(&[1, 2, 3, 4]);
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[2]));
    building.devices.state().unknown = None;
    building.pass(2 * A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1]));
    building.devices.state().lose(1, 1);
    building.pass(A_WHILE).await;
    assert_eq!(building.devices.looked_at(), places_on(&[1]));
}

/// The value of the earlier claim is on the first device, and its release is done by the write itself, which goes to the
/// second. That one was lost since the point was there before. The write reads its slot, so without another loss nothing
/// else has to.
#[tokio::test(start_paused = true)]
async fn a_claim_hears_of_the_losses_of_its_device_from_its_write_on_also_when_its_point_has_moved()
{
    for is_lost in [false, true] {
        let building = Building::new();
        let (commands, _path) = building.start(&[1]);
        building.devices.state().moved.insert(1, (1, 2));
        building.pass(A_WHILE).await;
        building.devices.state().moved.clear();
        let first = request(1, AskedEnd::After(5 * SECOND));
        let outcome = building.write(&commands, first).await;
        assert_eq!(outcome, Outcome::Applied);
        building.devices.state().lose(2, 4);
        building.devices.state().moved.insert(1, (1, 2));
        building.devices.state().keeps_all = true;
        building.pass(7 * SECOND).await;
        let ending = ClaimState::Ending {
            is_abandoned: false,
        };
        assert_eq!(states(&commands), [ending]);

        building.devices.state().keeps_all = false;
        if is_lost {
            building.devices.then(Call::Apply, |state| state.lose(2, 1));
        }
        building.devices.looked_at();
        let second = WriteRequest {
            key: RequestKey::new("second").unwrap(),
            ..request(1, AskedEnd::Default)
        };
        let outcome = building.write(&commands, second).await;
        assert_eq!(outcome, Outcome::Applied);
        building.pass(A_WHILE).await;
        let second = is_lost.then(|| place(1, 2).to_string());
        let second: Vec<_> = second.into_iter().collect();
        assert_eq!(building.devices.looked_at(), second, "{is_lost}");
        assert_eq!(states(&commands), [APPLIED]);
    }
}
