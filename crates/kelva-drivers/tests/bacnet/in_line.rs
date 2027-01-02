//! Who asks the device when: the regular reads, the callers and the orders, one line before one device.

use std::sync::Arc;

use bacnet_services::rpm::ReadPropertyMultipleRequest;
use bacnet_types::enums::{ConfirmedServiceChoice, PropertyIdentifier};
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::Point;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{Cause, Operation, PointAddress, PointSource, Value, WriteAnswer};

use crate::orders::{SETPOINT, collecting, finished, release, release_at, slots, write, write_as};
use crate::support::{
    Bench, SECOND, address_of, confirmed, device_id, inputs, person, point, source, written,
};

/// The setpoint as point 200, and so many analog inputs.
fn setpoint_among(inputs_too: u8) -> Vec<PointSource> {
    let mut points = inputs(inputs_too);
    points.push(source(200, SETPOINT.object()));
    points
}

#[tokio::test(start_paused = true)]
async fn a_slow_device_with_many_points_is_written_and_released_in_the_middle_of_a_round() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.read.watch(setpoint_among(150)).unwrap();
    bench.pass(5 * SECOND).await;
    // One round takes ten calls or more, and lasts longer than the poll interval.
    device.answer_after(SECOND * 8 / 5);
    bench.pass(40 * SECOND).await;
    assert!(bench.read.health().late_polls > 0);
    for number in 0..5 {
        let order = write_as(&bench, 200, f64::from(number));
        let place = order.place.clone();
        let began = bench.now().monotonic();
        let applied = finished(&bench, bench.write.apply(order)).await;
        assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
        let took = bench.now().monotonic().checked_duration_since(began);
        // One call of the round, and its own four: the slots, the write, the slots again and the flags of
        // the value read back.
        assert!(took.unwrap() <= SECOND * 8 / 5 * 5 + SECOND, "{took:?}");
        let order = release_at(place, &[f64::from(number)]);
        let released = finished(&bench, bench.write.release(order)).await;
        assert_eq!(released.unwrap().answer, WriteAnswer::Accepted);
        assert_eq!(slots(&device).await.0, PropertyValue::Null);
    }
    // The round goes on between them.
    assert!(bench.device().last_answer.is_some());
    assert_eq!(bench.device().missed, 0);
}

/// A thread of this runtime begins with the task that it has spawned last.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn orders_keep_their_places_also_when_the_last_one_begins_first() {
    let orders = tokio::spawn(async {
        let (bench, device, _updates) = collecting().await;
        let (first, mut second) = (write(&bench, 1.0), write(&bench, 2.0));
        second.ours = vec![Value::Number(1.0)];
        let (first, second) = (bench.write.apply(first), bench.write.apply(second));
        // Both begin now, before anything else is spawned.
        tokio::task::yield_now().await;
        let second = finished(&bench, second).await.unwrap();
        let first = finished(&bench, first).await.unwrap();
        assert_eq!(first.before.at(Some(8)), None);
        assert_eq!(second.before.at(Some(8)), Some(&Ok(Value::Number(1.0))));
        assert_eq!(slots(&device).await.0, PropertyValue::Real(2.0));
    });
    orders.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn orders_are_carried_out_as_they_were_given_also_when_the_last_one_is_awaited_first() {
    let (bench, device, _updates) = collecting().await;
    let mut given = Vec::new();
    for number in 1..=10 {
        let mut order = write(&bench, f64::from(number));
        order.ours = vec![Value::Number(f64::from(number - 1))];
        given.push(bench.write.apply(order));
    }
    let released = bench.write.release(release(&bench, &[10.0]));
    assert!(finished(&bench, released).await.is_ok());
    while let Some(last) = given.pop() {
        let report = finished(&bench, last).await.unwrap();
        assert_eq!(report.answer, WriteAnswer::Accepted);
    }
    let sent = written(&bench.link).into_iter();
    let sent: Vec<_> = sent.map(|request| request.property_value).collect();
    let number = |number: u8| {
        let octets = f32::from(number).to_be_bytes();
        [&[0x44], &octets[..]].concat()
    };
    let mut expected: Vec<_> = (1..=10).map(number).collect();
    expected.push(vec![0]);
    assert_eq!(sent, expected);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
}

#[tokio::test(start_paused = true)]
async fn an_order_that_nobody_ever_polls_is_carried_out_and_holds_up_nobody() {
    let (bench, device, _updates) = collecting().await;
    drop(bench.write.apply(write(&bench, 21.0)));
    let kept = bench.write.release(release(&bench, &[21.0]));
    bench.pass(SECOND).await;
    assert_eq!(written(&bench.link).len(), 2);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
    let polls = || {
        let records = bench.exchanges().into_iter();
        let polls = records.filter(|one| one.operation == Some(Operation::Poll));
        polls.count()
    };
    let before = polls();
    bench.pass(20 * SECOND).await;
    assert_eq!(polls(), before + 4);
    assert!(kept.await.is_ok());
}

/// Whether a frame asks for the priority array of the setpoint.
fn reads_the_slots(frame: &bytes::Bytes) -> bool {
    let Some((ConfirmedServiceChoice::READ_PROPERTY_MULTIPLE, request)) = confirmed(frame.clone())
    else {
        return false;
    };
    let request = ReadPropertyMultipleRequest::decode(&request).unwrap();
    let mut objects = request.list_of_read_access_specs.iter();
    objects.any(|one| {
        let wanted = &one.list_of_property_references;
        one.object_identifier == SETPOINT.object()
            && wanted
                .iter()
                .any(|one| one.property_identifier == PropertyIdentifier::PRIORITY_ARRAY)
    })
}

#[tokio::test(start_paused = true)]
async fn nothing_else_is_asked_of_the_device_between_the_two_reads_of_a_slot() {
    let limits = Limits {
        poll_interval: SECOND,
        requests_per_second: 100,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let mut points = setpoint_among(100);
    points.push(source(1 + 200, Point::SupplyFanCommand.object()));
    let _updates = bench.read.watch(points).unwrap();
    bench.pass(SECOND).await;
    device.answer_after(SECOND / 20);
    // Others ask the device without a pause.
    let mut callers = Vec::new();
    for cause in [person(), Cause::Collection, Cause::CommandAuthority] {
        let read = Arc::clone(&bench.read);
        callers.push(tokio::spawn(async move {
            loop {
                let points = [point(1), point(200)];
                read.read_now(&points, cause).await.unwrap();
                read.inventory(device_id(), cause).await.unwrap();
            }
        }));
    }
    bench.pass(SECOND).await;
    for number in 1..=10 {
        let mut order = write_as(&bench, 200, f64::from(number));
        order.ours = vec![Value::Number(f64::from(number - 1))];
        let applied = finished(&bench, bench.write.apply(order)).await.unwrap();
        assert_eq!(applied.answer, WriteAnswer::Accepted);
    }
    assert!(callers.iter().all(|caller| !caller.is_finished()));
    callers.iter().for_each(tokio::task::JoinHandle::abort);

    let frames = bench.link.sent_by_node();
    let writes = frames.iter().enumerate().filter(|(_, frame)| {
        let service = confirmed((*frame).clone()).map(|(service, _)| service);
        service == Some(ConfirmedServiceChoice::WRITE_PROPERTY)
    });
    let mut number = 0;
    for (at, _) in writes {
        number += 1;
        assert!(reads_the_slots(&frames[at - 1]), "before write {number}");
        assert!(reads_the_slots(&frames[at + 1]), "after write {number}");
    }
    assert_eq!(number, 10);
    let records = bench.exchanges();
    let count = |operation| {
        records
            .iter()
            .filter(|one| one.operation == Some(operation))
            .count()
    };
    assert!(count(Operation::ReadNow) > 10 && count(Operation::Inventory) > 10);
}

#[tokio::test(start_paused = true)]
async fn an_order_among_inventories_waits_for_one_call_at_most_also_at_a_slow_device_with_short_answers()
 {
    let limits = Limits {
        poll_interval: 60 * SECOND,
        ..Limits::default()
    };
    let longest = limits.longest_call;
    let (bench, device) = Bench::with_limits(limits).await;
    let _updates = bench.watch(&[SETPOINT]);
    bench.settle().await;
    // What asks for more than three things gets no answer of it, and each is asked for by itself.
    device.answer_at_most(3);
    device.answer_after(SECOND * 5 / 2);
    let look = || async {
        let began = bench.now().monotonic();
        let place = bench.write.place_of(point(1)).unwrap();
        let seen = finished(&bench, bench.write.inspect(place)).await;
        assert!(seen.is_ok(), "{seen:?}");
        bench.now().monotonic().checked_duration_since(began)
    };
    look().await;
    let alone = look().await.unwrap();
    let read = Arc::clone(&bench.read);
    let inventory = tokio::spawn(async move { read.inventory(device_id(), person()).await });
    let mut looks = 0;
    while !inventory.is_finished() {
        bench.pass(SECOND * 7 / 10 + SECOND / 100 * looks).await;
        let took = look().await.unwrap();
        assert!(took <= longest + alone + SECOND / 10, "{took:?}");
        looks += 1;
    }
    assert!(looks > 3);
    let found = inventory.await.unwrap().unwrap();
    assert!(found.device.name.is_ok() && found.device.firmware.is_ok());
    assert_eq!(found.points.len(), Point::ALL.len());
    assert_eq!((found.unread, found.stopped), (vec![], None));
}

#[tokio::test(start_paused = true)]
async fn an_object_that_takes_longer_than_a_call_may_is_named_as_unread_and_the_others_are_read() {
    let (bench, device) = Bench::with_limits(Limits {
        poll_interval: 60 * SECOND,
        longest_call: 8 * SECOND,
        ..Limits::default()
    })
    .await;
    let _updates = bench.watch(&[SETPOINT]);
    bench.settle().await;
    device.answer_at_most(3);
    device.answer_after(2 * SECOND);
    let read = Arc::clone(&bench.read);
    let inventory = tokio::spawn(async move { read.inventory(device_id(), person()).await });
    let found = finished(&bench, Box::pin(inventory)).await.unwrap();
    let found = found.unwrap();
    assert_eq!(found.stopped, None);
    // The inventory asks three things of a temperature and four of a setpoint.
    let temperature = Point::SupplyAirTemperature.object();
    let is_of = |object| move |address: &PointAddress| *address == address_of(object);
    let is_read = |object| {
        found
            .points
            .iter()
            .map(|one| &one.address)
            .any(is_of(object))
    };
    let mut unread = found.unread.iter().map(|one| &one.address);
    assert!(is_read(temperature) && !is_read(SETPOINT.object()));
    assert!(unread.any(is_of(SETPOINT.object())));
    let all = found.points.len() + found.unread.len();
    assert_eq!(all, Point::ALL.len());
}

#[tokio::test(start_paused = true)]
async fn a_list_of_objects_that_is_read_element_by_element_lets_a_write_go_between() {
    let (bench, device) = Bench::with_limits(Limits {
        poll_interval: 60 * SECOND,
        ..Limits::default()
    })
    .await;
    let _updates = bench.watch(&[SETPOINT]);
    // The device cannot send the whole list, nor several things at once.
    device.refuse_multiple();
    device.withhold_whole_list();
    bench.pass(SECOND).await;
    device.answer_after(SECOND);
    let read = Arc::clone(&bench.read);
    let inventory =
        tokio::spawn(async move { read.inventory(device_id(), Cause::Collection).await });
    // The facts take 5 requests and the name again, and then the list begins.
    bench.pass(9 * SECOND).await;
    let began = bench.now().monotonic();
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    let took = bench.now().monotonic().checked_duration_since(began);
    // At most one request of the list, then five to read the slots, the write, five more, and three for the
    // flags of the value read back: the device's name before and after them.
    assert!(took.unwrap() <= 16 * SECOND, "{took:?}");
    assert!(!inventory.is_finished());
    let found = finished(&bench, Box::pin(inventory))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.points.len(), Point::ALL.len());
    assert_eq!(found.stopped, None);
}
