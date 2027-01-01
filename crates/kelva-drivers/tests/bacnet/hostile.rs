//! Answers that a faulty device gives, or one that means harm.

use std::time::Duration;

use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{Instead, Point, SimulatedDevice};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    BacnetError, CallError, Covers, DeviceState, NotSent, Outcome, PointAddress, PointSource,
    ProtocolError, ReadProblem, Sample, Updates, Value, WatchRefused, WriteAnswer,
};

use crate::orders::{collecting_with, finished, slots, write};
use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, i_am, person, point, samples, source, values,
};

const VALUE: PropertyIdentifier = PropertyIdentifier::PRESENT_VALUE;
const MINUTE: Duration = Duration::from_secs(60);

/// A network with the temperature as point 1 and the freezestat as point 2, already read once.
async fn bench() -> (Bench, SimulatedDevice, Updates) {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ[..2]);
    bench.settle().await;
    samples(&mut updates).await;
    (bench, device, updates)
}

/// The next sample of the temperature. The freezestat beside it must be as ever.
async fn next(bench: &Bench, updates: &mut Updates) -> Sample {
    bench.pass(POLL).await;
    let found = samples(updates).await;
    let [air, freezestat] = <[Sample; 2]>::try_from(found).unwrap();
    assert_eq!((air.point, freezestat.point), (point(1), point(2)));
    assert_eq!(freezestat.value, Ok(Value::Boolean(false)));
    assert!(freezestat.flags.is_some());
    assert_eq!(bench.device().state, DeviceState::Online);
    air
}

#[tokio::test(start_paused = true)]
async fn a_number_that_is_not_one_is_handed_on_for_the_intake_to_refuse() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    for number in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        device.answer_with(air, VALUE, Instead::Value(PropertyValue::Real(number)));
        let Ok(Value::Number(found)) = next(&bench, &mut updates).await.value else {
            panic!("{number}");
        };
        assert_eq!(found.to_bits(), f64::from(number).to_bits());
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_of_the_wrong_type_is_a_problem_of_its_point_alone() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    for wrong in [
        PropertyValue::Null,
        PropertyValue::Boolean(true),
        PropertyValue::Enumerated(1),
        PropertyValue::Unsigned(21),
        PropertyValue::CharacterString("21.5".into()),
        PropertyValue::List(vec![PropertyValue::Real(1.0), PropertyValue::Real(2.0)]),
    ] {
        device.answer_with(air, VALUE, Instead::Value(wrong.clone()));
        let found = next(&bench, &mut updates).await.value;
        assert!(
            matches!(found, Err(ReadProblem::WrongType { .. })),
            "{wrong:?}: {found:?}"
        );
        let outcome = bench.exchanges().pop().unwrap().outcome;
        assert_eq!(outcome, Outcome::AnsweredInPart { problems: 1 });
    }
}

#[tokio::test(start_paused = true)]
async fn an_error_for_one_property_is_the_problem_of_one_point() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    let denied = Instead::Error(ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED);
    device.answer_with(air, VALUE, denied);
    let found = next(&bench, &mut updates).await;
    let error = BacnetError::Error { class: 2, code: 27 };
    let problem = ReadProblem::Refused(ProtocolError::Bacnet(error));
    assert_eq!(found.value, Err(problem));
    assert!(problem.to_string().contains("read-access-denied"));
    // What the device did say beside it is kept.
    assert!(found.flags.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_unit_that_does_not_come_is_told_from_none_and_flags_are_not_made_up() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    let (flags, units) = (PropertyIdentifier::STATUS_FLAGS, PropertyIdentifier::UNITS);
    let long = PropertyValue::BitString {
        unused_bits: 0,
        data: vec![0xFF; 4],
    };
    let unknown = BacnetError::Error { class: 2, code: 32 };
    let wrong = |found| ReadProblem::WrongType { found };
    for (instead, problem) in [
        (Instead::Nothing, ReadProblem::LeftOut),
        (
            Instead::Error(ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY),
            ReadProblem::Refused(ProtocolError::Bacnet(unknown)),
        ),
        (
            Instead::Value(PropertyValue::Real(1.0)),
            wrong("a real number"),
        ),
        (Instead::Value(long), wrong("a bit string")),
    ] {
        device.answer_with(air, flags, instead.clone());
        device.answer_with(air, units, instead);
        let found = next(&bench, &mut updates).await;
        assert_eq!(found.value, Ok(Value::Number(13.0)));
        assert_eq!((found.flags, found.unit), (None, Err(problem)));
        let outcome = bench.exchanges().pop().unwrap().outcome;
        assert_eq!(outcome, Outcome::AnsweredInPart { problems: 1 });
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_about_an_object_nobody_asked_for_is_not_taken_for_the_one_asked() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    for other in [
        ObjectIdentifier::new(ObjectType::ANALOG_INPUT, 99).unwrap(),
        // One that is watched too: its own value stands.
        Point::Freezestat.object(),
    ] {
        device.answer_with(air, VALUE, Instead::OfAnotherObject(other));
        let found = next(&bench, &mut updates).await;
        assert_eq!(found.value, Err(ReadProblem::LeftOut));
    }
    device.answer_with(air, VALUE, Instead::Nothing);
    let found = next(&bench, &mut updates).await;
    assert_eq!(found.value, Err(ReadProblem::LeftOut));
}

#[tokio::test(start_paused = true)]
async fn text_is_cut_at_its_limit_kept_as_sent_and_its_octets_are_in_the_exchange_log() {
    let limits = Limits {
        longest_text: 300,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let object = ObjectIdentifier::new(ObjectType::CHARACTERSTRING_VALUE, 1).unwrap();
    let mut updates = bench.read.watch(vec![source(1, object)]).unwrap();
    let long = "x".repeat(1_000);
    for (sent, kept, cut) in [
        ("Occupied", "Occupied", false),
        (
            "fan\u{1b}[2J\non\u{202E}",
            "fan\u{1b}[2J\non\u{202E}",
            false,
        ),
        ("", "", false),
        (&long, &long[..300], true),
    ] {
        let text = PropertyValue::CharacterString(sent.into());
        device.answer_with(object, VALUE, Instead::Value(text));
        bench.pass(POLL).await;
        let Ok(Value::Text(found)) = samples(&mut updates).await.pop().unwrap().value else {
            panic!("{sent:?}");
        };
        assert_eq!((found.uncleaned(), found.is_cut()), (kept, cut));
        let record = bench.exchanges().pop().unwrap();
        let [raw] = &record.texts[..] else {
            panic!("{record:?}");
        };
        assert_eq!((raw.point, raw.cut), (point(1), false));
        assert!(raw.octets.ends_with(sent.as_bytes()));
    }

    // Text in a character set that does not exist, and a tag that promises more than there is.
    for octets in [vec![0x73, 0x63, b'o', b'n'], vec![0x75, 0x7F, 0x00]] {
        device.answer_with(object, VALUE, Instead::Octets(octets.clone()));
        bench.pass(POLL).await;
        let found = samples(&mut updates).await.pop().unwrap().value;
        assert!(found.is_err(), "{octets:?}: {found:?}");
        assert_eq!(bench.device().state, DeviceState::Online);
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_does_not_decode_as_a_whole_is_asked_for_again_piece_by_piece() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    // A tag that promises four octets and has one takes the rest of the answer with it.
    device.answer_with(air, VALUE, Instead::Octets(vec![0xC4, 0x02]));
    bench.pass(POLL + SECOND).await;
    let found = samples(&mut updates).await;
    assert_eq!(found[0].value, Ok(Value::Number(13.0)));
    assert_eq!(found[1].value, Ok(Value::Boolean(false)));
    let record = bench.exchanges().pop().unwrap();
    // One for both points, then one for each of their five properties, and for the device's name one
    // before them and one after.
    assert!(
        matches!(record.covers, Covers::Call { requests: 8, .. }),
        "{record:?}"
    );
    assert_eq!(found[0].arrived, record.began);
    assert_eq!(bench.read.health().restarts, 0);
    assert_eq!(bench.device().state, DeviceState::Online);
}

/// The stack does not take it from a device that it heard of lately.
#[tokio::test(start_paused = true)]
async fn an_announcement_that_a_device_in_use_can_take_nothing_costs_no_read_and_no_restart() {
    let (bench, _device, mut updates) = bench().await;
    bench.pass(SECOND).await;
    for octets in [0, 49] {
        bench.link.hand_to_node(i_am(INSTANCE, octets, None));
        for _ in 0..3 {
            bench.pass(POLL).await;
            assert_eq!(samples(&mut updates).await.len(), 2, "{octets}");
            assert_eq!(bench.device().missed, 0, "{octets}");
            let last = bench.exchanges().pop().unwrap();
            assert_eq!(last.outcome, Outcome::Answered);
        }
        let health = bench.read.health();
        assert_eq!((health.restarts, health.last_failure), (0, None));
        assert_eq!(bench.device().state, DeviceState::Online);
    }
    // The same on the way of a call beside the regular reads.
    bench.link.hand_to_node(i_am(INSTANCE, 0, None));
    bench.settle().await;
    assert!(bench.read.read_now(&[point(1)], person()).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn two_elements_of_one_array_are_never_asked_for_in_one_call() {
    let (bench, device) = Bench::with_device().await;
    let setpoint = Point::SupplyAirTemperatureSetpoint;
    for (level, value) in [(8, 18.0), (16, 12.0)] {
        let value = PropertyValue::Real(value);
        device.write_slot(setpoint, level, value).await.unwrap();
    }
    let object = setpoint.object();
    let element = |number: u8, index| PointSource {
        address: PointAddress::Bacnet {
            object_type: u16::try_from(object.object_type().to_raw()).unwrap(),
            instance: object.instance_number(),
            property: PropertyIdentifier::PRIORITY_ARRAY.to_raw(),
            index: Some(index),
        },
        ..source(number, object)
    };
    let points = vec![element(1, 8), element(2, 16), source(3, object)];
    let mut updates = bench.read.watch(points).unwrap();
    bench.pass(SECOND).await;
    let mut found = samples(&mut updates).await;
    found.sort_by_key(|sample| sample.point);
    let expected = [18.0, 12.0, 18.0].map(Value::Number);
    assert_eq!(values(&found), expected);
    assert_eq!(bench.exchanges().len(), 2);

    // A read of them now gives them in the order asked, however they were divided.
    let order = [point(2), point(3), point(1), point(2)];
    let found = bench.read.read_now(&order, person()).await.unwrap();
    let points: Vec<_> = found.iter().map(|sample| sample.point).collect();
    assert_eq!(points, order);
    let expected = [12.0, 18.0, 18.0, 12.0].map(Value::Number);
    assert_eq!(values(&found), expected);
}

#[tokio::test(start_paused = true)]
async fn a_part_of_an_objects_name_is_no_point() {
    let (bench, _device) = Bench::with_device().await;
    let object = Point::Freezestat.object();
    let part = PointSource {
        address: PointAddress::Bacnet {
            object_type: u16::try_from(object.object_type().to_raw()).unwrap(),
            instance: object.instance_number(),
            property: PropertyIdentifier::OBJECT_IDENTIFIER.to_raw(),
            index: Some(1),
        },
        ..source(1, object)
    };
    let refused = bench.read.watch(vec![part]).unwrap_err();
    assert_eq!(refused, WatchRefused::InvalidAddress(point(1)));
}

/// The stack keeps one entry for each address, so the other device would take the place of the known one.
#[tokio::test(start_paused = true)]
async fn an_announcement_of_another_device_at_the_address_that_can_take_nothing_leaves_the_known_one_readable()
 {
    let (bench, _device, mut updates) = bench().await;
    bench.pass(SECOND).await;
    for octets in [0, 49] {
        bench.link.hand_to_node(i_am(INSTANCE + 1, octets, None));
        bench.settle().await;
        let read = bench.read.read_now(&[point(1)], person()).await;
        assert!(read.is_ok(), "{octets}: {read:?}");
        next(&bench, &mut updates).await;
        assert_eq!(bench.device().missed, 0, "{octets}");
    }
}

/// The stack lets go of its entry for a device that has said nothing for ten minutes, and then it believes the
/// announcement. What is asked first is refused, and the driver enters the device again for what comes next.
#[tokio::test(start_paused = true)]
async fn an_announcement_about_a_device_that_was_long_not_asked_costs_one_read_or_one_order_and_no_more()
 {
    let limits = Limits {
        poll_interval: 20 * MINUTE,
        longest_probe_wait: 20 * MINUTE,
        ..Limits::default()
    };
    for instance in [INSTANCE, INSTANCE + 1] {
        for is_order in [false, true] {
            let (bench, device, _updates) = collecting_with(limits).await;
            bench.pass(16 * MINUTE).await;
            bench.link.hand_to_node(i_am(instance, 0, None));
            bench.settle().await;
            let sent = bench.link.sent_by_node().len();
            if is_order {
                let refused = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
                assert_eq!(refused, Err(NotSent::Unread(CallError::Unreadable)));
            } else {
                let refused = bench.read.read_now(&[point(1)], person()).await;
                assert_eq!(refused, Err(CallError::Unreadable));
            }
            assert_eq!(bench.link.sent_by_node().len(), sent, "{instance}");

            if is_order {
                let taken = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
                assert_eq!(taken.unwrap().answer, WriteAnswer::Accepted);
                assert_eq!(slots(&device).await.0, PropertyValue::Real(21.0));
            } else {
                let read = bench.read.read_now(&[point(1)], person()).await;
                assert_eq!(read.unwrap().len(), 1);
            }
            assert_eq!(bench.device().state, DeviceState::Online);
            assert_eq!(bench.read.health().restarts, 0);
        }
    }
}
