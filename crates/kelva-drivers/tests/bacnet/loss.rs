//! A device that stops, returns, is slow, refuses or is another one.

use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{Instead, Point};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, Collected, DeviceIdentity, DeviceState, DownReason, NetworkState, Operation,
    Outcome, Reason, Value, Via,
};

use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, downs, point, samples, source, values, waiting,
};

#[tokio::test(start_paused = true)]
async fn a_device_that_stops_takes_all_its_points_down_after_three_misses_and_not_before() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    let last = samples(&mut updates).await[0].arrived;
    device.stop_answering();

    // Each miss takes the request timeout of three seconds. The reads keep to their plan.
    bench.pass(POLL).await;
    for missed in 1..=2 {
        bench.pass(4 * SECOND).await;
        assert_eq!(bench.device().missed, missed);
        assert_eq!(bench.device().state, DeviceState::Online);
        assert_eq!(waiting(&mut updates).await, []);
        bench.pass(SECOND).await;
    }
    bench.pass(4 * SECOND).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    for down in &lost {
        assert_eq!(down.reason, DownReason::NoAnswer { missed: 3 });
        assert_eq!(down.at, lost[0].at);
        let state = bench.read.collection(down.point).unwrap();
        assert_eq!(state.collected, Collected::NotCollected(Reason::NoAnswer));
    }
    let health = bench.device();
    assert_eq!(health.state, DeviceState::Offline);
    assert_eq!(health.since, lost[0].at);
    assert_eq!(health.last_answer, Some(last));
    assert!(health.last_error.is_some());
    assert_eq!(bench.read.health().state, NetworkState::Degraded);

    // The same silence is told once.
    bench.pass(120 * SECOND).await;
    assert_eq!(waiting(&mut updates).await, []);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_returns_gives_each_point_a_first_read_again() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    device.stop_answering();
    bench.pass(30 * SECOND).await;
    let before = waiting(&mut updates).await.len();
    assert_eq!(before, 6);

    device
        .set_value(Point::SupplyAirTemperature, PropertyValue::Real(21.5))
        .await
        .unwrap();
    device.resume_answering();
    let resumed = bench.now();
    bench.pass(60 * SECOND).await;
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].value, Ok(Value::Number(21.5)));
    for sample in &found {
        assert!(sample.arrived.monotonic() > resumed.monotonic());
    }
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(bench.device().missed, 0);
    assert_eq!(bench.read.health().state, NetworkState::Up);
}

#[tokio::test(start_paused = true)]
async fn the_first_sample_after_a_loss_says_that_it_is_the_first() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    device.stop_answering();
    bench.pass(30 * SECOND).await;
    waiting(&mut updates).await;
    device.resume_answering();
    let mut first = Vec::new();
    while first.len() < 3 {
        bench.pass(SECOND / 10).await;
        first.extend(samples(&mut updates).await);
    }
    assert!(first.iter().all(|sample| sample.via == Via::FirstRead));
    bench.pass(POLL).await;
    let next = samples(&mut updates).await;
    assert!(next.iter().all(|sample| sample.via == Via::Poll));
}

#[tokio::test(start_paused = true)]
async fn one_lost_answer_changes_nothing_but_the_count() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    device.lose_answers();
    bench.pass(POLL + 4 * SECOND).await;
    assert_eq!(bench.device().missed, 1);
    device.resume_answering();
    bench.pass(POLL).await;
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|sample| sample.via == Via::Poll));
    assert_eq!(bench.device().missed, 0);
    assert!(bench.device().last_error.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_lost_device_is_asked_at_a_distance_that_doubles_up_to_its_limit() {
    let limits = Limits {
        longest_probe_wait: 20 * SECOND,
        ..Limits::default()
    };
    let bench = Bench::with_limits(limits).await.0;
    let _none = bench.start_device(INSTANCE).await.stop().await;
    let _updates = bench.watch(&READ);
    bench.pass(200 * SECOND).await;
    let probes: Vec<_> = bench
        .exchanges()
        .into_iter()
        .filter(|record| record.operation == Some(Operation::Probe))
        .collect();
    let waits: Vec<_> = probes
        .windows(2)
        .map(|pair| {
            let (ended, began) = (pair[0].ended.monotonic(), pair[1].began.monotonic());
            began.checked_duration_since(ended).unwrap().as_secs()
        })
        .collect();
    assert_eq!(waits[..2], [10, 20]);
    assert!(waits[2..].iter().all(|&wait| wait == 20), "{waits:?}");
    assert!(waits.len() > 4);
    assert!(
        probes
            .iter()
            .all(|probe| probe.outcome == Outcome::NoAnswer)
    );
}

#[tokio::test(start_paused = true)]
async fn a_point_watched_while_its_device_is_lost_is_down_at_once_and_the_device_is_asked() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(120 * SECOND).await;
    waiting(&mut updates).await;

    let mut late = bench
        .read
        .watch(vec![source(9, Point::SupplyFanCommand.object())])
        .unwrap();
    let down = downs(&mut late).await;
    assert_eq!(down.len(), 1);
    assert!(matches!(down[0].reason, DownReason::NoAnswer { .. }));
    assert!(bench.is_fresh(down[0].at));

    // Nobody waits for the long distance between two probes to learn that the device is back.
    device.resume_answering();
    let _another = bench
        .read
        .watch(vec![source(10, Point::SupplyFanCommand.object())])
        .unwrap();
    bench.settle().await;
    assert_eq!(values(&samples(&mut late).await), [Value::Boolean(false)]);
}

#[tokio::test(start_paused = true)]
async fn a_slow_device_is_online_until_it_is_slower_than_the_request_timeout() {
    let (bench, device) = Bench::with_device().await;
    device.answer_after(2 * SECOND);
    let mut updates = bench.watch(&READ);
    bench.pass(30 * SECOND).await;
    assert_eq!(samples(&mut updates).await.len(), 3);
    assert_eq!(bench.device().state, DeviceState::Online);
    let asked = bench.exchanges();
    let first = &asked[0];
    let took = first
        .ended
        .monotonic()
        .checked_duration_since(first.began.monotonic());
    assert_eq!(took, Some(2 * SECOND));

    // Every answer now comes after nobody waits for it, and none of them is taken for the next.
    device.answer_after(4 * SECOND);
    bench.pass(40 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Offline);
    let last = waiting(&mut updates).await.pop().unwrap();
    assert!(
        matches!(last, kelva_drivers::contract::Update::Down(_)),
        "{last:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn another_device_at_the_address_is_found_out_in_its_first_answer() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;

    let _other = bench.start_device(INSTANCE + 1).await;
    bench.pass(POLL).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert!(lost.iter().all(|down| down.reason == DownReason::Replaced));
    assert_eq!(bench.device().state, DeviceState::Replaced);
    let state = bench.read.collection(point(1)).unwrap();
    assert_eq!(state.collected, Collected::NotCollected(Reason::Replaced));
    let record = bench.exchanges().pop().unwrap();
    assert_eq!(record.outcome, Outcome::WrongDevice);
    bench.pass(60 * SECOND).await;
    assert_eq!(waiting(&mut updates).await, []);

    // The one that was meant comes back, after a restart.
    let _again = bench.start_device(INSTANCE).await;
    bench.pass(60 * SECOND).await;
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    assert_eq!(bench.device().state, DeviceState::Online);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_answers_for_the_one_configured_and_names_another_is_not_taken_for_it() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    let itself = ObjectIdentifier::new(ObjectType::DEVICE, INSTANCE).unwrap();
    let other = ObjectIdentifier::new(ObjectType::DEVICE, INSTANCE + 1).unwrap();
    let name = PropertyIdentifier::OBJECT_IDENTIFIER;
    let named = Instead::Value(PropertyValue::ObjectIdentifier(other));
    device.answer_with(itself, name, named);
    bench.pass(POLL).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert_eq!(lost[0].reason, DownReason::Replaced);
    let now = bench.read.read_now(&[point(1)], Cause::Collection).await;
    let lost = CallError::DeviceLost(DownReason::Replaced);
    assert_eq!(now.unwrap_err(), lost);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_lost_and_then_replaced_says_so() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(30 * SECOND).await;
    waiting(&mut updates).await;
    let _other = bench.start_device(INSTANCE + 1).await;
    bench.pass(60 * SECOND).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert!(lost.iter().all(|down| down.reason == DownReason::Replaced));
}

#[tokio::test(start_paused = true)]
async fn a_device_that_will_not_say_which_one_it_is_gives_no_values() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    let itself = ObjectIdentifier::new(ObjectType::DEVICE, INSTANCE).unwrap();
    let name = PropertyIdentifier::OBJECT_IDENTIFIER;
    let refused = Instead::Error(ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED);
    device.answer_with(itself, name, refused);
    bench.pass(30 * SECOND).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert_eq!(lost[0].reason, DownReason::Refused { missed: 3 });

    // Whatever else stands in the place of its name is not its name, and not another's.
    for instead in [
        Instead::Nothing,
        Instead::Value(PropertyValue::Null),
        // Text in a character set that does not exist.
        Instead::Octets(vec![0x73, 0x63, b'o', b'n']),
    ] {
        device.answer_truly();
        bench.pass(60 * SECOND).await;
        assert_eq!(samples(&mut updates).await.len(), 3);
        device.answer_with(itself, name, instead.clone());
        bench.pass(30 * SECOND).await;
        let lost = downs(&mut updates).await;
        assert_eq!(lost.len(), 3, "{instead:?}");
        let reason = DownReason::Unreadable { missed: 3 };
        assert_eq!(lost[0].reason, reason, "{instead:?}");
        let last = bench.exchanges().pop().unwrap();
        assert_eq!(last.outcome, Outcome::Unreadable);
    }
    assert_eq!(bench.read.health().restarts, 0);
}

#[tokio::test(start_paused = true)]
async fn a_lost_device_that_fails_in_another_way_says_the_new_reason_once() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(30 * SECOND).await;
    let silent = downs(&mut updates).await;
    assert!(matches!(silent[0].reason, DownReason::NoAnswer { .. }));

    let itself = ObjectIdentifier::new(ObjectType::DEVICE, INSTANCE).unwrap();
    let name = PropertyIdentifier::OBJECT_IDENTIFIER;
    device.answer_with(itself, name, Instead::Nothing);
    device.resume_answering();
    bench.pass(61 * SECOND).await;
    let garbled = downs(&mut updates).await;
    assert_eq!(garbled.len(), 3);
    assert!(matches!(garbled[0].reason, DownReason::Unreadable { .. }));
    assert!(garbled[0].at.monotonic() > silent[0].at.monotonic());
    bench.pass(120 * SECOND).await;
    assert_eq!(waiting(&mut updates).await, []);
}

#[tokio::test(start_paused = true)]
async fn the_health_names_both_devices_and_counts_each_replacement_once() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    let health = bench.device();
    assert_eq!(health.identity, Some(DeviceIdentity::Bacnet(INSTANCE)));
    assert_eq!((health.replacements, health.last_replacement), (0, None));

    for number in 1..=2 {
        let placed = bench.now().monotonic();
        // It knows no device by the number asked for, and is asked once more for its own.
        let _other = bench.start_device(INSTANCE + number).await;
        bench.pass(180 * SECOND).await;
        let health = bench.device();
        assert_eq!(health.state, DeviceState::Replaced);
        assert_eq!(health.identity, Some(DeviceIdentity::Bacnet(INSTANCE)));
        assert_eq!(health.replacements, u64::from(number));
        let found = health.last_replacement.unwrap();
        let by = DeviceIdentity::Bacnet(INSTANCE + number);
        assert_eq!(found.by, Some(by));
        assert_eq!(found.at, health.since);
        assert!(found.at.monotonic() >= placed);

        // The one that was configured ends it, and the last time stays known.
        let _again = bench.start_device(INSTANCE).await;
        bench.pass(60 * SECOND).await;
        let health = bench.device();
        assert_eq!(health.state, DeviceState::Online);
        assert_eq!(health.last_replacement, Some(found));
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_replaced_and_then_silent_was_replaced_once() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    let other = bench.start_device(INSTANCE + 1).await;
    bench.pass(60 * SECOND).await;
    other.stop_answering();
    bench.pass(120 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Replaced);
    other.resume_answering();
    bench.pass(120 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Replaced);
    assert_eq!(bench.device().replacements, 1);
    let Some(kelva_drivers::contract::Update::Down(last)) = waiting(&mut updates).await.pop()
    else {
        panic!("no down mark");
    };
    assert_eq!(last.reason, DownReason::Replaced);
}
