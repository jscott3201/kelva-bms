//! The points as a client finds them, and what a client does to them.

use bacnet_types::enums::{
    EngineeringUnits, ErrorClass, ErrorCode, ObjectType, PropertyIdentifier,
};
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::ObjectIdentifier;
use bacnet_types::primitives::PropertyValue::{self, Enumerated, Real};
use kelva_bench_device::{ACTIVE, DeviceError, DeviceOptions, INACTIVE, Point};
use tokio::time::sleep;

use crate::support::{ONE_SCAN, start};

/// The class and code that the device answered a request with.
fn refusal<V: std::fmt::Debug>(outcome: Result<V, Error>) -> (ErrorClass, ErrorCode) {
    match outcome.as_ref().map_err(Error::remote) {
        Err(Some(RemoteError::Error { class, code })) => (class, code),
        _ => panic!("the device did not refuse: {outcome:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn the_device_starts_with_its_fan_off_and_its_air_at_the_setpoint() {
    let (_device, client) = start(DeviceOptions::default()).await;
    let celsius = Some(EngineeringUnits::DEGREES_CELSIUS);
    for (point, value, units) in [
        (Point::SupplyFanCommand, INACTIVE, None),
        (Point::SupplyFanStatus, INACTIVE, None),
        (Point::SupplyAirTemperature, Real(13.0), celsius),
        (Point::SupplyAirTemperatureSetpoint, Real(13.0), celsius),
        (Point::Freezestat, INACTIVE, None),
    ] {
        assert_eq!(client.read(point).await.unwrap(), value, "{point:?}");
        let read = client
            .read_all(point.object(), PropertyIdentifier::UNITS)
            .await;
        match units {
            Some(units) => assert_eq!(read.unwrap(), [Enumerated(units.to_raw())], "{point:?}"),
            None => assert_eq!(
                refusal(read),
                (ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY),
                "{point:?}"
            ),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_request_the_device_cannot_serve_is_refused_by_name() {
    let (device, client) = start(DeviceOptions::default()).await;
    let present = PropertyIdentifier::PRESENT_VALUE;
    let no_such_object = ObjectIdentifier::new(ObjectType::BINARY_OUTPUT, 99).unwrap();
    let unknown_object = (ErrorClass::OBJECT, ErrorCode::UNKNOWN_OBJECT);
    let read = client.read_all(no_such_object, present).await;
    assert_eq!(refusal(read), unknown_object);
    let write = client.write_property(no_such_object, present, ACTIVE, Some(8));
    assert_eq!(refusal(write.await), unknown_object);

    let fan = Point::SupplyFanCommand;
    let read = client
        .read_all(fan.object(), PropertyIdentifier::COV_INCREMENT)
        .await;
    let unknown_property = (ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY);
    assert_eq!(refusal(read), unknown_property);

    let invalid_type = (ErrorClass::PROPERTY, ErrorCode::INVALID_DATA_TYPE);
    assert_eq!(refusal(client.write(fan, 8, Real(1.0)).await), invalid_type);
    let slots = device.priority_array(fan).await.unwrap();
    assert_eq!(slots, vec![PropertyValue::Null; 16]);
}

#[tokio::test(start_paused = true)]
async fn an_input_back_in_service_reads_its_sensor_again() {
    for (point, set_by_the_script, simulated, sensor) in [
        (Point::SupplyFanStatus, None, ACTIVE, INACTIVE),
        (Point::Freezestat, None, ACTIVE, INACTIVE),
        (Point::Freezestat, Some(ACTIVE), INACTIVE, ACTIVE),
        (Point::SupplyAirTemperature, None, Real(4.0), Real(13.0)),
        (
            Point::SupplyAirTemperature,
            Some(Real(21.5)),
            Real(4.0),
            Real(21.5),
        ),
    ] {
        let (device, client) = start(DeviceOptions::default()).await;
        if let Some(value) = set_by_the_script {
            device.set_value(point, value).await.unwrap();
        }
        client.put_out_of_service(point, true).await;
        let present = PropertyIdentifier::PRESENT_VALUE;
        let write = client.write_property(point.object(), present, simulated.clone(), None);
        write.await.unwrap();
        sleep(ONE_SCAN).await;
        assert_eq!(client.read(point).await.unwrap(), simulated, "{point:?}");

        client.put_out_of_service(point, false).await;
        sleep(ONE_SCAN).await;
        assert_eq!(client.read(point).await.unwrap(), sensor, "{point:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_status_back_in_service_shows_the_fan_that_started_meanwhile() {
    let (device, client) = start(DeviceOptions::default()).await;
    let status = Point::SupplyFanStatus;
    client.put_out_of_service(status, true).await;
    let command = Point::SupplyFanCommand;
    client.write(command, 8, ACTIVE).await.unwrap();
    sleep(ONE_SCAN).await;
    assert_eq!(client.read(status).await.unwrap(), INACTIVE);

    client.put_out_of_service(status, false).await;
    assert_eq!(client.read(status).await.unwrap(), ACTIVE);
    device.hold_fan_status_off().await.unwrap();
    assert_eq!(client.read(status).await.unwrap(), INACTIVE);
}

#[tokio::test(start_paused = true)]
async fn a_sensor_is_not_set_while_a_client_has_its_point_out_of_service() {
    let (device, client) = start(DeviceOptions::default()).await;
    for (point, value) in [
        (Point::SupplyAirTemperature, Real(30.0)),
        (Point::Freezestat, ACTIVE),
    ] {
        let before = client.read(point).await.unwrap();
        client.put_out_of_service(point, true).await;
        let refused = device.set_value(point, value).await;
        assert!(
            matches!(refused, Err(DeviceError::Bacnet(_))),
            "{refused:?}"
        );
        client.put_out_of_service(point, false).await;
        sleep(ONE_SCAN).await;
        assert_eq!(client.read(point).await.unwrap(), before);
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_out_of_service_does_not_move_the_fan() {
    let (_device, client) = start(DeviceOptions::default()).await;
    let command = Point::SupplyFanCommand;
    client.put_out_of_service(command, true).await;
    client.write(command, 8, ACTIVE).await.unwrap();
    sleep(ONE_SCAN).await;
    assert_eq!(client.read(command).await.unwrap(), ACTIVE);
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);

    client.put_out_of_service(command, false).await;
    sleep(ONE_SCAN).await;
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), ACTIVE);
}
