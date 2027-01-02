//! When a write hands nothing on of what it read back, that a release never does, and that the orders go on
//! as before.

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::SimulatedDevice;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, DeviceState, DownReason, NotSent, Operation, Outcome, Report, Update,
    Updates, Value, Via, WriteAnswer, WriteBlocked,
};
use tokio::task::JoinHandle;

use crate::orders::{SETPOINT, finished, release_at, services_since, slots, write};
use crate::read_back::read_back;
use crate::support::{Bench, INSTANCE, POLL, SECOND, point, source, waiting};

/// A bench that collects only the setpoint, read once, on a network of one request a second: an order waits
/// a second for each request after the first, which leaves time to change the device between them.
async fn paced() -> (Bench, SimulatedDevice, Updates) {
    let limits = Limits {
        requests_per_second: 1,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let mut updates = bench.watch(&[SETPOINT]);
    bench.pass(2 * SECOND).await;
    waiting(&mut updates).await;
    (bench, device, updates)
}

/// Gives a write of 21 °C, and lets time pass until it has sent `requests` and the answer to the last of
/// them came. The order goes on in its task.
async fn after_requests(bench: &Bench, requests: usize) -> JoinHandle<Result<Report, NotSent>> {
    let before = bench.link.sent_by_node().len();
    let applied = tokio::spawn(bench.write.apply(write(bench, 21.0)));
    while services_since(bench, before).len() < requests {
        bench.pass(SECOND / 20).await;
    }
    bench.pass(SECOND / 10).await;
    applied
}

/// What the order that ran last records in the exchange log.
fn last_order(bench: &Bench) -> (Operation, Outcome) {
    let records = bench.exchanges().into_iter().rev();
    let mut orders = records.filter(|record| record.cause == Cause::CommandAuthority);
    let record = orders.next().unwrap();
    (record.operation.unwrap(), record.outcome)
}

fn has_down(updates: &[Update], reason: DownReason) -> bool {
    let is_it = |update: &Update| matches!(update, Update::Down(down) if down.reason == reason);
    updates.iter().any(is_it)
}

fn is_read_back(update: &Update) -> bool {
    matches!(update, Update::Sample(sample) if sample.via == Via::CheckRead)
}

#[tokio::test(start_paused = true)]
async fn a_device_replaced_between_the_write_and_its_read_back_publishes_nothing() {
    let (bench, _device, mut updates) = paced().await;
    // The slots, and the write.
    let applied = after_requests(&bench, 2).await;
    let _other = bench.start_device(INSTANCE + 1).await;
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert_eq!(report.after, Err(CallError::WrongDevice));
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
    assert!(has_down(&found, DownReason::Replaced), "{found:?}");
}

#[tokio::test(start_paused = true)]
async fn a_device_replaced_before_the_flags_of_the_read_back_publishes_nothing_and_is_found_out() {
    let (bench, _device, mut updates) = paced().await;
    // The slots, the write and the slots again: the configured device answered all three.
    let applied = after_requests(&bench, 3).await;
    let _other = bench.start_device(INSTANCE + 1).await;
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    let after = report.after.unwrap();
    assert_eq!(after.present, Ok(Value::Number(21.0)));
    assert_eq!(last_order(&bench), (Operation::Write, Outcome::Answered));
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
    assert!(has_down(&found, DownReason::Replaced), "{found:?}");
    let place = bench.write.place_of(point(1)).unwrap();
    assert_eq!(bench.write.may_release(&place), Err(WriteBlocked::Replaced));
}

#[tokio::test(start_paused = true)]
async fn a_device_that_falls_silent_after_the_write_publishes_nothing_and_the_report_says_so() {
    let (bench, device, mut updates) = paced().await;
    let applied = after_requests(&bench, 2).await;
    device.stop_answering();
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert!(report.after.is_err(), "{report:?}");
    let in_part = Outcome::AnsweredInPart { problems: 1 };
    assert_eq!(last_order(&bench), (Operation::Write, in_part));
    assert!(!waiting(&mut updates).await.iter().any(is_read_back));
    device.resume_answering();
    bench.pass(4 * POLL).await;
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_to_the_read_back_publishes_nothing_though_the_device_answers_again() {
    let (bench, device, mut updates) = paced().await;
    let applied = after_requests(&bench, 2).await;
    // The read back reaches the device, its answer alone is lost, and the device answers again before the
    // order has given up on it.
    device.lose_answers();
    let sent = bench.link.sent_by_node().len();
    while bench.link.sent_by_node().len() == sent {
        bench.pass(SECOND / 20).await;
    }
    bench.pass(SECOND / 10).await;
    device.resume_answering();
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert!(report.after.is_err(), "{report:?}");
    let in_part = Outcome::AnsweredInPart { problems: 1 };
    assert_eq!(last_order(&bench), (Operation::Write, in_part));
    assert!(!waiting(&mut updates).await.iter().any(is_read_back));

    // The next regular read brings the value, as a read of its own.
    bench.pass(2 * POLL).await;
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
    let polled = |update: &Update| matches!(update, Update::Sample(sample) if sample.value == Ok(Value::Number(21.0)));
    assert!(found.iter().any(polled), "{found:?}");
}

#[tokio::test(start_paused = true)]
async fn a_device_silent_before_the_flags_publishes_nothing_and_the_report_keeps_the_read() {
    let (bench, device, mut updates) = paced().await;
    let applied = after_requests(&bench, 3).await;
    device.stop_answering();
    let silent = bench.now().monotonic();
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    // The flags wait for their turn at one request a second, and for one request's time: the order is not
    // held up for longer than that, and not for a whole step of an order.
    let took = bench
        .now()
        .monotonic()
        .checked_duration_since(silent)
        .unwrap();
    let step = std::time::Duration::from_millis(50);
    assert!(
        took <= Limits::default().request_timeout + SECOND + step,
        "{took:?}"
    );
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert_eq!(report.after.unwrap().present, Ok(Value::Number(21.0)));
    assert_eq!(last_order(&bench), (Operation::Write, Outcome::Answered));
    assert!(!waiting(&mut updates).await.iter().any(is_read_back));
}

#[tokio::test(start_paused = true)]
async fn a_driver_whose_link_fails_between_the_write_and_its_read_back_publishes_nothing() {
    let (bench, _device, mut updates) = paced().await;
    let applied = after_requests(&bench, 2).await;
    bench.link.cut_off_node();
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert!(report.after.is_err(), "{report:?}");
    bench.pass(POLL).await;
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
    assert!(has_down(&found, DownReason::DriverFailed), "{found:?}");

    // The driver starts again, and its regular reads bring the value back.
    bench.link.reconnect_node();
    bench.pass(61 * SECOND).await;
    let found = waiting(&mut updates).await;
    let [Update::Sample(sample)] = &found[..] else {
        panic!("{found:?}");
    };
    assert_ne!(sample.via, Via::CheckRead);
    assert_eq!(sample.value, Ok(Value::Number(21.0)));
}

#[tokio::test(start_paused = true)]
async fn a_release_while_the_device_is_lost_publishes_nothing_and_a_regular_read_brings_it() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&[SETPOINT]);
    bench.settle().await;
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    assert_eq!(read_back(&mut updates).await.len(), 1);
    device.stop_answering();
    while bench.device().state != DeviceState::Offline {
        bench.pass(SECOND / 20).await;
    }
    // It answers again, and the next regular read is a poll interval away.
    device.resume_answering();
    let place = bench.write.place_of(point(1)).unwrap();
    let released = finished(&bench, bench.write.release(release_at(place, &[21.0]))).await;
    let released = released.unwrap();
    assert_eq!(released.answer, WriteAnswer::Accepted);
    let after = released.after.unwrap();
    assert_eq!(after.at(Some(8)), None);
    assert_eq!(bench.device().state, DeviceState::Offline);
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
    assert!(matches!(found.last(), Some(Update::Down(_))), "{found:?}");

    // The next regular read brings the point back, with the value that the release left.
    bench.pass(2 * POLL).await;
    assert_eq!(bench.device().state, DeviceState::Online);
    let found = waiting(&mut updates).await;
    assert!(!found.iter().any(is_read_back), "{found:?}");
    let [Update::Sample(sample)] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(sample.value, after.present);
}

#[tokio::test(start_paused = true)]
async fn a_point_that_nobody_watches_gets_nothing_and_its_orders_send_what_they_sent_before() {
    let (bench, device) = Bench::with_device().await;
    let setpoint = bench.watch(&[SETPOINT]);
    let fan = kelva_bench_device::Point::SupplyFanCommand.object();
    let mut others = bench.read.watch(vec![source(2, fan)]).unwrap();
    bench.settle().await;
    waiting(&mut others).await;
    let place = bench.write.place_of(point(1)).unwrap();
    // Nobody reads the setpoint any more. Until the next round it is still where it was.
    drop(setpoint);
    let before = bench.link.sent_by_node().len();
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    // Who it is and what the slots hold, the write, and the same again: no flags, since nobody would get them.
    assert_eq!(services_since(&bench, before), [14, 15, 14]);
    assert!(!waiting(&mut others).await.iter().any(is_read_back));

    bench.read.unwatch(&[point(1)]);
    let before = bench.link.sent_by_node().len();
    let released = finished(&bench, bench.write.release(release_at(place, &[21.0]))).await;
    assert_eq!(released.unwrap().answer, WriteAnswer::Accepted);
    // The stack reads the slots by itself after a release.
    assert_eq!(services_since(&bench, before), [14, 15, 14, 14]);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
    assert!(!waiting(&mut others).await.iter().any(is_read_back));
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_falls_behind_gets_the_newest_read_back_and_the_orders_go_on() {
    let (bench, _device, mut updates) = paced().await;
    for (value, ours) in [(20.0, Vec::new()), (21.0, vec![Value::Number(20.0)])] {
        let mut order = write(&bench, value);
        order.ours = ours;
        let applied = finished(&bench, bench.write.apply(order)).await;
        assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    }
    let [sample] = read_back(&mut updates).await.try_into().unwrap();
    assert_eq!(sample.value, Ok(Value::Number(21.0)));
    assert!(updates.superseded() >= 1);
}
