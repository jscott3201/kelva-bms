//! Answers that a faulty device gives, or one that means harm.

use bacnet_types::enums::{ErrorClass, ErrorCode, ObjectType, PropertyIdentifier};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{Instead, Point, SimulatedDevice};
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    BacnetError, Covers, DeviceState, Outcome, ProtocolError, ReadProblem, Sample, Updates, Value,
};

use crate::support::{Bench, POLL, READ, SECOND, point, samples, source};

const VALUE: PropertyIdentifier = PropertyIdentifier::PRESENT_VALUE;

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
async fn a_unit_or_flags_that_the_device_does_not_give_are_not_made_up() {
    let (bench, device, mut updates) = bench().await;
    let air = Point::SupplyAirTemperature.object();
    let (flags, units) = (PropertyIdentifier::STATUS_FLAGS, PropertyIdentifier::UNITS);
    let long = PropertyValue::BitString {
        unused_bits: 0,
        data: vec![0xFF; 4],
    };
    for instead in [
        Instead::Nothing,
        Instead::Error(ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY),
        Instead::Value(PropertyValue::Real(1.0)),
        Instead::Value(long),
    ] {
        device.answer_with(air, flags, instead.clone());
        device.answer_with(air, units, instead);
        let found = next(&bench, &mut updates).await;
        assert_eq!(found.value, Ok(Value::Number(13.0)));
        assert_eq!((found.flags, found.unit), (None, None));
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
    // One for both points, then one for each of their five properties and for the device's name.
    assert!(
        matches!(record.covers, Covers::Call { requests: 7, .. }),
        "{record:?}"
    );
    assert_eq!(found[0].arrived, record.began);
    assert_eq!(bench.read.health().restarts, 0);
    assert_eq!(bench.device().state, DeviceState::Online);
}
