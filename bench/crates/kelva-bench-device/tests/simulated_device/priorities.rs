//! The priority arrays, with the node and another system writing to the same point.

use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::PropertyValue::{self, Null, Real};
use kelva_bench_device::{ACTIVE, DeviceError, DeviceOptions, INACTIVE, Point};

use crate::support::start;

/// A priority array that is empty but for `held`, pairs of a priority and its value.
fn array_with(held: &[(usize, PropertyValue)]) -> Vec<PropertyValue> {
    let mut slots = vec![Null; 16];
    for (priority, value) in held {
        slots[priority - 1] = value.clone();
    }
    slots
}

#[tokio::test(start_paused = true)]
async fn the_array_shows_each_writer_in_its_own_slot() {
    let (device, client) = start(DeviceOptions::default()).await;
    let point = Point::SupplyFanCommand;
    let slots = device.priority_array(point).await.unwrap();
    assert_eq!(slots, array_with(&[]));

    client.write(point, 8, ACTIVE).await.unwrap();
    device.write_slot(point, 5, INACTIVE).await.unwrap();

    let expected = array_with(&[(5, INACTIVE), (8, ACTIVE)]);
    let slots = device.priority_array(point).await.unwrap();
    assert_eq!(slots, expected);
    let property = PropertyIdentifier::PRIORITY_ARRAY;
    let read = client.read_all(point.object(), property).await.unwrap();
    assert_eq!(read, expected);
}

#[tokio::test(start_paused = true)]
async fn the_strongest_slot_decides_until_it_is_released() {
    let (device, client) = start(DeviceOptions::default()).await;
    let point = Point::SupplyAirTemperatureSetpoint;
    let fallback = client.read(point).await.unwrap();

    client.write(point, 14, Real(15.0)).await.unwrap();
    device.write_slot(point, 8, Real(18.0)).await.unwrap();
    assert_eq!(client.read(point).await.unwrap(), Real(18.0));
    device.write_slot(point, 16, Real(30.0)).await.unwrap();
    assert_eq!(client.read(point).await.unwrap(), Real(18.0));

    device.write_slot(point, 8, Null).await.unwrap();
    assert_eq!(client.read(point).await.unwrap(), Real(15.0));
    client.write(point, 14, Null).await.unwrap();
    assert_eq!(client.read(point).await.unwrap(), Real(30.0));
    device.write_slot(point, 16, Null).await.unwrap();
    assert_eq!(client.read(point).await.unwrap(), fallback);
}

#[tokio::test(start_paused = true)]
async fn another_system_can_hold_any_of_the_sixteen_slots() {
    let (device, _client) = start(DeviceOptions::default()).await;
    let point = Point::SupplyFanCommand;
    for priority in 1..=16 {
        device.write_slot(point, priority, ACTIVE).await.unwrap();
    }
    let slots = device.priority_array(point).await.unwrap();
    assert_eq!(slots, vec![ACTIVE; 16]);
}

#[tokio::test(start_paused = true)]
async fn a_slot_write_the_point_cannot_take_is_refused_and_changes_nothing() {
    let (device, _client) = start(DeviceOptions::default()).await;
    let (fan, setpoint) = (Point::SupplyFanCommand, Point::SupplyAirTemperatureSetpoint);
    for (point, priority, value) in [
        (fan, 0, ACTIVE),
        (fan, 17, ACTIVE),
        (fan, 8, PropertyValue::Enumerated(2)),
        (fan, 8, Real(1.0)),
        (setpoint, 8, Real(f32::NAN)),
        (setpoint, 8, ACTIVE),
    ] {
        let refused = device.write_slot(point, priority, value.clone()).await;
        assert!(
            matches!(refused, Err(DeviceError::Bacnet(_))),
            "{value:?} at {priority}: {refused:?}"
        );
        let slots = device.priority_array(point).await.unwrap();
        assert_eq!(slots, array_with(&[]));
    }
}

#[tokio::test(start_paused = true)]
async fn a_mode_selector_takes_the_states_that_it_has_and_refuses_the_others() {
    let (device, client) = start(DeviceOptions::default()).await;
    let selector = device.add_mode_selector(1).await.unwrap();
    let state = PropertyIdentifier::PRESENT_VALUE;
    let write = |value| client.write_property(selector, state, value, Some(8));
    write(PropertyValue::Unsigned(3)).await.unwrap();
    for other in [0, 5] {
        assert!(write(PropertyValue::Unsigned(other)).await.is_err());
    }
    let held = client.read_all(selector, state).await.unwrap();
    assert_eq!(held, [PropertyValue::Unsigned(3)]);
    write(PropertyValue::Null).await.unwrap();
    let held = client.read_all(selector, state).await.unwrap();
    assert_eq!(held, [PropertyValue::Unsigned(1)]);
}

#[tokio::test(start_paused = true)]
async fn an_input_has_no_slots_to_read_or_write() {
    let (device, client) = start(DeviceOptions::default()).await;
    for point in [
        Point::SupplyFanStatus,
        Point::SupplyAirTemperature,
        Point::Freezestat,
    ] {
        let before = client.read(point).await.unwrap();
        let array = device.priority_array(point).await;
        assert!(matches!(array, Err(DeviceError::Bacnet(_))), "{array:?}");
        let write = device.write_slot(point, 8, before.clone()).await;
        assert!(matches!(write, Err(DeviceError::Bacnet(_))), "{write:?}");
        assert_eq!(client.read(point).await.unwrap(), before);
    }
}
#[tokio::test(start_paused = true)]
async fn the_value_source_of_a_scripted_write_is_the_device_itself() {
    let (device, client) = start(DeviceOptions::default()).await;
    let point = Point::SupplyFanCommand;
    client.write(point, 8, ACTIVE).await.unwrap();
    device.write_slot(point, 5, ACTIVE).await.unwrap();

    let source_of = async |priority| {
        let property = PropertyIdentifier::VALUE_SOURCE_ARRAY;
        let (to, object) = (&client.device_mac, point.object());
        let read = client
            .bacnet
            .read_property(to, object, property, Some(priority));
        read.await.unwrap().property_value
    };
    // Choice 1, an object reference: object type 8, instance 1001.
    assert_eq!(source_of(5).await, [0x1E, 0x1C, 2, 0, 3, 0xE9, 0x1F]);
    // Choice 2, an address: the local network, station 1.
    assert_eq!(source_of(8).await, [0x2E, 0x21, 0, 0x61, 1, 0x2F]);
}
