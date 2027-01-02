//! One write and one release on the simulated device, and everything that stops them.

use std::sync::Arc;

use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{Instead, Point, SimulatedDevice};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, DownReason, NotSent, Operation, Outcome, Report, ScanScope, Updates, Value,
    WriteAnswer, WriteBlocked, WriteOrder,
};

use crate::orders::{SETPOINT, claim, collecting, finished, release, services_since, slots, write};
use crate::support::{
    Bench, INSTANCE, POLL, SECOND, device_id, i_am, point, source, waiting, written,
};

#[tokio::test(start_paused = true)]
async fn a_write_lands_in_its_slot_and_a_release_empties_it_with_one_request_each() {
    let (bench, device, _updates) = collecting().await;
    device
        .write_slot(SETPOINT, 16, PropertyValue::Real(14.0))
        .await
        .unwrap();
    let before = bench.link.sent_by_node().len();
    let report = finished(&bench, bench.write.apply(write(&bench, 21.0)));
    let Report {
        before: was,
        taken,
        answer,
        after,
    } = report.await.unwrap();
    let after = after.unwrap();
    assert!(taken);
    assert_eq!(answer, WriteAnswer::Accepted);
    assert_eq!(was.in_control(), Some(16));
    assert_eq!(was.at(Some(8)), None);
    assert_eq!(after.at(Some(8)), Some(&Ok(Value::Number(21.0))));
    assert_eq!(after.in_control(), Some(8));
    assert_eq!(after.present, Ok(Value::Number(21.0)));
    assert_eq!(slots(&device).await.0, PropertyValue::Real(21.0));

    // Who it is and what the slots hold, the write, the same again, and the flags of the value with who it
    // is, for the stream of the point.
    assert_eq!(services_since(&bench, before), [14, 15, 14, 14]);

    let before = bench.link.sent_by_node().len();
    let report = finished(&bench, bench.write.release(release(&bench, &[21.0])));
    let report = report.await.unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert_eq!(report.before.at(Some(8)), Some(&Ok(Value::Number(21.0))));
    let after = report.after.unwrap();
    assert_eq!(after.at(Some(8)), None);
    assert_eq!(after.present, Ok(Value::Number(14.0)));
    let empty = (PropertyValue::Null, PropertyValue::Real(14.0));
    assert_eq!(slots(&device).await, empty);
    // The stack reads the slots by itself after a release.
    assert_eq!(services_since(&bench, before), [14, 15, 14, 14]);

    let sent = written(&bench.link);
    assert_eq!(sent.len(), 2);
    for request in &sent {
        assert_eq!(request.object_identifier, SETPOINT.object());
        assert_eq!(
            request.property_identifier,
            PropertyIdentifier::PRESENT_VALUE
        );
        assert_eq!(request.priority, Some(8));
    }
    // The NULL of the application tags.
    assert_eq!(sent[1].property_value, [0]);

    let records = bench.exchanges().into_iter();
    let authority: Vec<_> = records
        .filter(|record| record.cause == Cause::CommandAuthority)
        .map(|record| (record.operation.unwrap(), record.outcome))
        .collect();
    let answered = |operation| (operation, Outcome::Answered);
    assert_eq!(
        authority,
        [answered(Operation::Write), answered(Operation::Release)]
    );
}

#[tokio::test(start_paused = true)]
async fn a_slot_with_another_value_is_neither_written_nor_released() {
    let (bench, device, _updates) = collecting().await;
    let foreign = PropertyValue::Real(17.0);
    device
        .write_slot(SETPOINT, 8, foreign.clone())
        .await
        .unwrap();
    let taken = |result: Result<Report, NotSent>| match result.unwrap_err() {
        NotSent::SlotTaken(levels) => levels.at(Some(8)).cloned(),
        other => panic!("{other:?}"),
    };
    let held = Some(Ok(Value::Number(17.0)));
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(taken(applied), held);
    // The node's own value there before does not make the slot the node's.
    let mut order = write(&bench, 21.0);
    order.ours = vec![Value::Number(20.0)];
    assert_eq!(
        taken(finished(&bench, bench.write.apply(order)).await),
        held
    );
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    assert_eq!(taken(released), held);
    assert_eq!(slots(&device).await.0, foreign);

    device
        .write_slot(SETPOINT, 8, PropertyValue::Null)
        .await
        .unwrap();
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    assert!(
        matches!(released, Err(NotSent::SlotEmpty(_))),
        "{released:?}"
    );
    assert_eq!(written(&bench.link), []);
}

#[tokio::test(start_paused = true)]
async fn a_slot_that_cannot_be_read_counts_as_held_by_somebody() {
    let (bench, device, _updates) = collecting().await;
    // The array of a commandable value: a text in slot 8 and nothing else.
    let mut octets = vec![0; 16];
    octets.splice(7..8, [0x72, 0x00, 0x41]);
    let array = PropertyIdentifier::PRIORITY_ARRAY;
    device.answer_with(SETPOINT.object(), array, Instead::Octets(octets));
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert!(matches!(applied, Err(NotSent::SlotTaken(_))), "{applied:?}");
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    assert!(
        matches!(released, Err(NotSent::SlotTaken(_))),
        "{released:?}"
    );

    // Every level has its place in the array, so one of another length says nothing.
    for octets in [vec![0; 15], vec![0; 17]] {
        device.answer_with(SETPOINT.object(), array, Instead::Octets(octets));
        let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
        assert_eq!(applied, Err(NotSent::Unread(CallError::Unreadable)));
    }
    let unknown = Instead::Error(ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY);
    device.answer_with(SETPOINT.object(), array, unknown);
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied, Err(NotSent::NotCommandable));
    assert_eq!(written(&bench.link), []);
}

#[tokio::test(start_paused = true)]
async fn a_write_whose_answer_is_lost_is_sent_once_and_nobody_claims_to_know_more() {
    let (bench, device, _updates) = collecting().await;
    device.answer_after(SECOND / 2);
    let applied = tokio::spawn(bench.write.apply(write(&bench, 21.0)));
    // The slot was read, and the write waits at the device.
    bench.pass(SECOND * 3 / 4).await;
    assert_eq!(written(&bench.link).len(), 1);
    device.lose_answers();
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Nothing);
    assert_eq!(report.after, Err(CallError::NoAnswer));
    bench.pass(60 * SECOND).await;
    assert_eq!(written(&bench.link).len(), 1);
    assert_eq!(slots(&device).await.0, PropertyValue::Real(21.0));

    // The device is back. A look says what came of it.
    device.resume_answering();
    device.answer_truly();
    bench.pass(60 * SECOND).await;
    let place = bench.write.place_of(point(1)).unwrap();
    let levels = finished(&bench, bench.write.inspect(place)).await;
    let held = levels.unwrap().at(Some(8)).cloned();
    assert_eq!(held, Some(Ok(Value::Number(21.0))));
}

#[tokio::test(start_paused = true)]
async fn a_write_or_release_that_is_lost_on_the_way_is_not_sent_again_and_the_slot_says_so() {
    let (bench, device, _updates) = collecting().await;
    let loses = |loses| {
        let lost = &bench.loses_writes;
        lost.store(loses, std::sync::atomic::Ordering::Relaxed);
    };
    loses(true);
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    let applied = applied.unwrap();
    assert_eq!(applied.answer, WriteAnswer::Nothing);
    assert_eq!(applied.after.unwrap().at(Some(8)), None);
    loses(false);
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    loses(true);
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    let released = released.unwrap();
    assert_eq!(released.answer, WriteAnswer::Nothing);
    let held = released.after.unwrap().at(Some(8)).cloned();
    assert_eq!(held, Some(Ok(Value::Number(21.0))));
    assert_eq!(slots(&device).await.0, PropertyValue::Real(21.0));
}

#[tokio::test(start_paused = true)]
async fn another_device_at_the_address_sees_no_request_that_writes() {
    let (bench, _device, mut updates) = collecting().await;
    bench.pass(POLL).await;
    waiting(&mut updates).await;
    assert_eq!(bench.write.may_write(device_id()), Ok(()));
    let losses = bench.write.losses(device_id());

    // It comes right after a regular read, and the next one is seconds away.
    let other = bench.start_device(INSTANCE + 1).await;
    other
        .write_slot(SETPOINT, 8, PropertyValue::Real(21.0))
        .await
        .unwrap();
    assert_eq!(bench.write.may_write(device_id()), Ok(()));
    let wrong = Err(NotSent::Unread(CallError::WrongDevice));
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    assert_eq!(released, wrong);
    assert_eq!(written(&bench.link), []);
    assert_eq!(slots(&other).await.0, PropertyValue::Real(21.0));
    // The whole driver knows it from then on.
    assert_eq!(
        bench.write.may_write(device_id()),
        Err(WriteBlocked::Replaced)
    );
    assert_eq!(bench.device().replacements, 1);
    assert_eq!(bench.write.losses(device_id()), losses + 1);
    let applied = finished(&bench, bench.write.apply(write(&bench, 22.0))).await;
    assert_eq!(applied, Err(NotSent::Blocked(WriteBlocked::Replaced)));
    let place = bench.write.place_of(point(1)).unwrap();
    let inspected = finished(&bench, bench.write.inspect(place)).await;
    assert_eq!(inspected, Err(NotSent::Blocked(WriteBlocked::Replaced)));
    assert_eq!(written(&bench.link), []);

    // The right one comes back. Only a regular read ends it.
    let device = bench.start_device(INSTANCE).await;
    let applied = finished(&bench, bench.write.apply(write(&bench, 22.0))).await;
    assert_eq!(applied, Err(NotSent::Blocked(WriteBlocked::Replaced)));
    bench.pass(61 * SECOND).await;
    let applied = finished(&bench, bench.write.apply(write(&bench, 22.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    assert_eq!(slots(&device).await.0, PropertyValue::Real(22.0));
}

/// A write that waits in the line behind a regular read that the device is at.
async fn waiting_behind_a_read() -> (
    Bench,
    SimulatedDevice,
    Updates,
    tokio::task::JoinHandle<Result<Report, NotSent>>,
) {
    let (bench, device, updates) = collecting().await;
    // The device takes a second for each request.
    device.answer_after(SECOND);
    bench.pass(POLL).await;
    let sent = bench.link.sent_by_node().len();
    let applied = tokio::spawn(bench.write.apply(write(&bench, 21.0)));
    bench.pass(SECOND / 2).await;
    // Nothing is asked for it yet, not even what the slot holds.
    assert_eq!(bench.link.sent_by_node().len(), sent);
    assert!(!applied.is_finished());
    (bench, device, updates, applied)
}

#[tokio::test(start_paused = true)]
async fn a_write_waits_for_one_regular_read_and_goes_out_after_it() {
    let (bench, device, _updates, applied) = waiting_behind_a_read().await;
    let applied = finished(&bench, Box::pin(applied)).await.unwrap();
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    assert_eq!(slots(&device).await.0, PropertyValue::Real(21.0));
}

#[tokio::test(start_paused = true)]
async fn a_write_that_waits_for_a_read_that_finds_another_device_asks_and_sends_nothing() {
    let (bench, device, _updates, applied) = waiting_behind_a_read().await;
    let sent = bench.link.sent_by_node().len();
    let named = |instance| ObjectIdentifier::new(ObjectType::DEVICE, instance).unwrap();
    let (name, other) = (PropertyIdentifier::OBJECT_IDENTIFIER, named(INSTANCE + 1));
    let other = Instead::Value(PropertyValue::ObjectIdentifier(other));
    device.answer_with(named(INSTANCE), name, other);
    let applied = finished(&bench, Box::pin(applied)).await.unwrap();
    assert_eq!(applied, Err(NotSent::Blocked(WriteBlocked::Replaced)));
    assert_eq!(bench.link.sent_by_node().len(), sent);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
}

#[tokio::test(start_paused = true)]
async fn a_write_that_waits_while_the_device_is_exchanged_is_not_sent() {
    let (bench, device, _updates, applied) = waiting_behind_a_read().await;
    // The read that the write waits for is never answered, and the next answer is the other device's.
    device.stop_answering();
    let other = bench.start_device(INSTANCE + 1).await;
    let applied = finished(&bench, Box::pin(applied)).await.unwrap();
    assert_eq!(written(&bench.link), []);
    assert_eq!(slots(&other).await.0, PropertyValue::Null);
    assert_eq!(applied, Err(NotSent::Unread(CallError::WrongDevice)));
}

/// A write or a release whose slot was read, and that the pace of the requests holds back for half a second
/// more.
pub async fn held_back(is_release: bool) -> (Bench, SimulatedDevice, Updates, Held) {
    let (bench, device) = Bench::with_limits(Limits {
        requests_per_second: 1,
        ..Limits::default()
    })
    .await;
    let updates = bench.watch(&[SETPOINT]);
    bench.pass(2 * SECOND).await;
    let order = if is_release {
        let ours = PropertyValue::Real(21.0);
        device.write_slot(SETPOINT, 8, ours).await.unwrap();
        bench.write.release(release(&bench, &[21.0]))
    } else {
        bench.write.apply(write(&bench, 21.0))
    };
    let held = tokio::spawn(order);
    bench.pass(SECOND / 2).await;
    assert!(!held.is_finished());
    assert_eq!(written(&bench.link), []);
    (bench, device, updates, held)
}

pub type Held = tokio::task::JoinHandle<Result<Report, NotSent>>;

#[tokio::test(start_paused = true)]
async fn the_last_question_before_a_request_leaves_stops_it_when_another_device_was_found() {
    for is_release in [false, true] {
        let (bench, device, _updates, held) = held_back(is_release).await;
        let (read, one) = (Arc::clone(&bench.read), INSTANCE..=INSTANCE);
        let scan = async move {
            let scope = ScanScope::BacnetInstances(one);
            read.scan(scope, Cause::Collection).await
        };
        let scan = tokio::spawn(scan);
        bench.pass(SECOND / 10).await;
        bench.link.hand_to_node(i_am(INSTANCE + 1, 1476, None));
        bench.pass(SECOND / 10).await;
        let blocked = Err(WriteBlocked::Replaced);
        assert_eq!(bench.write.may_write(device_id()), blocked);
        let held = finished(&bench, Box::pin(held)).await.unwrap();
        assert_eq!(held, Err(NotSent::Blocked(WriteBlocked::Replaced)));
        assert_eq!(written(&bench.link), []);
        let slot = slots(&device).await.0;
        assert_eq!(slot == PropertyValue::Null, !is_release);
        let record = bench.exchanges().into_iter().rev();
        let mut record = record.filter(|one| one.cause == Cause::CommandAuthority);
        assert_eq!(record.next().unwrap().outcome, Outcome::Withheld);
        scan.abort();
    }
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_stops_before_the_request_leaves_says_that_nothing_was_sent() {
    let (bench, _device, _updates, held) = held_back(false).await;
    let Bench { link, task, .. } = bench;
    task.stop().await;
    let stopped = Err(NotSent::Blocked(WriteBlocked::NotRunning));
    assert_eq!(held.await.unwrap(), stopped);
    assert_eq!(written(&link), []);
}

#[tokio::test(start_paused = true)]
async fn a_link_that_fails_at_the_write_leaves_open_what_came_of_it() {
    for is_release in [false, true] {
        let (bench, device, _updates, held) = held_back(is_release).await;
        let slot = slots(&device).await.0;
        bench.link.cut_off_node();
        // The frame was handed to a link that did not take it. Nobody can tell how far it came.
        let report = finished(&bench, Box::pin(held)).await.unwrap().unwrap();
        assert!(!report.taken);
        assert_eq!(report.answer, WriteAnswer::Nothing);
        let ended = [Err(CallError::NotRunning), Err(CallError::LinkFailed)];
        assert!(ended.contains(&report.after), "{report:?}");
        assert_eq!(slots(&device).await.0, slot);
    }
}

#[tokio::test(start_paused = true)]
async fn a_write_that_waits_longer_than_it_may_is_not_sent() {
    let (bench, device, _updates) = collecting().await;
    device.answer_after(SECOND);
    let mut order = write(&bench, 21.0);
    order.deadline = bench.now().monotonic().saturating_add(SECOND / 2);
    let applied = finished(&bench, bench.write.apply(order)).await;
    assert_eq!(applied, Err(NotSent::TooLate));
    assert_eq!(written(&bench.link), []);
}

/// What a test changes of an order.
type Change<'a> = &'a dyn Fn(&mut WriteOrder);

#[tokio::test(start_paused = true)]
async fn an_order_that_does_not_fit_the_point_or_its_place_sends_nothing() {
    let (bench, device, updates) = collecting().await;
    let sent = bench.link.sent_by_node().len();
    let apply = |change: Change| {
        let mut order = write(&bench, 21.0);
        change(&mut order);
        bench.write.apply(order)
    };
    let write = &bench.write;
    let temperature = |order: &mut WriteOrder| order.point = point(3);
    let cases: [(Change, NotSent); 8] = [
        (&temperature, NotSent::NotCommandable),
        (
            &|order| order.point = point(9),
            NotSent::NotCollected(point(9)),
        ),
        (&|order| order.level = None, NotSent::NotCommandable),
        (&|order| order.level = Some(6), NotSent::NotCommandable),
        (&|order| order.level = Some(17), NotSent::NotCommandable),
        (
            &|order| order.value = Value::Boolean(true),
            NotSent::ValueNotHeld,
        ),
        // The ledger would say another value than the device gets.
        (
            &|order| order.value = Value::Number(21.1),
            NotSent::ValueNotHeld,
        ),
        (
            &|order| order.place = write.place_of(point(2)).unwrap(),
            NotSent::Moved,
        ),
    ];
    for (change, expected) in cases {
        assert_eq!(apply(change).await, Err(expected));
    }
    let nearest = Value::Number(f64::from(21.1_f32));
    let sent_as = bench.write.as_sent(point(1), &Value::Number(21.1));
    assert_eq!(sent_as, Ok(nearest));
    assert_eq!(bench.link.sent_by_node().len(), sent);

    // The device has it in another unit, or in none that can be read.
    for units in [PropertyValue::Enumerated(64), PropertyValue::Null] {
        let property = PropertyIdentifier::UNITS;
        device.answer_with(SETPOINT.object(), property, Instead::Value(units));
        let applied = finished(&bench, apply(&|_| ())).await;
        assert_eq!(applied, Err(NotSent::UnitDiffers));
    }
    // Nobody collects it any more.
    drop(updates);
    bench.pass(POLL).await;
    let applied = bench.write.place_of(point(1));
    assert_eq!(applied, Err(NotSent::NotCollected(point(1))));
    assert_eq!(written(&bench.link), []);
}

#[tokio::test(start_paused = true)]
async fn what_was_begun_goes_on_without_whoever_asked_for_it() {
    let (bench, device, _updates) = collecting().await;
    device.answer_after(SECOND);
    let applied = tokio::spawn(bench.write.apply(write(&bench, 21.0)));
    bench.pass(SECOND / 2).await;
    applied.abort();
    assert!(applied.await.unwrap_err().is_cancelled());
    bench.pass(5 * SECOND).await;
    assert_eq!(slots(&device).await.0, PropertyValue::Real(21.0));
    let records = bench.exchanges();
    assert!(
        records
            .iter()
            .any(|record| record.operation == Some(Operation::Write)
                && record.outcome == Outcome::Answered)
    );
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_stops_sends_nothing_more_and_says_what_it_does_not_know() {
    let (bench, device, _updates) = collecting().await;
    device.answer_after(SECOND);
    let applied = tokio::spawn(bench.write.apply(write(&bench, 21.0)));
    bench.pass(SECOND * 3 / 2).await;
    assert_eq!(written(&bench.link).len(), 1);
    let late = write(&bench, 22.0);
    let Bench {
        link, write, task, ..
    } = bench;
    let sent = link.sent_by_node().len();
    task.stop().await;
    let report = applied.await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Nothing);
    // The read of what came of it is not begun any more.
    assert_eq!(report.after, Err(CallError::NotRunning));
    assert_eq!(link.sent_by_node().len(), sent);
    let refused = Err(NotSent::Blocked(WriteBlocked::NotRunning));
    assert_eq!(write.apply(late).await, refused);
    assert_eq!(written(&link).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_reads_one_property_at_a_time_is_written_to_as_well() {
    let (bench, device, _updates) = collecting().await;
    device.refuse_multiple();
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    let applied = applied.unwrap();
    assert_eq!(
        applied.after.unwrap().at(Some(8)),
        Some(&Ok(Value::Number(21.0)))
    );
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    assert_eq!(released.unwrap().after.unwrap().at(Some(8)), None);
    assert_eq!(written(&bench.link).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_state_is_written_like_a_number_and_a_later_write_may_take_the_place_of_the_first() {
    let (bench, device, _updates) = collecting().await;
    let fan = Point::SupplyFanCommand;
    let order = |value, ours| WriteOrder {
        claim: claim(),
        point: point(2),
        place: bench.write.place_of(point(2)).unwrap(),
        value: Value::Boolean(value),
        unit: None,
        level: Some(8),
        ours,
        deadline: bench.now().monotonic().saturating_add(60 * SECOND),
    };
    let applied = finished(&bench, bench.write.apply(order(true, Vec::new()))).await;
    let after = applied.unwrap().after.unwrap();
    assert_eq!(after.at(Some(8)), Some(&Ok(Value::Boolean(true))));
    let later = order(false, vec![Value::Boolean(true)]);
    let applied = finished(&bench, bench.write.apply(later)).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    let slots = device.priority_array(fan).await.unwrap();
    assert_eq!(slots[7], PropertyValue::Enumerated(0));
}

#[tokio::test(start_paused = true)]
async fn every_way_to_lose_the_device_is_counted_and_none_twice() {
    let (bench, device, _updates) = collecting().await;
    assert_eq!(bench.write.losses(device_id()), 0);
    device.stop_answering();
    bench.pass(60 * SECOND).await;
    assert_eq!(bench.write.losses(device_id()), 1);
    let blocked = bench.write.may_write(device_id());
    let lost = matches!(
        blocked,
        Err(WriteBlocked::DeviceLost(DownReason::NoAnswer { .. }))
    );
    assert!(lost, "{blocked:?}");
    device.resume_answering();
    bench.pass(61 * SECOND).await;
    assert_eq!(bench.write.may_write(device_id()), Ok(()));
    assert_eq!(bench.write.losses(device_id()), 1);

    bench.link.cut_off_node();
    bench.pass(6 * SECOND).await;
    let failed = bench.write.losses(device_id());
    assert!(failed > 1, "{failed}");
    bench.link.reconnect_node();
    bench.pass(61 * SECOND).await;
    let losses = bench.write.losses(device_id());
    let _other = bench.start_device(INSTANCE + 1).await;
    bench.pass(POLL).await;
    assert_eq!(bench.write.losses(device_id()), losses + 1);
}

/// The object of the setpoint with another instance, which the device does not have.
fn missing() -> ObjectIdentifier {
    ObjectIdentifier::new(SETPOINT.object().object_type(), 77).unwrap()
}

#[tokio::test(start_paused = true)]
async fn an_object_that_the_device_does_not_have_is_not_written_to() {
    let (bench, _device) = Bench::with_device().await;
    let points = vec![source(1, missing()), source(2, SETPOINT.object())];
    let _updates = bench.read.watch(points).unwrap();
    bench.settle().await;
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert!(
        matches!(applied, Err(NotSent::Unread(CallError::Refused(_)))),
        "{applied:?}"
    );
    assert_eq!(written(&bench.link), []);
}
