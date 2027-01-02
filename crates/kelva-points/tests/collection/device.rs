//! A simulated device, the BACnet driver and the table, as a reader of the table sees them.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_encoding::apdu::{Apdu, UnconfirmedRequest, encode_apdu};
use bacnet_encoding::npdu::{Npdu, encode_npdu};
use bacnet_services::who_is::IAmRequest;
use bacnet_types::enums::{
    ErrorClass, ErrorCode, ObjectType, PropertyIdentifier, Segmentation, UnconfirmedServiceChoice,
};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use bytes::{Bytes, BytesMut};
use kelva_base::clock::{MonotonicTime, SimulatedClock};
use kelva_base::id::{DeviceId, NetworkId, PointId};
use kelva_base::supervision::{Heartbeat, Pulse, ROUND};
use kelva_bench_device::{
    DeviceOptions, InMemoryLink, Instead, Point as Simulated, SimulatedDevice,
};
use kelva_drivers::bacnet::{DeviceSettings, Limits, NetworkSettings, start_on};
use kelva_drivers::contract::{
    Cause, DeviceIdentity, Driver, PointAddress, PointSource, ScanScope, StationAddress,
};
use kelva_points::collection::Collector;
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::{BadCause, DeviceFlags, Value, Via};
use kelva_points::table::{Intake, LatestValues, PointState, Quality};
use kelva_points::text::FieldText;
use tokio::time::sleep;

mod stated_unit;
mod units;

const SECOND: Duration = Duration::from_secs(1);
const STEP: Duration = Duration::from_millis(50);

/// Three missed reads at the default poll interval.
const STALE_AFTER: Duration = Duration::from_secs(15);

/// The points that are read, with the ids 1, 2 and 3.
const READ: [Simulated; 3] = [
    Simulated::SupplyAirTemperature,
    Simulated::Freezestat,
    Simulated::SupplyFanStatus,
];

fn id(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// What the device `instance` announces of itself, as anyone can send it.
fn announced(instance: u32) -> Bytes {
    let announced = IAmRequest {
        object_identifier: ObjectIdentifier::new(ObjectType::DEVICE, instance).unwrap(),
        max_apdu_length: 1476,
        segmentation_supported: Segmentation::SEGMENTED_BOTH,
        vendor_id: 999,
    };
    let (mut service_request, mut payload, mut frame) =
        (BytesMut::new(), BytesMut::new(), BytesMut::new());
    announced.encode(&mut service_request);
    let request = Apdu::UnconfirmedRequest(UnconfirmedRequest {
        service_choice: UnconfirmedServiceChoice::I_AM,
        service_request: service_request.freeze(),
    });
    encode_apdu(&mut payload, &request).unwrap();
    let npdu = Npdu {
        payload: payload.freeze(),
        ..Npdu::default()
    };
    encode_npdu(&mut frame, &npdu).unwrap();
    frame.freeze()
}

/// A node that collects the three points from the device on `link`.
struct Node {
    clock: SimulatedClock,
    link: InMemoryLink,
    intake: Intake,
    latest: LatestValues,
    collector: Arc<Collector>,
    driver: Driver,
    /// What a look at the task that collects sees.
    pulse: Pulse,
}

/// A temperature in degrees Celsius.
fn celsius() -> Accepts {
    Accepts::Number {
        unit: Some(PointUnit {
            unit: Unit::DegreesCelsius,
            scale: Scale::Absolute,
        }),
        unit_is_stated: false,
        range: Some(-40.0..=80.0),
    }
}

impl Node {
    fn start() -> Self {
        Self::start_on(InMemoryLink::new())
    }

    fn start_on(link: InMemoryLink) -> Self {
        let accepts = [celsius(), Accepts::Boolean, Accepts::Boolean];
        let addresses = READ.map(|point| {
            let object = point.object();
            let object_type = u16::try_from(object.object_type().to_raw()).unwrap();
            PointAddress::present_value(object_type, object.instance_number())
        });
        Self::collecting(link, accepts.into_iter().zip(addresses).collect())
    }

    /// A node that collects these points, with the ids from 1 on.
    fn collecting(link: InMemoryLink, points: Vec<(Accepts, PointAddress)>) -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        let (accepts, addresses): (Vec<_>, Vec<_>) = points.into_iter().unzip();
        let points = (1..).zip(accepts).map(|(number, accepts)| Point {
            id: id(number),
            name: FieldText::new("A point of the simulated device"),
            accepts,
            stale_after: STALE_AFTER,
            enabled: true,
        });
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let heartbeat = Heartbeat::default();
        let pulse = heartbeat.pulse();
        let collector = Arc::new(Collector::new(intake.clone(), heartbeat));

        let device = DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap();
        let settings = NetworkSettings {
            network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            device: DeviceSettings {
                id: device,
                instance: DeviceOptions::default().instance,
                address: StationAddress::Ip(link.device_address()),
            },
            limits: Limits::default(),
        };
        let port = link.clone();
        let driver = start_on(settings, clock.clock(), Heartbeat::default(), move || {
            Ok(port.node_port())
        })
        .unwrap();
        let sources = (1..).zip(addresses).map(|(number, address)| PointSource {
            point: id(number),
            device,
            address,
        });
        let mut updates = driver.read.watch(sources.collect()).unwrap();
        let running = Arc::clone(&collector);
        tokio::spawn(async move { running.run(&mut updates).await });
        Self {
            clock,
            link,
            intake,
            latest,
            collector,
            driver,
            pulse,
        }
    }

    async fn start_device(&self, options: DeviceOptions) -> SimulatedDevice {
        SimulatedDevice::start_on(&self.link, options)
            .await
            .unwrap()
    }

    /// Lets `time` pass on both clocks.
    async fn pass(&self, time: Duration) {
        self.watch_for(time, |_| {}).await;
    }

    /// Lets `time` pass on both clocks, and shows every state on the way to `look`.
    async fn watch_for(&self, time: Duration, mut look: impl FnMut(&Self)) {
        let mut left = time;
        while !left.is_zero() {
            let step = left.min(STEP);
            self.clock.advance(step);
            sleep(step).await;
            left -= step;
            look(self);
        }
    }

    fn now(&self) -> MonotonicTime {
        self.clock.clock().now().monotonic()
    }

    fn qualities(&self) -> [Quality; 3] {
        [1, 2, 3].map(|number| self.latest.read(id(number)).unwrap().quality())
    }

    /// The qualities of the three points while `time` passes, each change once.
    async fn changes(&self, time: Duration) -> Vec<[Quality; 3]> {
        let mut seen = vec![self.qualities()];
        self.watch_for(time, |node| {
            let now = node.qualities();
            if seen.last() != Some(&now) {
                seen.push(now);
            }
        })
        .await;
        seen
    }

    fn temperature(&self) -> Option<f64> {
        match self.latest.read(id(1)).unwrap().state() {
            PointState::Ok {
                value: Value::Number(number),
                ..
            } => Some(*number),
            _ => None,
        }
    }

    fn down_reason(&self) -> String {
        match self.latest.read(id(1)).unwrap().state() {
            PointState::Down { reason, .. } => reason.as_str().to_owned(),
            other => panic!("{other:?}"),
        }
    }
}

/// There is no device, so all the points go down, and after that the driver has nothing to say.
#[tokio::test(start_paused = true)]
async fn the_task_that_collects_shows_that_it_goes_on_while_no_update_comes() {
    let mut node = Node::start();
    node.pass(60 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Down; 3]);
    let _ = node.pulse.look(Duration::ZERO);
    for second in 0..3600 {
        node.clock.advance(SECOND);
        sleep(SECOND).await;
        let silence = node.pulse.look(SECOND);
        assert!(silence <= ROUND, "{silence:?} at {second}");
    }
}

#[tokio::test(start_paused = true)]
async fn points_are_ok_then_down_when_the_device_stops_and_ok_again_only_after_a_new_read() {
    let node = Node::start();
    assert_eq!(node.qualities(), [Quality::NeverRead; 3]);
    let device = node.start_device(DeviceOptions::default()).await;
    node.pass(SECOND).await;

    // Values, with what the device says of them.
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
    assert_eq!(node.temperature(), Some(13.0));
    let reading = node.latest.read(id(1)).unwrap();
    let arrival = *reading.arrival().unwrap();
    assert_eq!(arrival.flags, Some(DeviceFlags::default()));
    assert_eq!(arrival.via, Via::FirstRead);
    node.pass(60 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);

    // The device stops. Its values go stale by their age, and then each point is down by name.
    device.stop_answering();
    let seen = node.changes(60 * SECOND).await;
    assert_eq!(
        seen,
        [[Quality::Ok; 3], [Quality::Stale; 3], [Quality::Down; 3]]
    );
    let reason = node.down_reason();
    assert_eq!(reason, "the device did not answer 3 requests in a row");
    let reading = node.latest.read(id(1)).unwrap();
    let PointState::Down { last, .. } = reading.state() else {
        panic!("{reading:?}");
    };
    assert_eq!(last.unwrap().value, &Value::Number(13.0));

    // It returns with another value. No point is ok before its own new answer.
    let written = PropertyValue::Real(21.5);
    device
        .set_value(Simulated::SupplyAirTemperature, written)
        .await
        .unwrap();
    device.resume_answering();
    let resumed = node.now();
    node.watch_for(120 * SECOND, |node| {
        for number in [1, 2, 3] {
            let reading = node.latest.read(id(number)).unwrap();
            if reading.quality() == Quality::Ok {
                assert!(reading.arrival().unwrap().received > resumed);
            }
        }
    })
    .await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
    assert_eq!(node.temperature(), Some(21.5));

    let counts = node.collector.counts();
    assert_eq!(counts.downs, 3);
    let refused = (counts.outdated, counts.after_now, counts.unknown);
    assert_eq!(refused, (0, 0, 0));
}

/// The node writes to no such device yet (AIO-536), and reads it like any other. The address is one that no machine
/// has (RFC 5737), and the link is in memory.
#[tokio::test(start_paused = true)]
async fn a_device_that_is_not_on_loopback_is_read_and_found_by_a_scan() {
    let link = InMemoryLink::new();
    link.move_device("192.0.2.2:47808".parse().unwrap());
    let node = Node::start_on(link);
    let device = node.start_device(DeviceOptions::default()).await;
    node.pass(SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
    assert_eq!(node.temperature(), Some(13.0));
    let written = PropertyValue::Real(21.5);
    let changed = device.set_value(Simulated::SupplyAirTemperature, written);
    changed.await.unwrap();
    node.pass(10 * SECOND).await;
    assert_eq!(node.temperature(), Some(21.5));

    let scope = ScanScope::BacnetInstances(0..=4_194_302);
    let scan = node.driver.read.scan(scope, Cause::Collection);
    let (found, ()) = tokio::join!(scan, node.pass(5 * SECOND));
    let found = found.unwrap();
    assert_eq!(found.len(), 1);
    let instance = DeviceOptions::default().instance;
    assert_eq!(found[0].identity, Some(DeviceIdentity::Bacnet(instance)));
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_never_answered_leaves_its_points_down_with_the_cause() {
    let node = Node::start();
    let seen = node.changes(60 * SECOND).await;
    assert_eq!(seen, [[Quality::NeverRead; 3], [Quality::Down; 3]]);
    assert!(node.down_reason().contains("did not answer"));
    let _device = node.start_device(DeviceOptions::default()).await;
    node.pass(61 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
}

#[tokio::test(start_paused = true)]
async fn no_point_looks_fresh_while_the_link_is_gone_or_another_device_answers() {
    let node = Node::start();
    let _device = node.start_device(DeviceOptions::default()).await;
    node.pass(7 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);

    node.link.cut_off_node();
    let seen = node.changes(120 * SECOND).await;
    assert_eq!(seen, [[Quality::Ok; 3], [Quality::Down; 3]]);
    assert!(node.down_reason().contains("the driver failed"));
    node.link.reconnect_node();
    node.pass(61 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);

    let other = DeviceOptions {
        instance: DeviceOptions::default().instance + 1,
        ..DeviceOptions::default()
    };
    let _other = node.start_device(other).await;
    let seen = node.changes(120 * SECOND).await;
    // The old device may have been asked for the last time before or after the other one started.
    assert!(seen.len() <= 2, "{seen:?}");
    assert_eq!(seen.last(), Some(&[Quality::Down; 3]));
    assert!(node.down_reason().contains("another device"));
}

#[tokio::test(start_paused = true)]
async fn a_point_disabled_while_its_device_stops_answering_reads_down_once_enabled_until_it_answers()
 {
    let node = Node::start();
    let device = node.start_device(DeviceOptions::default()).await;
    node.pass(SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);

    // The driver goes on reading the point, and the table takes nothing of it.
    node.intake.set_enabled(id(1), false).unwrap();
    node.pass(10 * SECOND).await;
    device.stop_answering();
    node.pass(60 * SECOND).await;
    let lost = [Quality::Disabled, Quality::Down, Quality::Down];
    assert_eq!(node.qualities(), lost);

    // The driver told the loss once, and does not tell it again for a point that is enabled.
    let downs = node.collector.counts().downs;
    assert_eq!(downs, 3);
    node.intake.set_enabled(id(1), true).unwrap();
    let enabled = node.now();
    node.pass(60 * SECOND).await;
    assert_eq!(node.collector.counts().downs, downs);
    assert_eq!(node.qualities(), [Quality::Down; 3]);
    assert_eq!(
        node.down_reason(),
        "the device did not answer 3 requests in a row"
    );
    let found = |number| match node.latest.read(id(number)).unwrap().state() {
        PointState::Down { at, last, .. } => (at, last.is_some()),
        other => panic!("{other:?}"),
    };
    // Found with the others, and with no value from before the disabling beside it.
    assert_eq!(found(1), (found(2).0, false));
    assert!(found(1).0.monotonic() < enabled);

    device.resume_answering();
    node.watch_for(120 * SECOND, |node| {
        let reading = node.latest.read(id(1)).unwrap();
        if let Some(arrival) = reading.arrival() {
            assert!(arrival.received > enabled, "{reading:?}");
        }
    })
    .await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
}

#[tokio::test(start_paused = true)]
async fn a_point_disabled_while_another_device_answers_in_its_place_reads_down_for_that_once_enabled()
 {
    let node = Node::start();
    let _device = node.start_device(DeviceOptions::default()).await;
    node.pass(7 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);

    node.intake.set_enabled(id(1), false).unwrap();
    let other = DeviceOptions {
        instance: DeviceOptions::default().instance + 1,
        ..DeviceOptions::default()
    };
    let _other = node.start_device(other).await;
    node.pass(120 * SECOND).await;
    let replaced = [Quality::Disabled, Quality::Down, Quality::Down];
    assert_eq!(node.qualities(), replaced);

    node.intake.set_enabled(id(1), true).unwrap();
    node.pass(60 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Down; 3]);
    assert!(node.down_reason().contains("another device"));
}

#[tokio::test(start_paused = true)]
async fn another_device_that_is_told_of_late_takes_down_what_was_read_in_the_meantime() {
    let node = Node::start();
    let device = node.start_device(DeviceOptions::default()).await;
    device.answer_after(SECOND);
    node.pass(4 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
    let instance = DeviceOptions::default().instance + 1;
    let scope = ScanScope::BacnetInstances(0..=4_194_302);
    let scan = node.driver.read.scan(scope, Cause::Collection);
    let mut received = None;
    let (found, ()) = tokio::join!(scan, async {
        // Another device says that it is there while a regular read is under way. So many others do at the
        // same time that the stack loses its announcement for the scan, which has it in its result only.
        // Each of them takes the place of the one before, which is two things to hear of.
        node.pass(3 * SECOND / 2).await;
        node.link.hand_to_node(announced(instance));
        let mut neighbour = InMemoryLink::DEVICE_MAC;
        neighbour[5] ^= 1;
        for other in 1..=200 {
            let frame = announced(instance + other);
            node.link.hand_to_node_from(neighbour, frame);
        }
        node.pass(SECOND).await;
        // The answer to that read counts, and it is newer than what was found.
        assert_eq!(node.qualities(), [Quality::Ok; 3]);
        received = Some(node.latest.read(id(1)).unwrap().arrival().unwrap().received);
        node.pass(SECOND).await;
    });
    assert_eq!(found.unwrap().len(), 2);
    assert!(node.clock.clock().now().monotonic() > received.unwrap());
    assert_eq!(node.qualities(), [Quality::Down; 3]);
    assert!(node.down_reason().contains("another device"));
    assert_eq!(node.collector.counts().outdated, 0);
    // It was not true, and the next regular read says so.
    node.pass(5 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_stops_leaves_its_points_down() {
    let node = Node::start();
    let _device = node.start_device(DeviceOptions::default()).await;
    node.pass(SECOND).await;
    let latest = node.latest.clone();
    node.driver.task.stop().await;
    sleep(STEP).await;
    for number in [1, 2, 3] {
        assert_eq!(latest.read(id(number)).unwrap().quality(), Quality::Down);
    }
}

#[tokio::test(start_paused = true)]
async fn one_wrong_answer_makes_one_point_bad_and_leaves_the_others() {
    let node = Node::start();
    let device = node.start_device(DeviceOptions::default()).await;
    node.pass(SECOND).await;
    let air = Simulated::SupplyAirTemperature.object();
    let cause = |node: &Node| match node.latest.read(id(1)).unwrap().state() {
        PointState::Bad { cause, last } => {
            assert_eq!(last.unwrap().value, &Value::Number(13.0));
            cause.clone()
        }
        other => panic!("{other:?}"),
    };
    let value = PropertyIdentifier::PRESENT_VALUE;
    for (number, expected) in [
        (f32::NAN, BadCause::NotFinite),
        (80.5, BadCause::OutOfRange),
    ] {
        device.answer_with(air, value, Instead::Value(PropertyValue::Real(number)));
        node.pass(5 * SECOND).await;
        assert_eq!(cause(&node), expected);
        assert_eq!(node.qualities()[1..], [Quality::Ok; 2]);
    }
    device.answer_truly();
    // Degrees Fahrenheit, as after someone set the controller up anew.
    let unit = Instead::Value(PropertyValue::Enumerated(64));
    device.answer_with(air, PropertyIdentifier::UNITS, unit);
    node.pass(5 * SECOND).await;
    let BadCause::Unreadable(text) = cause(&node) else {
        panic!("{:?}", cause(&node));
    };
    assert!(text.as_str().contains("not the point's unit"), "{text:?}");
    device.answer_truly();
    node.pass(5 * SECOND).await;
    assert_eq!(node.qualities(), [Quality::Ok; 3]);
}

#[tokio::test(start_paused = true)]
async fn a_number_in_fahrenheit_never_passes_for_celsius_when_its_unit_goes_missing() {
    let node = Node::start();
    let device = node.start_device(DeviceOptions::default()).await;
    node.pass(SECOND).await;
    assert_eq!(node.temperature(), Some(13.0));

    let air = Simulated::SupplyAirTemperature.object();
    let (value, units) = (PropertyIdentifier::PRESENT_VALUE, PropertyIdentifier::UNITS);
    let in_fahrenheit = Instead::Value(PropertyValue::Real(55.4));
    device.answer_with(air, value, in_fahrenheit);
    for unit in [
        Instead::Value(PropertyValue::Enumerated(64)),
        Instead::Nothing,
        Instead::Value(PropertyValue::Null),
        // Text in a character set that does not exist.
        Instead::Octets(vec![0x73, 0x63, b'o', b'n']),
        Instead::Error(ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED),
    ] {
        device.answer_with(air, units, unit.clone());
        node.pass(5 * SECOND).await;
        let expected = [Quality::Bad, Quality::Ok, Quality::Ok];
        assert_eq!(node.qualities(), expected, "{unit:?}");
    }
    device.answer_truly();
    node.pass(5 * SECOND).await;
    assert_eq!(node.temperature(), Some(13.0));
}

#[tokio::test(start_paused = true)]
async fn a_number_passes_for_celsius_only_when_the_device_says_that_this_very_value_is() {
    let of = |object_type, property, index| PointAddress::Bacnet {
        object_type,
        instance: 1,
        property,
        index,
    };
    let value = PropertyIdentifier::PRESENT_VALUE.to_raw();
    let plain = || Accepts::Number {
        unit: None,
        unit_is_stated: false,
        range: None,
    };
    let (the_loop, vendors) = (of(12, value, None), of(300, value, None));
    let default = of(2, PropertyIdentifier::RELINQUISH_DEFAULT.to_raw(), None);
    // The output of a loop, the relinquish default of a setpoint and a value of a vendor's own object
    // type, each for a point in degrees Celsius and for one that declares no unit.
    let addresses = [the_loop, default, vendors];
    let points = addresses.map(|address| [(celsius(), address), (plain(), address)]);
    let node = Node::collecting(InMemoryLink::new(), points.concat());
    let device = node.start_device(DeviceOptions::default()).await;
    let object = |number| ObjectIdentifier::new(ObjectType::from_raw(number), 1).unwrap();
    let is = |number, property, value| {
        device.answer_with(object(number), property, Instead::Value(value));
    };
    let unit = |unit| PropertyValue::Enumerated(unit);
    let (celsius, fahrenheit) = (unit(62), unit(64));
    is(
        12,
        PropertyIdentifier::PRESENT_VALUE,
        PropertyValue::Real(55.4),
    );
    is(12, PropertyIdentifier::OUTPUT_UNITS, fahrenheit);
    is(
        2,
        PropertyIdentifier::RELINQUISH_DEFAULT,
        PropertyValue::Real(13.0),
    );
    is(
        300,
        PropertyIdentifier::PRESENT_VALUE,
        PropertyValue::Real(55.4),
    );
    // What the object says of another value of its own is not said of this one.
    for number in [2, 12, 300] {
        is(number, PropertyIdentifier::UNITS, celsius.clone());
    }
    node.pass(6 * SECOND).await;
    for (number, expected) in [
        (1, "which is not the point's unit"),
        (3, "the unit of the value is not known"),
        (5, "the unit of the value is not known"),
    ] {
        let reading = node.latest.read(id(number)).unwrap();
        let PointState::Bad { cause, .. } = reading.state() else {
            panic!("{number}: {reading:?}");
        };
        let BadCause::Unreadable(text) = cause else {
            panic!("{number}: {cause:?}");
        };
        assert!(text.as_str().contains(expected), "{number}: {text:?}");
        // Nothing depends on the unit where none is declared.
        let plain = node.latest.read(id(number + 1)).unwrap();
        assert_eq!(plain.quality(), Quality::Ok, "{number}");
    }

    is(12, PropertyIdentifier::OUTPUT_UNITS, celsius);
    node.pass(5 * SECOND).await;
    assert_eq!(node.temperature(), Some(f64::from(55.4_f32)));
}
