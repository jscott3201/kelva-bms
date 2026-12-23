//! Until v0.6 Command closes, nothing that writes goes to a device that is not on the loopback interface.
//!
//! Beside what each test looks at, the [link](crate::wire) fails every one in which a request that writes leaves for
//! another address. AIO-526 lifts the rule, and this file goes with it.

use std::net::SocketAddrV4;
use std::time::Duration;

use bacnet_types::primitives::PropertyValue;
use kelva_base::clock::Clock;
use kelva_base::id::{ClaimId, PointId};
use kelva_base::store::Store;
use kelva_base::supervision::Heartbeat;
use kelva_drivers::contract::{DeviceState, StationAddress, WriteHalf};
use kelva_points::command::{
    Claim, ClaimState, CommandPath, CommandSettings, EndCause, NodeCommands, Outcome, Refusal,
    Refused, Sent, WriteRequest,
};
use kelva_points::point::Point;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::slow_disk::Slots;
use crate::support::{
    FAN, Folder, MINUTE, Node, SECOND, SETPOINT, Site, boot, end_of, id, lasting, set, setpoint,
    settings, turn,
};
use crate::wire::{IN_FLIGHT, INSTANCE};

const ENDING: ClaimState = ClaimState::Ending {
    is_abandoned: false,
};

/// An address that no machine has (RFC 5737). It is only the name of a station on the link in memory.
fn far() -> SocketAddrV4 {
    "192.0.2.2:47808".parse().unwrap()
}

fn near() -> SocketAddrV4 {
    "127.0.0.2:47808".parse().unwrap()
}

/// The power fails, the device gets another address, and the node starts with that.
async fn restarted_at(site: &Site, node: Node, address: SocketAddrV4) -> Node {
    node.crash(site).await;
    site.link.move_device(address);
    site.start_node(boot("first", false)).await
}

fn state_of_device(node: &Node) -> DeviceState {
    node.read.health().devices[0].state
}

fn why(outcome: &Outcome) -> &Refused {
    match outcome {
        Outcome::Refused(why) => why,
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_write_to_a_device_off_loopback_is_refused_and_recorded_and_nothing_is_sent() {
    let site = Site::new().await;
    site.link.move_device(far());
    let node = site.start_node(boot("first", false)).await;
    for (number, request) in [set("a", 21.0), turn("b", true)].into_iter().enumerate() {
        let answer = site.write(&node, request.clone()).await;
        assert_eq!(why(&answer.outcome).rule, Refusal::NotOnLoopback);
        assert_eq!(why(&answer.outcome).try_again_in, None);
        assert_eq!(answer.sent, Sent::No);
        let claim = answer.claim.clone().unwrap();
        assert_eq!((claim.state, claim.hold), (ClaimState::Refused, None));
        let [recorded, state, outcome, _] = site.rows().pop().unwrap();
        assert_eq!(recorded, claim.id.to_string());
        assert_eq!((&*state, &*outcome), ("refused", "refused"));
        // The same request again is told the same.
        assert_eq!(site.write(&node, request).await, answer);
        assert_eq!(site.rows().len(), number + 1);
    }
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (0, 0));
    for point in [SETPOINT, FAN] {
        assert_eq!(site.slots(point).await, []);
    }
    // The device answers all the while.
    assert_eq!(state_of_device(&node), DeviceState::Online);

    // Back on loopback the same write goes out.
    let node = restarted_at(&site, node, near()).await;
    let claim = site.claim(&node, set("c", 21.0)).await;
    assert_eq!(claim.state, ClaimState::Applied);
    assert_eq!(site.held().await, Some(21.0));
    assert_eq!(site.sent(), (1, 0));
}

/// The node stops without a release, and the settings name another address when it starts. The device there may be
/// the same one, or one that knows nothing of the claim.
#[tokio::test(start_paused = true)]
async fn a_claim_made_on_loopback_stays_while_its_device_is_off_it_and_is_released_after() {
    for is_another in [false, true] {
        let (mut site, node) = Site::with_node().await;
        let asked = site.claim(&node, set("a", 21.0)).await.id;
        let expiring = lasting(10 * MINUTE, turn("b", true));
        let expiring = site.claim(&node, expiring).await.id;
        node.crash(&site).await;
        if is_another {
            site.exchange(INSTANCE).await;
        }
        site.link.move_device(far());
        let node = site.start_node(boot("first", false)).await;
        assert_eq!(state_of_device(&node), DeviceState::Online);
        let held = [site.slots(SETPOINT).await, site.slots(FAN).await];

        // What the device there holds decides nothing about them.
        site.pass_quickly(5 * MINUTE).await;
        for claim in [asked, expiring] {
            let now = site.look_up(&node, claim).await;
            assert_eq!(now.state, ClaimState::Unconfirmed, "{is_another}");
        }
        // Whoever releases one is told at once that it is not over.
        let before = site.now();
        let answer = site.release(&node, asked).await.unwrap();
        assert_eq!(answer.state, ENDING);
        assert!(site.now() < before.saturating_add(SECOND));
        site.pass_quickly(6 * MINUTE).await;
        let cause = |claim: Claim| claim.ending.map(|ending| ending.cause);
        for (claim, end) in [(asked, EndCause::Released), (expiring, EndCause::Expired)] {
            let now = site.look_up(&node, claim).await;
            assert_eq!((now.state, now.release_tries), (ENDING, 0));
            assert_eq!(now.release.sent, Sent::No);
            assert_eq!(cause(now), Some(end));
        }
        assert_eq!(site.sent(), (2, 0));
        assert_eq!([site.slots(SETPOINT).await, site.slots(FAN).await], held);

        // The next start has the device on loopback again.
        let node = restarted_at(&site, node, near()).await;
        site.pass(IN_FLIGHT + SECOND).await;
        for (claim, end) in [(asked, EndCause::Released), (expiring, EndCause::Expired)] {
            let over = site.look_up(&node, claim).await;
            assert_eq!(over.state, ClaimState::Over(end), "{is_another}");
        }
        // Another device has nothing to empty.
        let releases = if is_another { 0 } else { 2 };
        assert_eq!(site.sent(), (2, releases));
        for point in [SETPOINT, FAN] {
            assert_eq!(site.slots(point).await, []);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_end_that_the_address_keeps_away_is_marked_after_a_day_like_any_other() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await.id;
    let node = restarted_at(&site, node, far()).await;
    site.release(&node, claim).await.unwrap();
    site.clock.advance(23 * 60 * MINUTE);
    site.pass(MINUTE).await;
    assert_eq!(site.look_up(&node, claim).await.state, ENDING);
    site.clock.advance(60 * MINUTE);
    site.pass(MINUTE).await;
    let marked = ClaimState::Ending { is_abandoned: true };
    assert_eq!(site.look_up(&node, claim).await.state, marked);
    assert_eq!(site.sent(), (1, 0));
    assert_eq!(site.held().await, Some(21.0));
}

/// The disk fails while the claim is released, the device is lost and comes back, and the node starts again.
#[tokio::test(start_paused = true)]
async fn neither_a_disk_that_fails_nor_a_device_that_comes_back_lets_a_release_out() {
    let (site, node) = Site::with_node().await;
    let claim = site.claim(&node, set("a", 21.0)).await.id;
    let node = restarted_at(&site, node, far()).await;
    site.take_file_away();
    let answer = site.release(&node, claim).await.unwrap();
    assert_eq!((answer.state, answer.is_recorded), (ENDING, false));
    site.pass_quickly(5 * MINUTE).await;
    let answer = site.write(&node, set("b", 25.0)).await;
    assert_eq!(why(&answer.outcome).rule, Refusal::NotOnLoopback);
    site.bring_file_back(Some(&node)).await;

    site.device.stop_answering();
    site.pass_quickly(5 * MINUTE).await;
    assert_eq!(state_of_device(&node), DeviceState::Offline);
    site.device.resume_answering();
    site.pass_quickly(10 * MINUTE).await;
    assert_eq!(state_of_device(&node), DeviceState::Online);
    let now = site.look_up(&node, claim).await;
    assert_eq!((now.state, now.is_recorded), (ENDING, true));

    let node = restarted_at(&site, node, far()).await;
    site.pass_quickly(5 * MINUTE).await;
    assert_eq!(site.look_up(&node, claim).await.state, ENDING);
    assert_eq!(site.sent(), (1, 0));
    assert_eq!(site.held().await, Some(21.0));
}

#[tokio::test(start_paused = true)]
async fn a_slot_that_holds_a_value_without_a_claim_is_found_off_loopback_and_left_alone() {
    let site = Site::new().await;
    site.link.move_device(far());
    let value = PropertyValue::Real(25.0);
    site.foreign_write(SETPOINT, 8, value).await;
    let node = site.start_node(boot("first", false)).await;
    site.pass(5 * SECOND).await;
    let orphans = node.commands.orphans();
    let found: Vec<_> = orphans.found.iter().map(|orphan| orphan.point).collect();
    assert_eq!((found, orphans.not_read), (vec![id(1)], vec![]));
    assert_eq!(site.held().await, Some(25.0));
    assert_eq!(site.sent(), (0, 0));
}

/// Opens the path on a device that does at once what it is asked.
fn open(folder: &Folder, slots: &Slots) -> (JoinHandle<()>, NodeCommands, Vec<(ClaimId, PointId)>) {
    let store = Store::open(&folder.file()).unwrap();
    let points = (1..=3).map(|number| Point {
        id: id(number),
        ..setpoint()
    });
    let settings = CommandSettings {
        allowed: points.collect(),
        ..settings(boot("first", false))
    };
    let device = Box::new(slots.clone());
    let (clock, heartbeat) = (Clock::system(), Heartbeat::default());
    let (path, commands) = CommandPath::open(settings, device, &store, clock, heartbeat).unwrap();
    let off = path.claims_off_loopback();
    let path = tokio::spawn(async move { match path.run().await {} });
    (path, commands, off)
}

fn to(number: u8, key: &str) -> WriteRequest {
    WriteRequest {
        point: id(number),
        ..set(key, 21.0)
    }
}

/// Every address that is no IPv4 address on loopback, and none, with a second device that is on it.
#[tokio::test]
async fn one_device_off_loopback_or_unknown_keeps_nothing_from_the_others() {
    let octets = vec![127, 0, 0, 1, 0xBA, 0xC0];
    let addresses = [
        None,
        Some(StationAddress::Ip(far())),
        Some(StationAddress::Mac(octets)),
    ];
    for address in addresses {
        let (folder, mut slots) = (Folder::new(), Slots::default());
        let (path, commands, off) = open(&folder, &slots);
        assert_eq!(off, []);
        let mut claims = Vec::new();
        for number in 1..=3 {
            let answer = commands.write(to(number, &format!("{number}"))).await;
            assert_eq!(answer.outcome, Outcome::Applied);
            claims.push(answer.claim.unwrap().id);
        }
        path.abort();
        assert!(path.await.unwrap_err().is_cancelled());
        let place = slots.place_of(id(1)).unwrap().to_string();

        slots.elsewhere = Some((id(1), address.clone()));
        let (_path, commands, off) = open(&folder, &slots);
        assert_eq!(off, [(claims[0], id(1))], "{address:?}");
        let answer = commands.write(to(1, "again")).await;
        assert_eq!(why(&answer.outcome).rule, Refusal::NotOnLoopback);
        // The one that cannot be released is asked for first, and nobody waits for it.
        let asked = claims.iter().map(|claim| commands.release(end_of(*claim)));
        let asked: Vec<_> = asked.collect();
        for answer in asked {
            let answer = timeout(2 * SECOND, answer).await.unwrap().unwrap();
            assert_eq!(answer.state, ENDING);
        }
        assert_eq!(the_one_left(&slots).await, place, "{address:?}");
    }
}

/// Waits until all slots but one are empty, and gives that one.
async fn the_one_left(slots: &Slots) -> String {
    let held = || -> Vec<_> { slots.held.lock().unwrap().keys().cloned().collect() };
    let others_are_released = async {
        while held().len() > 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(5 * SECOND, others_are_released).await.unwrap();
    held().pop().unwrap()
}

/// The point is on a device on loopback now, and the value of its claim is still on the other one.
#[tokio::test]
async fn a_claim_is_judged_by_the_device_that_it_was_written_to_wherever_its_point_is_now() {
    let (folder, mut slots) = (Folder::new(), Slots::default());
    let (path, commands, _) = open(&folder, &slots);
    let mut claims = Vec::new();
    for number in 1..=2 {
        let answer = commands.write(to(number, &format!("{number}"))).await;
        claims.push(answer.claim.unwrap().id);
    }
    path.abort();
    assert!(path.await.unwrap_err().is_cancelled());

    slots.elsewhere = Some((id(1), Some(StationAddress::Ip(far()))));
    let left_at = slots.place_of(id(1)).unwrap().to_string();
    slots.has_moved_since = true;
    let (_path, commands, off) = open(&folder, &slots);
    assert_eq!(off, [(claims[0], id(1))]);
    let answer = commands.write(to(1, "again")).await;
    assert_eq!(why(&answer.outcome).rule, Refusal::PointMoved);
    // The one on loopback is asked for last, so its release shows that the turn of the other has passed.
    for (claim, state) in claims
        .into_iter()
        .zip([ENDING, ClaimState::Over(EndCause::Released)])
    {
        let answer = commands.release(end_of(claim)).await.unwrap();
        assert_eq!(answer.state, state);
    }
    assert_eq!(the_one_left(&slots).await, left_at);
}
