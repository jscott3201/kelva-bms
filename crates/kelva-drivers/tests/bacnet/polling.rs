//! Regular reads of a device that answers.

use std::time::Duration;

use bacnet_types::enums::{ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{Instead, Point};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    BacnetError, Collected, Covers, DeviceState, DeviceUnit, Flags, NetworkState, Operation,
    Outcome, PointAddress, PointSource, ProtocolError, ReadProblem, Reason, Value, Via,
    WatchRefused,
};

use crate::support::{Bench, POLL, READ, SECOND, downs, inputs, point, samples, source, values};

#[tokio::test(start_paused = true)]
async fn values_arrive_with_the_devices_unit_its_flags_and_the_time_of_the_answer() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;

    let found = samples(&mut updates).await;
    let points: Vec<_> = found.iter().map(|sample| sample.point).collect();
    assert_eq!(points, [point(1), point(2), point(3)]);
    assert_eq!(
        values(&found),
        [
            Value::Number(13.0),
            Value::Boolean(false),
            Value::Boolean(false)
        ]
    );
    let units: Vec<_> = found.iter().map(|sample| sample.unit).collect();
    let celsius = DeviceUnit::Bacnet(62);
    assert_eq!(units, [Ok(Some(celsius)), Ok(None), Ok(None)]);
    for sample in &found {
        // The device sent flags and none of them is set, which is not the same as none sent.
        assert_eq!(sample.flags, Some(Flags::default()));
        assert_eq!(sample.via, Via::FirstRead);
        assert_eq!(sample.device_time, None);
        assert!(bench.is_fresh(sample.arrived));
        let state = bench.read.collection(sample.point).unwrap();
        assert_eq!(state.collected, Collected::Polled(Reason::PollOnly));
        let last = bench.exchanges().pop().unwrap();
        assert_eq!(state.last_exchange, Some(last.id));
    }
    let health = bench.read.health();
    assert_eq!(health.state, NetworkState::Up);
    assert_eq!((health.restarts, health.last_failure), (0, None));
    let device = bench.device();
    assert_eq!((device.state, device.points), (DeviceState::Online, 3));
    assert_eq!(device.last_answer, Some(found[0].arrived));
}

#[tokio::test(start_paused = true)]
async fn each_flag_comes_as_the_device_set_it() {
    let (bench, device) = Bench::with_device().await;
    let air = Point::SupplyAirTemperature.object();
    let flags = bacnet_types::enums::PropertyIdentifier::STATUS_FLAGS;
    let mut updates = bench.watch(&READ[..1]);
    bench.settle().await;
    samples(&mut updates).await;

    for (bits, expected) in [
        (0b1000_0000, [true, false, false, false]),
        (0b0100_0000, [false, true, false, false]),
        (0b0010_0000, [false, false, true, false]),
        (0b0001_0000, [false, false, false, true]),
        (0b1111_0000, [true; 4]),
    ] {
        let sent = PropertyValue::BitString {
            unused_bits: 4,
            data: vec![bits],
        };
        device.answer_with(air, flags, kelva_bench_device::Instead::Value(sent));
        bench.pass(POLL).await;
        let found = samples(&mut updates).await[0].flags.unwrap();
        let Flags {
            in_alarm,
            fault,
            overridden,
            out_of_service,
        } = found;
        assert_eq!([in_alarm, fault, overridden, out_of_service], expected);
    }
}

#[tokio::test(start_paused = true)]
async fn all_points_are_read_in_one_request_at_every_poll_interval() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    for polls in 1..=3_u64 {
        device
            .set_value(
                Point::SupplyAirTemperature,
                PropertyValue::Real(13.0 + polls as f32),
            )
            .await
            .unwrap();
        bench.pass(POLL).await;
        let found = samples(&mut updates).await;
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].value, Ok(Value::Number(13.0 + polls as f64)));
        assert!(found.iter().all(|sample| sample.via == Via::Poll));
        assert_eq!(bench.exchanges().len() as u64, 1 + polls);
    }
    for record in bench.exchanges() {
        let Covers::Call { requests, .. } = record.covers else {
            panic!("{record:?}");
        };
        assert_eq!((requests, record.outcome), (1, Outcome::Answered));
        assert_eq!(record.operation, Some(Operation::Poll));
    }
    assert_eq!(bench.link.sent_by_node().len(), 4);
    assert_eq!(bench.read.health().late_polls, 0);
}

#[tokio::test(start_paused = true)]
async fn a_network_without_watched_points_is_silent() {
    let (bench, _device) = Bench::with_device().await;
    bench.pass(10 * POLL).await;
    assert_eq!(bench.link.sent_by_node().len(), 0);
    assert_eq!(bench.device().state, DeviceState::NotAsked);
    assert_eq!(bench.read.health().state, NetworkState::Up);
}

#[tokio::test(start_paused = true)]
async fn a_point_watched_later_is_read_at_once_and_alone() {
    let (bench, _device) = Bench::with_device().await;
    let mut first = bench.watch(&READ[..1]);
    bench.pass(2 * SECOND).await;
    samples(&mut first).await;

    let later = vec![source(9, Point::Freezestat.object())];
    let mut second = bench.read.watch(later).unwrap();
    bench.settle().await;
    let found = samples(&mut second).await;
    assert_eq!((found.len(), found[0].via), (1, Via::FirstRead));
    assert_eq!(samples(&mut first).await, []);
    // Both follow the one schedule from then on.
    bench.pass(3 * SECOND).await;
    assert_eq!(samples(&mut first).await.len(), 1);
    assert_eq!(samples(&mut second).await.len(), 1);
    assert_eq!(bench.exchanges().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_point_that_is_no_longer_watched_is_no_longer_read() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    // What waits for it is taken back too.
    bench.read.unwatch(&[point(1), point(77)]);
    let left: Vec<_> = samples(&mut updates)
        .await
        .iter()
        .map(|one| one.point)
        .collect();
    assert_eq!(left, [point(2), point(3)]);
    assert_eq!(bench.read.collection(point(1)), None);
    bench.pass(POLL).await;
    assert_eq!(samples(&mut updates).await.len(), 2);

    bench.read.unwatch(&[point(2), point(3)]);
    assert_eq!(updates.next().await, None);
    let sent = bench.link.sent_by_node().len();
    bench.pass(3 * POLL).await;
    assert_eq!(bench.link.sent_by_node().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn the_points_of_a_stream_that_was_dropped_are_no_longer_read() {
    let (bench, _device) = Bench::with_device().await;
    let updates = bench.watch(&READ);
    bench.settle().await;
    drop(updates);
    let sent = bench.link.sent_by_node().len();
    bench.pass(3 * POLL).await;
    assert_eq!(bench.link.sent_by_node().len(), sent);
    assert_eq!(bench.device().points, 0);
    // The points are free to be watched again.
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    assert_eq!(samples(&mut updates).await.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn one_point_that_cannot_be_watched_refuses_the_whole_call() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ[..1]);
    let good = source(5, Point::Freezestat.object());
    let elsewhere = kelva_base::id::DeviceId::mint(std::time::UNIX_EPOCH, [9; 10]).unwrap();
    let of_another_device = PointSource {
        device: elsewhere,
        ..source(6, Point::Freezestat.object())
    };
    let nowhere = PointSource {
        address: PointAddress::present_value(0, u32::MAX),
        ..source(7, Point::Freezestat.object())
    };
    let watched = source(1, Point::Freezestat.object());
    for (bad, refused) in [
        (of_another_device, WatchRefused::UnknownDevice(elsewhere)),
        (nowhere, WatchRefused::InvalidAddress(point(7))),
        (watched, WatchRefused::AlreadyWatched(point(1))),
        (good.clone(), WatchRefused::AlreadyWatched(point(5))),
    ] {
        let found = bench.read.watch(vec![good.clone(), bad]).unwrap_err();
        assert_eq!(found, refused);
        assert_eq!(bench.read.collection(point(5)), None);
    }
    assert_eq!(bench.device().points, 1);
    // An empty call is a stream that has ended.
    let mut none = bench.read.watch(vec![]).unwrap();
    assert_eq!(none.next().await, None);
}

#[tokio::test(start_paused = true)]
async fn more_points_than_fit_in_one_request_are_read_in_several() {
    let (bench, _device) = Bench::with_device().await;
    let input = |number| ObjectIdentifier::new(ObjectType::ANALOG_INPUT, number).unwrap();
    let many = (1..=25).map(|number| source(number, input(number.into())));
    let mut updates = bench.read.watch(many.collect()).unwrap();
    bench.pass(SECOND).await;
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 25);
    assert_eq!(found[0].value, Ok(Value::Number(13.0)));
    // The device has only the first. Each of the others says so for itself.
    let unknown = ProtocolError::Bacnet(BacnetError::Error { class: 1, code: 31 });
    for sample in &found[1..] {
        assert_eq!(sample.value, Err(ReadProblem::Refused(unknown)));
    }
    let records = bench.exchanges();
    assert_eq!(records.len(), 3);
    for record in &records {
        assert!(
            matches!(record.covers, Covers::Call { requests: 1, .. }),
            "{record:?}"
        );
    }
    assert_eq!(records[1].outcome, Outcome::AnsweredInPart { problems: 10 });
}

#[tokio::test(start_paused = true)]
async fn a_device_that_reads_one_property_at_a_time_is_read_and_its_values_are_not_made_younger() {
    let (bench, device) = Bench::with_device().await;
    device.refuse_multiple();
    let mut updates = bench.watch(&READ[..2]);
    bench.pass(4 * SECOND).await;
    let first = samples(&mut updates).await;
    assert_eq!(values(&first), [Value::Number(13.0), Value::Boolean(false)]);
    bench.pass(POLL).await;
    let second = samples(&mut updates).await;
    assert_eq!(values(&second), values(&first));
    assert_eq!(second[0].flags, Some(Flags::default()));

    let records = bench.exchanges();
    let [learns, knows] = &records[..] else {
        panic!("{records:?}");
    };
    // The device's name, three properties of the one and two of the other, and the name again. The
    // first call also learns that the device knows no better.
    for (record, sample, sent) in [(learns, &first[0], 8), (knows, &second[1], 7)] {
        let Covers::Call {
            requests, waited, ..
        } = record.covers
        else {
            panic!("{record:?}");
        };
        assert_eq!(requests, sent);
        assert!(waited > Duration::ZERO);
        assert!(record.ended.monotonic() > record.began.monotonic());
        assert_eq!(sample.arrived, record.began);
    }
}

#[tokio::test(start_paused = true)]
async fn a_plan_that_does_not_fit_runs_late_and_the_health_says_so() {
    let limits = Limits {
        poll_interval: SECOND,
        requests_per_second: 1,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    device.refuse_multiple();
    let mut updates = bench.watch(&READ);
    bench.pass(60 * SECOND).await;
    let health = bench.read.health();
    assert_eq!(health.state, NetworkState::Degraded);
    assert!(health.late_polls > 0);
    // It is slow and not broken, and it keeps to the limit.
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(samples(&mut updates).await.len(), 3);
    let sent = bench.link.sent_by_node().len();
    assert!((50..=62).contains(&sent), "{sent}");
}

#[tokio::test(start_paused = true)]
async fn points_watched_before_the_device_is_there_are_read_when_it_comes() {
    let bench = Bench::new(Limits::default());
    let mut updates = bench.watch(&READ);
    assert_eq!(
        bench.read.collection(point(1)).unwrap().collected,
        Collected::Waiting
    );
    bench.pass(30 * SECOND).await;
    let silent = downs(&mut updates).await;
    assert_eq!(silent.len(), 3);
    let _device = bench.start_device(crate::support::INSTANCE).await;
    bench.pass(60 * SECOND).await;
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].value, Ok(Value::Number(13.0)));
    assert_eq!(bench.device().state, DeviceState::Online);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_reads_one_property_at_a_time_keeps_up_with_13_points_and_says_when_it_does_not()
 {
    for (last, keeps_up) in [(13, true), (20, false)] {
        let (bench, device) = Bench::with_device().await;
        device.refuse_multiple();
        let mut updates = bench.read.watch(inputs(last)).unwrap();
        bench.pass(120 * SECOND).await;
        let health = bench.read.health();
        let expected = if keeps_up {
            NetworkState::Up
        } else {
            NetworkState::Degraded
        };
        assert_eq!(health.state, expected, "{last} points: {health:?}");
        assert_eq!(health.late_polls == 0, keeps_up, "{last} points");
        assert_eq!(bench.device().state, DeviceState::Online);
        assert_eq!(samples(&mut updates).await.len(), usize::from(last));
    }
}

#[tokio::test(start_paused = true)]
async fn a_loop_gives_the_unit_of_its_output_and_a_number_without_a_known_unit_says_so() {
    let (bench, device) = Bench::with_device().await;
    let value = PropertyIdentifier::PRESENT_VALUE;
    let the_loop = ObjectIdentifier::new(ObjectType::LOOP, 1).unwrap();
    let percent = Instead::Value(PropertyValue::Enumerated(98));
    device.answer_with(the_loop, PropertyIdentifier::OUTPUT_UNITS, percent);
    let output = Instead::Value(PropertyValue::Real(40.0));
    device.answer_with(the_loop, value, output.clone());
    let vendors = ObjectIdentifier::new(ObjectType::from_raw(300), 1).unwrap();
    device.answer_with(vendors, value, output);

    let points = vec![
        source(1, the_loop),
        source(2, vendors),
        source(3, Point::Freezestat.object()),
    ];
    let mut updates = bench.read.watch(points).unwrap();
    bench.settle().await;
    let found = samples(&mut updates).await;
    let units: Vec<_> = found.iter().map(|sample| sample.unit).collect();
    let expected = [
        Ok(Some(DeviceUnit::Bacnet(98))),
        Err(ReadProblem::NotAsked),
        Ok(None),
    ];
    assert_eq!(units, expected);
    assert_eq!(found[1].value, Ok(Value::Number(40.0)));
    // Nothing that the device was asked for is missing.
    assert_eq!(bench.exchanges()[0].outcome, Outcome::Answered);
}
