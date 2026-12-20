//! What a release goes by, and what a write or a release finds afterwards.

use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::PropertyValue;
use kelva_base::id::DeviceId;
use kelva_bench_device::{Instead, Point};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, DeviceIdentity, NotSent, Value, WriteAnswer, WriteBlocked, WriteOrder,
};

use crate::orders::{SETPOINT, claim, collecting, finished, release, release_at, slots, write};
use crate::support::{Bench, INSTANCE, POLL, SECOND, point, source, written};

const OURS: PropertyValue = PropertyValue::Real(21.0);

#[tokio::test(start_paused = true)]
async fn a_release_goes_to_the_place_of_the_claim_whatever_became_of_the_point() {
    let (bench, device, _updates) = collecting().await;
    let place = bench.write.place_of(point(1)).unwrap();
    let named = place.to_string();
    let moved = write(&bench, 21.0);

    // The point is somewhere else now.
    let fan = vec![source(1, Point::SupplyFanCommand.object())];
    bench.read.unwatch(&[point(1)]);
    let _elsewhere = bench.read.watch(fan).unwrap();
    bench.pass(POLL).await;
    assert_ne!(bench.write.place_of(point(1)).unwrap(), place);
    let applied = finished(&bench, bench.write.apply(moved)).await;
    assert_eq!(applied, Err(NotSent::Moved));
    assert_eq!(written(&bench.link), []);

    // It is collected, or nothing is at all.
    for nothing_is_collected in [false, true] {
        if nothing_is_collected {
            bench.read.unwatch(&[point(1), point(2), point(3)]);
            bench.pass(POLL).await;
            let blocked = bench.write.may_write(place.device);
            assert!(blocked.is_err());
        }
        device.write_slot(SETPOINT, 8, OURS).await.unwrap();
        let place = bench.write.place_named(&named).unwrap();
        assert_eq!(bench.write.may_release(&place), Ok(()));
        let levels = finished(&bench, bench.write.inspect(place.clone())).await;
        let held = levels.unwrap().at(Some(8)).cloned();
        assert_eq!(held, Some(Ok(Value::Number(21.0))));
        let released = bench.write.release(release_at(place, &[21.0]));
        let released = finished(&bench, released).await.unwrap();
        assert_eq!(released.answer, WriteAnswer::Accepted);
        assert_eq!(slots(&device).await.0, PropertyValue::Null);
    }
}

#[tokio::test(start_paused = true)]
async fn a_release_without_collection_goes_to_the_right_device_only() {
    let (bench, _device, updates) = collecting().await;
    let place = bench.write.place_of(point(1)).unwrap();
    let released = |bench: &Bench| {
        let order = release_at(place.clone(), &[21.0]);
        bench.write.release(order)
    };
    let other = bench.start_device(INSTANCE + 1).await;
    other.write_slot(SETPOINT, 8, OURS).await.unwrap();
    bench.pass(POLL).await;
    let blocked = Err(NotSent::Blocked(WriteBlocked::Replaced));
    assert_eq!(finished(&bench, released(&bench)).await, blocked);

    // No regular read tells any more who is there. So the release asks, every time.
    drop(updates);
    bench.pass(POLL).await;
    for _ in 0..2 {
        let done = finished(&bench, released(&bench)).await;
        assert_eq!(done, Err(NotSent::Unread(CallError::WrongDevice)));
    }
    assert_eq!(written(&bench.link), []);
    assert_eq!(slots(&other).await.0, OURS);

    let device = bench.start_device(INSTANCE).await;
    device.write_slot(SETPOINT, 8, OURS).await.unwrap();
    let done = finished(&bench, released(&bench)).await.unwrap();
    assert_eq!(done.answer, WriteAnswer::Accepted);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
    assert_eq!(written(&bench.link).len(), 1);
}

/// The only point that is left is one that the device never answers for, so it counts as lost.
#[tokio::test(start_paused = true)]
async fn a_device_that_counts_as_lost_is_released_if_it_answers_and_written_nothing() {
    let (bench, device) = Bench::with_device().await;
    let fan = Point::SupplyFanCommand.object();
    let updates = bench.watch(&[SETPOINT]);
    let _silent = bench.read.watch(vec![source(2, fan)]).unwrap();
    bench.settle().await;
    let late = write(&bench, 22.0);
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    assert_eq!(applied.unwrap().answer, WriteAnswer::Accepted);
    let place = late.place.clone();
    device.ignore(fan);
    drop(updates);
    bench.pass(60 * SECOND).await;
    let blocked = bench.write.may_write(place.device);
    let is_lost = matches!(blocked, Err(WriteBlocked::DeviceLost(_)));
    assert!(is_lost, "{blocked:?}");
    assert_eq!(bench.write.may_release(&place), Ok(()));
    assert!(finished(&bench, bench.write.apply(late)).await.is_err());

    // It is really gone for a while.
    device.stop_answering();
    let released = bench.write.release(release_at(place.clone(), &[21.0]));
    let released = finished(&bench, released).await;
    assert_eq!(released, Err(NotSent::Unread(CallError::NoAnswer)));
    device.resume_answering();
    assert_eq!(written(&bench.link).len(), 1);

    let levels = finished(&bench, bench.write.inspect(place.clone())).await;
    let held = levels.unwrap().at(Some(8)).cloned();
    assert_eq!(held, Some(Ok(Value::Number(21.0))));
    let released = bench.write.release(release_at(place, &[21.0]));
    let released = finished(&bench, released).await.unwrap();
    assert_eq!(released.answer, WriteAnswer::Accepted);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
    assert_eq!(written(&bench.link).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_place_of_another_device_is_neither_found_nor_looked_at_nor_released() {
    let (bench, _device, _updates) = collecting().await;
    let place = bench.write.place_of(point(1)).unwrap();
    let mut elsewhere = place.clone();
    elsewhere.identity = DeviceIdentity::Bacnet(INSTANCE + 1);
    let mut another = place.clone();
    another.device = DeviceId::mint(std::time::UNIX_EPOCH, [7; 10]).unwrap();
    let sent = bench.link.sent_by_node().len();
    for place in [elsewhere.clone(), another] {
        let released = bench.write.release(release_at(place.clone(), &[21.0]));
        assert_eq!(finished(&bench, released).await, Err(NotSent::OtherDevice));
        let levels = finished(&bench, bench.write.inspect(place)).await;
        assert_eq!(levels, Err(NotSent::OtherDevice));
    }
    let named = |text: &str| bench.write.place_named(text);
    assert_eq!(named(&elsewhere.to_string()), Err(NotSent::OtherDevice));
    assert_eq!(named(&place.to_string()), Ok(place));
    for text in ["", "somewhere", "bacnet:1001", "\u{7}"] {
        assert_eq!(named(text), Err(NotSent::NotCommandable), "{text:?}");
    }
    assert_eq!(bench.link.sent_by_node().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn a_release_whose_answer_is_lost_is_sent_once_and_a_look_finds_the_slot_empty() {
    let (bench, device, _updates) = collecting().await;
    device.write_slot(SETPOINT, 8, OURS).await.unwrap();
    device.answer_after(SECOND / 2);
    let released = tokio::spawn(bench.write.release(release(&bench, &[21.0])));
    bench.pass(SECOND * 3 / 4).await;
    assert_eq!(written(&bench.link).len(), 1);
    device.lose_answers();
    let report = finished(&bench, Box::pin(released)).await.unwrap().unwrap();
    assert!(report.taken);
    assert_eq!(report.answer, WriteAnswer::Nothing);
    assert_eq!(report.after, Err(CallError::NoAnswer));
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
    device.resume_answering();
    bench.pass(60 * SECOND).await;
    let place = bench.write.place_of(point(1)).unwrap();
    let levels = finished(&bench, bench.write.inspect(place)).await;
    assert_eq!(levels.unwrap().at(Some(8)), None);
    assert_eq!(written(&bench.link).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_value_lands_under_a_stronger_slot_and_is_released_there() {
    let (bench, device, _updates) = collecting().await;
    let stronger = PropertyValue::Real(30.0);
    device.write_slot(SETPOINT, 5, stronger).await.unwrap();
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
    let after = applied.unwrap().after.unwrap();
    assert_eq!(after.at(Some(8)), Some(&Ok(Value::Number(21.0))));
    assert_eq!(after.in_control(), Some(5));
    assert_eq!(after.present, Ok(Value::Number(30.0)));
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    let after = released.unwrap().after.unwrap();
    assert_eq!(after.at(Some(8)), None);
    assert_eq!(after.in_control(), Some(5));
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
}

#[tokio::test(start_paused = true)]
async fn the_report_of_a_write_holds_what_the_device_made_of_the_value() {
    let (bench, device, _updates) = collecting().await;
    let rounds = &bench.rounds_writes;
    rounds.store(true, std::sync::atomic::Ordering::Relaxed);
    let applied = finished(&bench, bench.write.apply(write(&bench, 21.25))).await;
    let after = applied.unwrap().after.unwrap();
    assert_eq!(after.at(Some(8)), Some(&Ok(Value::Number(21.0))));
    // What was sent does not release it, and what the device made of it does.
    let released = finished(&bench, bench.write.release(release(&bench, &[21.25]))).await;
    assert!(
        matches!(released, Err(NotSent::SlotTaken(_))),
        "{released:?}"
    );
    let released = finished(&bench, bench.write.release(release(&bench, &[21.0]))).await;
    assert_eq!(released.unwrap().answer, WriteAnswer::Accepted);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
}

#[tokio::test(start_paused = true)]
async fn a_slot_that_the_device_says_is_no_number_is_released_by_its_bits() {
    let (bench, device, _updates) = collecting().await;
    device.write_slot(SETPOINT, 8, OURS).await.unwrap();
    let no_number = f32::from_bits(0x7FC0_0001);
    let mut octets = vec![0; 16];
    let number = no_number.to_be_bytes();
    let value = std::iter::once(0x44).chain(number);
    octets.splice(7..8, value);
    let array = PropertyIdentifier::PRIORITY_ARRAY;
    device.answer_with(SETPOINT.object(), array, Instead::Octets(octets));
    let place = bench.write.place_of(point(1)).unwrap();
    let levels = finished(&bench, bench.write.inspect(place)).await.unwrap();
    let Some(Ok(Value::Number(reported))) = levels.at(Some(8)) else {
        panic!("{levels:?}");
    };
    assert!(reported.is_nan());
    for ours in [21.0, f64::NAN] {
        let released = finished(&bench, bench.write.release(release(&bench, &[ours]))).await;
        assert!(
            matches!(released, Err(NotSent::SlotTaken(_))),
            "{released:?}"
        );
    }
    assert_eq!(written(&bench.link), []);
    let released = finished(&bench, bench.write.release(release(&bench, &[*reported]))).await;
    assert_eq!(released.unwrap().answer, WriteAnswer::Accepted);
    assert_eq!(slots(&device).await.0, PropertyValue::Null);
}

#[tokio::test(start_paused = true)]
async fn a_mode_is_written_and_released_and_one_that_the_device_does_not_have_is_refused_by_it() {
    let (bench, device) = Bench::with_device().await;
    let selector = device.add_mode_selector(1).await.unwrap();
    let _updates = bench.read.watch(vec![source(1, selector)]).unwrap();
    bench.settle().await;
    let order = |mode, ours| WriteOrder {
        claim: claim(),
        point: point(1),
        place: bench.write.place_of(point(1)).unwrap(),
        value: Value::Multistate(mode),
        unit: None,
        level: Some(8),
        ours,
        deadline: bench.now().monotonic().saturating_add(60 * SECOND),
    };
    // The device has the modes 1 to 4.
    let applied = finished(&bench, bench.write.apply(order(5, Vec::new()))).await;
    let report = applied.unwrap();
    assert!(report.taken);
    assert!(
        matches!(report.answer, WriteAnswer::Refused(_)),
        "{report:?}"
    );
    assert_eq!(report.after.unwrap().at(Some(8)), None);

    let applied = finished(&bench, bench.write.apply(order(3, Vec::new()))).await;
    let after = applied.unwrap().after.unwrap();
    let mode = Value::Multistate(3);
    assert_eq!(after.at(Some(8)), Some(&Ok(mode.clone())));
    assert_eq!(after.present, Ok(mode.clone()));
    let mut release = release(&bench, &[]);
    release.ours = vec![mode];
    let released = finished(&bench, bench.write.release(release)).await;
    let after = released.unwrap().after.unwrap();
    assert_eq!(after.at(Some(8)), None);
    assert_eq!(after.present, Ok(Value::Multistate(1)));
    assert_eq!(written(&bench.link).len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_device_exchanged_between_the_write_and_the_look_after_it_is_found_out() {
    let limits = Limits {
        requests_per_second: 1,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let _updates = bench.watch(&[SETPOINT]);
    bench.pass(2 * SECOND).await;
    let applied = tokio::spawn(bench.write.apply(write(&bench, 21.0)));
    while written(&bench.link).is_empty() {
        bench.pass(SECOND / 20).await;
    }
    // The device took the write and said so. The look waits for the pace.
    bench.pass(SECOND / 10).await;
    assert_eq!(slots(&device).await.0, OURS);
    let other = bench.start_device(INSTANCE + 1).await;
    let report = finished(&bench, Box::pin(applied)).await.unwrap().unwrap();
    assert_eq!(report.answer, WriteAnswer::Accepted);
    assert_eq!(report.after, Err(CallError::WrongDevice));
    let place = bench.write.place_of(point(1)).unwrap();
    assert_eq!(bench.write.may_release(&place), Err(WriteBlocked::Replaced));
    assert_eq!(slots(&other).await.0, PropertyValue::Null);
    assert_eq!(written(&bench.link).len(), 1);
}
