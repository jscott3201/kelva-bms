//! How old may be what a write or a release goes by.

use bacnet_types::primitives::PropertyValue;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{NotSent, Operation, Outcome, Pending, Report, Value, WriteAnswer};

use crate::orders::{SETPOINT, collecting, finished, release, slots, write};
use crate::support::{Bench, SECOND, written};

const OURS: PropertyValue = PropertyValue::Real(21.0);
const FOREIGN: PropertyValue = PropertyValue::Real(17.0);

/// A release of the node's 21 and a write over it.
fn both(bench: &Bench) -> [Pending<'static, Result<Report, NotSent>>; 2] {
    let mut later = write(bench, 22.0);
    later.ours = vec![Value::Number(21.0)];
    let release = bench.write.release(release(bench, &[21.0]));
    [release, bench.write.apply(later)]
}

#[tokio::test(start_paused = true)]
async fn a_foreign_value_is_seen_that_comes_while_a_device_gives_one_property_after_the_other() {
    for number in 0..2 {
        let (bench, device, _updates) = collecting().await;
        device.refuse_multiple();
        device.write_slot(SETPOINT, 8, OURS).await.unwrap();
        bench.pass(5 * SECOND).await;
        device.answer_after(SECOND);
        let [release, write] = both(&bench);
        let order = if number == 0 { release } else { write };
        // The name, the present value and the unit come first. The last of them is under way.
        let order = tokio::spawn(order);
        bench.pass(SECOND * 5 / 2).await;
        device.write_slot(SETPOINT, 8, FOREIGN).await.unwrap();
        let done = finished(&bench, Box::pin(order)).await.unwrap();
        assert!(matches!(done, Err(NotSent::SlotTaken(_))), "{done:?}");
        assert_eq!(slots(&device).await.0, FOREIGN);
        assert_eq!(written(&bench.link), []);
    }
}

#[tokio::test(start_paused = true)]
async fn what_was_read_is_dated_before_the_slots_were_asked_for() {
    let (bench, device, _updates) = collecting().await;
    device.answer_after(SECOND);
    bench.pass(SECOND).await;
    let age = |read: kelva_base::clock::Moment| {
        let now = bench.now().monotonic();
        now.checked_duration_since(read.monotonic()).unwrap()
    };
    let place = || bench.write.place_of(crate::support::point(1)).unwrap();
    let levels = finished(&bench, bench.write.inspect(place())).await;
    let at_once = age(levels.unwrap().read);
    assert!(at_once >= SECOND && at_once < SECOND * 3 / 2, "{at_once:?}");
    device.refuse_multiple();
    // The second look knows how the device answers.
    for _ in 0..2 {
        let levels = finished(&bench, bench.write.inspect(place())).await;
        let one_by_one = age(levels.unwrap().read);
        assert!(one_by_one >= 2 * SECOND, "{one_by_one:?}");
        assert!(one_by_one < SECOND * 13 / 2, "{one_by_one:?}");
    }
}

/// The first look has to find out that not everything fits into one answer of the device. From then on the
/// slots are asked for alone, and the name of the device behind them.
#[tokio::test(start_paused = true)]
async fn a_device_with_short_answers_is_asked_for_the_slots_last_once_that_is_known() {
    let (bench, device, _updates) = collecting().await;
    device.answer_at_most(3);
    device.answer_after(SECOND);
    let place = bench.write.place_of(crate::support::point(1)).unwrap();
    finished(&bench, bench.write.inspect(place.clone()))
        .await
        .unwrap();
    let began = bench.now().monotonic();
    let levels = finished(&bench, bench.write.inspect(place)).await.unwrap();
    let asked = levels.read.monotonic().checked_duration_since(began);
    let asked = asked.unwrap();
    assert!(asked >= SECOND, "{asked:?}");
    let age = bench.now().monotonic();
    let age = age.checked_duration_since(levels.read.monotonic()).unwrap();
    assert!(age < SECOND * 5 / 2, "{age:?}");
}

#[tokio::test(start_paused = true)]
async fn an_order_that_waits_for_the_pace_for_too_long_sends_nothing_and_says_why() {
    let (bench, device) = Bench::with_limits(Limits {
        requests_per_second: 1,
        request_timeout: SECOND / 2,
        longest_call: SECOND / 2,
        ..Limits::default()
    })
    .await;
    let _updates = bench.watch(&[SETPOINT]);
    bench.pass(2 * SECOND).await;
    let done = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(done, Err(NotSent::TooLate));
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
    assert_eq!(written(&bench.link), []);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_only_just_answers_in_time_is_still_released() {
    for one_by_one in [false, true] {
        let (bench, device) = Bench::with_device().await;
        let _updates = bench.watch(&[SETPOINT]);
        bench.settle().await;
        if one_by_one {
            device.refuse_multiple();
        }
        device.write_slot(SETPOINT, 8, OURS).await.unwrap();
        bench.pass(5 * SECOND).await;
        // It waits for each answer for three seconds, and for fifteen for all of one step.
        device.answer_after(SECOND * 14 / 5);
        let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
        assert_eq!(released.unwrap().answer, WriteAnswer::Accepted);
        assert_eq!(slots(&device).await.0, PropertyValue::Null);
    }
}

/// A bench that may send one request in a second, with the node's 21 in the slot, and one of the two
/// [orders](both) that has read it and waits for the pace.
async fn held_back(number: usize) -> (Bench, kelva_bench_device::SimulatedDevice, Held) {
    let (bench, device) = Bench::with_limits(Limits {
        requests_per_second: 1,
        ..Limits::default()
    })
    .await;
    let updates = bench.watch(&[SETPOINT]);
    bench.pass(2 * SECOND).await;
    device.write_slot(SETPOINT, 8, OURS).await.unwrap();
    let [release, write] = both(&bench);
    let held = if number == 0 { release } else { write };
    let held = tokio::spawn(async move {
        let _updates = updates;
        held.await
    });
    (bench, device, held)
}

type Held = tokio::task::JoinHandle<Result<Report, NotSent>>;

#[tokio::test(start_paused = true)]
async fn what_became_too_old_is_read_again_before_anything_is_written() {
    // The release alone: the second of the two orders waits for the first.
    let (bench, device, held) = held_back(0).await;
    bench.pass(SECOND / 2).await;
    device.write_slot(SETPOINT, 8, FOREIGN).await.unwrap();
    // The node itself stood still for a while.
    bench.clock.advance(3 * SECOND);
    let done = finished(&bench, Box::pin(held)).await.unwrap();
    assert!(matches!(done, Err(NotSent::SlotTaken(_))), "{done:?}");
    assert_eq!(slots(&device).await.0, FOREIGN);
    assert_eq!(written(&bench.link), []);
}

#[tokio::test(start_paused = true)]
async fn an_order_whose_reads_are_always_too_old_ends_with_nothing_sent() {
    let (bench, device, held) = held_back(0).await;
    while !held.is_finished() {
        bench.pass(SECOND / 10).await;
        bench.clock.advance(SECOND);
    }
    let done = held.await.unwrap();
    // The slot was read all right, both times.
    assert_eq!(done, Err(NotSent::Outdated));
    let mut records = bench.exchanges().into_iter();
    let release = records.find(|one| one.operation == Some(Operation::Release));
    assert_eq!(release.unwrap().outcome, Outcome::Withheld);
    assert_eq!(slots(&device).await.0, OURS);
    assert_eq!(written(&bench.link), []);
}
