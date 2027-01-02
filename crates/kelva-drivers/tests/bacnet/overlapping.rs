//! Calls that run beside each other while another device comes or goes.

use std::sync::Arc;

use kelva_bench_device::{InMemoryLink, SimulatedDevice};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, Covers, DeviceState, DownReason, Exchange, Operation, Outcome, ScanScope,
    Update, Updates, WriteBlocked,
};

use crate::support::{
    Bench, INSTANCE, SECOND, device_id, downs, i_am, inputs, person, point, samples, waiting,
};

/// The distance between two requests of the node. A request is answered at once, so in between none is
/// under way.
const GAP: std::time::Duration = std::time::Duration::from_millis(100);

fn may_write(bench: &Bench) -> Result<(), WriteBlocked> {
    bench.write.may_write(device_id())
}

/// A bench with regular reads a minute apart.
async fn minutely() -> (Bench, SimulatedDevice) {
    let limits = Limits {
        poll_interval: 60 * SECOND,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    // The regular reads are due at whole minutes from here.
    bench.settle().await;
    (bench, device)
}

/// A device that reads one property at a time, and so many points of it that were read once. A regular
/// read of the first four has just begun, and the configured device has said that it is there.
///
/// The read takes 14 requests: the name, three properties of each point, and the name again.
async fn in_the_middle_of_a_long_read(points: u8) -> (Bench, SimulatedDevice, Updates) {
    let (bench, device) = minutely().await;
    device.refuse_multiple();
    let mut updates = bench.read.watch(inputs(points)).unwrap();
    bench.pass(30 * SECOND).await;
    assert_eq!(samples(&mut updates).await.len(), usize::from(points));
    assert_eq!(may_write(&bench), Ok(()));
    let before = bench.link.sent_by_node().len();
    while bench.link.sent_by_node().len() < before + 3 {
        bench.pass(GAP / 2).await;
    }
    (bench, device, updates)
}

/// Another device, or the one that was configured, in the place of the one there. It reads one
/// property at a time too.
async fn comes(bench: &Bench, instance: u32) -> SimulatedDevice {
    let device = bench.start_device(instance).await;
    device.refuse_multiple();
    device
}

/// The records of regular reads after the first one.
fn later_reads(bench: &Bench) -> Vec<Arc<Exchange>> {
    let is_regular = |one: &Arc<Exchange>| one.operation == Some(Operation::Poll);
    bench
        .exchanges()
        .into_iter()
        .filter(is_regular)
        .skip(1)
        .collect()
}

/// Lets time pass until the long read has ended, with `check` at every step.
async fn until_the_long_read_ends(bench: &Bench, check: impl Fn()) -> Arc<Exchange> {
    for _ in 0..200 {
        check();
        if let Some(read) = later_reads(bench).pop() {
            return read;
        }
        bench.pass(GAP / 2).await;
    }
    panic!("it does not end");
}

#[tokio::test(start_paused = true)]
async fn a_regular_read_that_began_before_another_device_was_found_brings_nothing_back() {
    for is_back in [false, true] {
        // More than one call takes. The round ends with the first, so the second does not ask at once
        // whether the device is back.
        let (bench, _device, mut updates) = in_the_middle_of_a_long_read(8).await;
        let _other = comes(&bench, INSTANCE + 1).await;
        let now = bench.read.read_now(&[point(1)], Cause::CommandAuthority);
        let (met, ()) = tokio::join!(now, bench.pass(SECOND));
        assert_eq!(met, Err(CallError::WrongDevice));
        assert!(later_reads(&bench).is_empty());
        let lost = downs(&mut updates).await;
        assert_eq!(lost.len(), 8);
        assert!(lost.iter().all(|down| down.reason == DownReason::Replaced));

        // The long read sees the configured device at its end too, if that one is back by then. It
        // has values of the other one all the same.
        let _again = if is_back {
            Some(comes(&bench, INSTANCE).await)
        } else {
            None
        };
        let is_replaced = || {
            assert_eq!(bench.device().state, DeviceState::Replaced);
            assert_eq!(bench.device().points_down, 8);
            assert_eq!(may_write(&bench), Err(WriteBlocked::Replaced));
        };
        let read = until_the_long_read_ends(&bench, is_replaced).await;
        let outcome = if is_back {
            // The device has the first of the points only.
            Outcome::AnsweredInPart { problems: 3 }
        } else {
            Outcome::WrongDevice
        };
        assert_eq!(read.outcome, outcome);
        for _ in 0..50 {
            bench.pass(SECOND).await;
            is_replaced();
        }
        assert_eq!(waiting(&mut updates).await, []);
        assert_eq!(bench.device().replacements, 1);

        // The next one began after it.
        bench.pass(20 * SECOND).await;
        assert_eq!(may_write(&bench).is_ok(), is_back);
        let found = samples(&mut updates).await;
        assert_eq!(found.len(), if is_back { 8 } else { 0 });
    }
}

#[tokio::test(start_paused = true)]
async fn another_device_that_comes_in_the_middle_of_a_long_read_is_found_at_its_end() {
    let (bench, _device, mut updates) = in_the_middle_of_a_long_read(4).await;
    let _other = comes(&bench, INSTANCE + 1).await;
    let read = until_the_long_read_ends(&bench, || {}).await;
    assert_eq!(read.outcome, Outcome::WrongDevice);
    assert!(
        matches!(read.covers, Covers::Call { requests: 14, .. }),
        "{read:?}"
    );
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 4);
    assert!(lost.iter().all(|down| down.reason == DownReason::Replaced));
    assert_eq!(may_write(&bench), Err(WriteBlocked::Replaced));
}

#[tokio::test(start_paused = true)]
async fn a_long_read_whose_end_does_not_show_who_is_there_gives_no_value() {
    let (bench, device, mut updates) = in_the_middle_of_a_long_read(4).await;
    let before = bench.link.sent_by_node().len();
    // Everything is answered but the last question.
    while bench.link.sent_by_node().len() < before + 10 {
        bench.pass(GAP / 2).await;
    }
    device.stop_answering();
    let read = until_the_long_read_ends(&bench, || {}).await;
    assert_eq!(read.outcome, Outcome::NoAnswer);
    assert!(
        matches!(read.covers, Covers::Call { requests: 14, .. }),
        "{read:?}"
    );
    assert_eq!(waiting(&mut updates).await, []);
    assert_eq!(bench.device().missed, 1);
    assert_eq!(bench.device().state, DeviceState::Online);
}

#[tokio::test(start_paused = true)]
async fn a_long_call_for_a_caller_gives_nothing_when_another_device_came_in_the_middle() {
    let points = [1, 2, 3, 4].map(point);
    for is_inventory in [false, true] {
        let (bench, device) = minutely().await;
        device.refuse_multiple();
        let mut updates = bench.read.watch(inputs(4)).unwrap();
        bench.pass(10 * SECOND).await;
        assert_eq!(samples(&mut updates).await.len(), 4);
        let cause = Cause::CommandAuthority;
        let call = async {
            if is_inventory {
                bench.read.inventory(device_id(), cause).await.map(drop)
            } else {
                bench.read.read_now(&points, cause).await.map(drop)
            }
        };
        let (met, _other) = tokio::join!(call, async {
            bench.pass(GAP * 5 / 2).await;
            let other = comes(&bench, INSTANCE + 1).await;
            bench.pass(2 * SECOND).await;
            other
        });
        assert_eq!(met, Err(CallError::WrongDevice));
        assert_eq!(downs(&mut updates).await.len(), 4);
        let records = bench.exchanges();
        // It took one call to find out.
        assert_eq!(records.len(), 2);
        assert_eq!(records[1].outcome, Outcome::WrongDevice);
    }
}

#[tokio::test(start_paused = true)]
async fn a_scan_tells_of_another_device_when_it_announces_itself_and_not_again_at_its_end() {
    let limits = Limits {
        poll_interval: SECOND,
        scan_wait: 4 * SECOND,
        ..Limits::default()
    };
    let (bench, _device) = Bench::with_limits(limits).await;
    let mut updates = bench.read.watch(inputs(4)).unwrap();
    bench.pass(SECOND / 4).await;
    assert_eq!(samples(&mut updates).await.len(), 4);
    let scan = bench
        .read
        .scan(ScanScope::BacnetInstances(0..=4_194_302), person());
    let (found, ()) = tokio::join!(scan, async {
        bench.settle().await;
        let announced = i_am(INSTANCE + 1, 1476, None);
        bench
            .link
            .hand_to_node_from(InMemoryLink::DEVICE_MAC, announced);
        bench.settle().await;
        assert_eq!(bench.device().state, DeviceState::Replaced);
        assert_eq!(may_write(&bench), Err(WriteBlocked::Replaced));
        assert_eq!(downs(&mut updates).await.len(), 4);
        // It was not true. The next regular read says so, and that is newer.
        bench.pass(2 * SECOND).await;
        assert_eq!(bench.device().state, DeviceState::Online);
        assert_eq!(may_write(&bench), Ok(()));
        samples(&mut updates).await;
        bench.pass(2 * SECOND).await;
    });
    assert_eq!(
        found.unwrap()[0].address,
        crate::support::settings(limits).device.address
    );
    assert_eq!(may_write(&bench), Ok(()));
    assert_eq!(bench.device().replacements, 1);
    let after = waiting(&mut updates).await;
    let is_sample = |one: &Update| matches!(one, Update::Sample(_));
    assert!(after.iter().all(is_sample), "{after:?}");
}
