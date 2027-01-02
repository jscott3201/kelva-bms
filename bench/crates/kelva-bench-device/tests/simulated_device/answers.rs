//! What the script puts in the place of the device's answers.

use std::time::Duration;

use bacnet_encoding::primitives::decode_application_value;
use bacnet_services::rpm::{ReadAccessResult, ReadResultElement};
use bacnet_types::constructed::{PropertyReference, ReadAccessSpecification};
use bacnet_types::enums::{
    AbortReason, ErrorClass, ErrorCode, ObjectType, PropertyIdentifier, RejectReason,
};
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::{ObjectIdentifier, PropertyValue};
use kelva_bench_device::{DeviceOptions, Flaw, Instead, Point, SimulatedDevice};
use tokio::time::Instant;

use crate::support::{Client, device_object, start, went_unanswered};

const VALUE: PropertyIdentifier = PropertyIdentifier::PRESENT_VALUE;
const FLAGS: PropertyIdentifier = PropertyIdentifier::STATUS_FLAGS;

/// A text object, which the device does not have.
fn text_object() -> ObjectIdentifier {
    ObjectIdentifier::new(ObjectType::CHARACTERSTRING_VALUE, 7).unwrap()
}

/// Present value and status flags of each object, in one request.
async fn read_multiple(
    client: &Client<bacnet_transport::loopback::LoopbackTransport>,
    objects: &[ObjectIdentifier],
) -> Result<Vec<ReadAccessResult>, Error> {
    let reference = |property_identifier| PropertyReference {
        property_identifier,
        property_array_index: None,
    };
    let specs = objects.iter().map(|&object_identifier| {
        let list_of_property_references = vec![reference(VALUE), reference(FLAGS)];
        ReadAccessSpecification {
            object_identifier,
            list_of_property_references,
        }
    });
    let read = client
        .bacnet
        .read_property_multiple(&client.device_mac, specs.collect());
    Ok(read.await?.list_of_read_access_results)
}

fn value_of(element: &ReadResultElement) -> PropertyValue {
    let octets = element.property_value.as_ref().unwrap();
    decode_application_value(octets, 0).unwrap().0
}

#[tokio::test(start_paused = true)]
async fn a_changed_answer_replaces_one_property_and_leaves_its_neighbours() {
    let (device, client) = start(DeviceOptions::default()).await;
    let (air, freezestat) = (
        Point::SupplyAirTemperature.object(),
        Point::Freezestat.object(),
    );
    let text = PropertyValue::CharacterString("on\u{7}".repeat(300));
    for value in [PropertyValue::Null, PropertyValue::Enumerated(9), text] {
        device.answer_with(air, VALUE, Instead::Value(value.clone()));
        let results = read_multiple(&client, &[air, freezestat]).await.unwrap();
        assert_eq!(value_of(&results[0].list_of_results[0]), value);
        assert!(results[0].list_of_results[1].property_value.is_some());
        assert_eq!(
            value_of(&results[1].list_of_results[0]),
            kelva_bench_device::INACTIVE
        );
    }
    let nan = Instead::Value(PropertyValue::Real(f32::NAN));
    device.answer_with(air, VALUE, nan);
    let results = read_multiple(&client, &[air]).await.unwrap();
    let PropertyValue::Real(number) = value_of(&results[0].list_of_results[0]) else {
        panic!("{results:?}");
    };
    assert!(number.is_nan());

    device.answer_truly();
    let results = read_multiple(&client, &[air]).await.unwrap();
    assert_eq!(
        value_of(&results[0].list_of_results[0]),
        PropertyValue::Real(13.0)
    );
}

#[tokio::test(start_paused = true)]
async fn an_answer_can_hold_an_error_a_gap_raw_octets_or_another_object() {
    let (device, client) = start(DeviceOptions::default()).await;
    let air = Point::SupplyAirTemperature.object();

    let (class, code) = (ErrorClass::PROPERTY, ErrorCode::READ_ACCESS_DENIED);
    device.answer_with(air, VALUE, Instead::Error(class, code));
    let results = read_multiple(&client, &[air]).await.unwrap();
    assert_eq!(results[0].list_of_results[0].error, Some((class, code)));

    device.answer_with(air, VALUE, Instead::Nothing);
    let results = read_multiple(&client, &[air]).await.unwrap();
    let [only] = &results[0].list_of_results[..] else {
        panic!("{results:?}");
    };
    assert_eq!(only.property_identifier, FLAGS);

    // A character string of a character set that does not exist.
    let octets = vec![0x73, 0x63, b'o', b'n'];
    device.answer_with(air, VALUE, Instead::Octets(octets.clone()));
    let results = read_multiple(&client, &[air]).await.unwrap();
    let found = results[0].list_of_results[0].property_value.as_deref();
    assert_eq!(found, Some(&octets[..]));

    device.answer_with(air, VALUE, Instead::OfAnotherObject(text_object()));
    let results = read_multiple(&client, &[air]).await.unwrap();
    let objects: Vec<_> = results.iter().map(|one| one.object_identifier).collect();
    assert_eq!(objects, [air, text_object()]);
    assert_eq!(
        value_of(&results[1].list_of_results[0]),
        PropertyValue::Real(13.0)
    );
}

#[tokio::test(start_paused = true)]
async fn an_object_the_device_does_not_have_can_be_given_a_value() {
    let (device, client) = start(DeviceOptions::default()).await;
    let results = read_multiple(&client, &[text_object()]).await.unwrap();
    let (_, unknown) = results[0].list_of_results[0].error.unwrap();
    assert_eq!(unknown, ErrorCode::UNKNOWN_OBJECT);

    let text = PropertyValue::CharacterString("Occupied".into());
    device.answer_with(text_object(), VALUE, Instead::Value(text.clone()));
    let results = read_multiple(&client, &[text_object()]).await.unwrap();
    assert_eq!(value_of(&results[0].list_of_results[0]), text);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_refuses_multiple_reads_still_answers_single_ones() {
    let (device, client) = start(DeviceOptions::default()).await;
    device.refuse_multiple();
    let refused = read_multiple(&client, &[Point::Freezestat.object()]).await;
    let unknown_service = RejectReason::UNRECOGNIZED_SERVICE;
    assert!(
        matches!(&refused, Err(Error::Remote(RemoteError::Reject { reason })) if *reason == unknown_service),
        "{refused:?}"
    );
    let value = client.read(Point::SupplyAirTemperature).await.unwrap();
    assert_eq!(value, PropertyValue::Real(13.0));
}

#[tokio::test(start_paused = true)]
async fn a_device_with_too_long_a_list_of_objects_gives_its_elements_only() {
    let (device, client) = start(DeviceOptions::default()).await;
    device.withhold_whole_list();
    let object = device_object(&DeviceOptions::default());
    let list = PropertyIdentifier::OBJECT_LIST;
    let whole = client.read_all(object, list).await;
    let too_long = AbortReason::SEGMENTATION_NOT_SUPPORTED;
    assert!(
        matches!(&whole, Err(Error::Remote(RemoteError::Abort { reason })) if *reason == too_long),
        "{whole:?}"
    );
    let count = client
        .bacnet
        .read_property(&client.device_mac, object, list, Some(0))
        .await
        .unwrap();
    let (count, _) = decode_application_value(&count.property_value, 0).unwrap();
    // The device itself is one of them.
    assert_eq!(count, PropertyValue::Unsigned(6));
    client.read(Point::Freezestat).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_list_of_objects_in_segments_is_whole_and_no_other_answer_is_divided() {
    let (device, client) = start(DeviceOptions::default()).await;
    let object = device_object(&DeviceOptions::default());
    let list = PropertyIdentifier::OBJECT_LIST;
    let whole = client.read_all(object, list).await.unwrap();
    device.send_whole_list_in_segments(4, Duration::from_secs(2));
    let began = Instant::now();
    let found = client.read_all(object, list).await.unwrap();
    assert_eq!(found, whole);
    assert_eq!(began.elapsed(), Duration::from_secs(6));

    let began = Instant::now();
    read_multiple(&client, &Point::ALL.map(Point::object))
        .await
        .unwrap();
    let count = client
        .bacnet
        .read_property(&client.device_mac, object, list, Some(0))
        .await;
    count.unwrap();
    assert_eq!(began.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn a_device_with_short_messages_refuses_to_answer_for_more_properties_than_fit() {
    let (device, client) = start(DeviceOptions::default()).await;
    let objects = Point::ALL.map(Point::object);
    read_multiple(&client, &objects).await.unwrap();
    // It asks for two properties of each object.
    device.answer_at_most(2 * objects.len() - 1);
    let refused = read_multiple(&client, &objects).await;
    assert!(refused.is_err(), "{refused:?}");
    read_multiple(&client, &objects[1..]).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_slow_device_answers_late_and_one_request_after_the_other() {
    let (device, client) = start(DeviceOptions::default()).await;
    device.answer_after(Duration::from_secs(2));
    let began = Instant::now();
    client.read(Point::Freezestat).await.unwrap();
    assert_eq!(began.elapsed(), Duration::from_secs(2));

    device.answer_after(Duration::from_secs(4));
    let outcome = client.read(Point::Freezestat).await;
    assert!(went_unanswered(&outcome), "{outcome:?}");
    drop::<SimulatedDevice>(device);
}

#[tokio::test(start_paused = true)]
async fn a_device_loses_the_reads_of_one_object_and_answers_the_others() {
    let (device, client) = start(DeviceOptions::default()).await;
    let (air, freezestat) = (
        Point::SupplyAirTemperature.object(),
        Point::Freezestat.object(),
    );
    device.ignore(air);
    let both = read_multiple(&client, &[freezestat, air]).await;
    assert!(went_unanswered(&both), "{both:?}");
    let alone = client.read(Point::SupplyAirTemperature).await;
    assert!(went_unanswered(&alone), "{alone:?}");
    read_multiple(&client, &[freezestat]).await.unwrap();
    client.read(Point::Freezestat).await.unwrap();
    device.answer_truly();
    read_multiple(&client, &[freezestat, air]).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_device_loses_the_reads_of_more_objects_than_it_can_take() {
    let (device, client) = start(DeviceOptions::default()).await;
    let objects = Point::ALL.map(Point::object);
    device.ignore_more_objects_than(2);
    let three = read_multiple(&client, &objects[..3]).await;
    assert!(went_unanswered(&three), "{three:?}");
    let two = read_multiple(&client, &objects[..2]).await.unwrap();
    assert_eq!(two.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn an_answer_in_segments_is_whole_and_takes_as_long_as_the_pauses() {
    let (device, client) = start(DeviceOptions::default()).await;
    let objects = Point::ALL.map(Point::object);
    let whole = read_multiple(&client, &objects).await.unwrap();
    device.answer_in_segments(4, Duration::from_secs(2));
    for _ in 0..2 {
        let began = Instant::now();
        let found = read_multiple(&client, &objects).await.unwrap();
        assert_eq!(found, whole);
        assert_eq!(began.elapsed(), Duration::from_secs(6));
    }

    // A device that dies on the way sends no more of it.
    let read = read_multiple(&client, &objects);
    let (cut, ()) = tokio::join!(read, async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        device.stop_answering();
    });
    assert!(cut.is_err(), "{cut:?}");
}

#[tokio::test(start_paused = true)]
async fn a_flawed_answer_in_segments_cannot_be_put_together() {
    let (device, client) = start(DeviceOptions::default()).await;
    let objects = Point::ALL.map(Point::object);
    let pause = Duration::from_secs(1);
    for flaw in [Flaw::FirstNumber, Flaw::ErrorInside] {
        // One segment has no place for a flaw, so there are two at least.
        for count in [0, 1, 4] {
            device.answer_in_flawed_segments(count, pause, flaw);
            let found = read_multiple(&client, &objects).await;
            assert!(
                matches!(found, Err(Error::Remote(RemoteError::Abort { .. }))),
                "{flaw:?} {count}: {found:?}"
            );
        }
        device.answer_truly();
        assert!(read_multiple(&client, &objects).await.is_ok(), "{flaw:?}");
    }
}
