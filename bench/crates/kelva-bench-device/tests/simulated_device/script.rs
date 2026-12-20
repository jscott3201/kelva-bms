//! Each thing a script does to the device, seen from the client's side.

use std::time::Duration;

use bacnet_client::client::CovEvent;
use bacnet_types::primitives::PropertyValue::{self, Enumerated, Real};
use kelva_bench_device::{ACTIVE, DeviceError, DeviceOptions, INACTIVE, Point, SimulatedDevice};
use tokio::sync::broadcast;
use tokio::time::{Instant, sleep, timeout};

use crate::support::{ONE_SCAN, REQUEST_TIMEOUT, start, went_unanswered};

#[tokio::test(start_paused = true)]
async fn a_client_reads_the_value_the_script_set() {
    let (device, client) = start(DeviceOptions::default()).await;
    for (point, value) in [
        (Point::SupplyAirTemperature, Real(21.5)),
        (Point::SupplyAirTemperature, Real(-40.0)),
        (Point::Freezestat, ACTIVE),
        (Point::Freezestat, INACTIVE),
    ] {
        device.set_value(point, value.clone()).await.unwrap();
        assert_eq!(client.read(point).await.unwrap(), value);
        assert_eq!(device.value(point).await.unwrap(), value);
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_an_input_cannot_hold_is_refused_and_changes_nothing() {
    let (device, client) = start(DeviceOptions::default()).await;
    for (point, value) in [
        (Point::SupplyAirTemperature, Real(f32::NAN)),
        (Point::SupplyAirTemperature, Real(f32::INFINITY)),
        (Point::SupplyAirTemperature, ACTIVE),
        (Point::SupplyAirTemperature, PropertyValue::Null),
        (Point::Freezestat, Enumerated(2)),
        (Point::Freezestat, Real(1.0)),
    ] {
        let before = client.read(point).await.unwrap();
        let refused = device.set_value(point, value.clone()).await;
        assert!(
            matches!(refused, Err(DeviceError::Bacnet(_))),
            "{value:?}: {refused:?}"
        );
        assert_eq!(client.read(point).await.unwrap(), before);
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_is_not_set_where_a_command_or_the_fan_decides_it() {
    let (device, _client) = start(DeviceOptions::default()).await;
    let status = device.set_value(Point::SupplyFanStatus, ACTIVE).await;
    assert!(
        matches!(status, Err(DeviceError::FollowsCommand)),
        "{status:?}"
    );
    for (point, value) in [
        (Point::SupplyFanCommand, ACTIVE),
        (Point::SupplyAirTemperatureSetpoint, Real(15.0)),
    ] {
        let refused = device.set_value(point, value).await;
        assert!(
            matches!(refused, Err(DeviceError::Bacnet(_))),
            "{refused:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_fan_status_follows_a_command_from_the_network() {
    let (_device, client) = start(DeviceOptions::default()).await;
    for (command, status) in [(ACTIVE, ACTIVE), (PropertyValue::Null, INACTIVE)] {
        client
            .write(Point::SupplyFanCommand, 8, command)
            .await
            .unwrap();
        sleep(ONE_SCAN).await;
        assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), status);
    }
}

#[tokio::test(start_paused = true)]
async fn a_status_held_off_ignores_the_command_until_it_is_released() {
    let (device, client) = start(DeviceOptions::default()).await;
    device.hold_fan_status_off().await.unwrap();
    client
        .write(Point::SupplyFanCommand, 8, ACTIVE)
        .await
        .unwrap();
    for _ in 0..10 {
        sleep(Duration::from_secs(60)).await;
        assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);
        assert_eq!(client.read(Point::SupplyFanCommand).await.unwrap(), ACTIVE);
    }
    device.release_fan_status().await.unwrap();
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), ACTIVE);
}

#[tokio::test(start_paused = true)]
async fn a_running_fan_stops_proving_the_moment_its_status_is_held_off() {
    let (device, client) = start(DeviceOptions::default()).await;
    device
        .write_slot(Point::SupplyFanCommand, 16, ACTIVE)
        .await
        .unwrap();
    sleep(ONE_SCAN).await;
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), ACTIVE);

    device.hold_fan_status_off().await.unwrap();
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), INACTIVE);
}

#[tokio::test(start_paused = true)]
async fn a_silent_device_leaves_a_request_unanswered_until_it_comes_back() {
    let (device, client) = start(DeviceOptions::default()).await;
    let point = Point::SupplyAirTemperature;
    let before = client.read(point).await.unwrap();

    device.stop_answering();
    let asked = Instant::now();
    let outcome = client.read(point).await;
    assert!(went_unanswered(&outcome), "{outcome:?}");
    assert_eq!(asked.elapsed(), REQUEST_TIMEOUT);

    device.resume_answering();
    assert_eq!(client.read(point).await.unwrap(), before);
}

#[tokio::test(start_paused = true)]
async fn a_command_sent_to_a_silent_device_never_reaches_it() {
    let (device, client) = start(DeviceOptions::default()).await;
    device.stop_answering();
    let outcome = client.write(Point::SupplyFanCommand, 8, ACTIVE).await;
    assert!(went_unanswered(&outcome), "{outcome:?}");

    device.resume_answering();
    sleep(ONE_SCAN).await;
    let slots = device.priority_array(Point::SupplyFanCommand).await;
    assert_eq!(slots.unwrap(), vec![PropertyValue::Null; 16]);
    assert_eq!(
        client.read(Point::SupplyFanCommand).await.unwrap(),
        INACTIVE
    );
}

#[tokio::test(start_paused = true)]
async fn a_write_takes_effect_although_its_client_times_out() {
    let (device, client) = start(DeviceOptions::default()).await;
    let fan = Point::SupplyFanCommand;
    device.lose_answers();
    let asked = Instant::now();
    let outcome = client.write(fan, 8, ACTIVE).await;
    assert!(went_unanswered(&outcome), "{outcome:?}");
    assert_eq!(asked.elapsed(), REQUEST_TIMEOUT);
    assert_eq!(device.priority_array(fan).await.unwrap()[7], ACTIVE);
    assert!(went_unanswered(&client.read(fan).await));

    device.resume_answering();
    assert_eq!(client.read(fan).await.unwrap(), ACTIVE);
    assert_eq!(client.read(Point::SupplyFanStatus).await.unwrap(), ACTIVE);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_comes_back_shows_what_changed_while_it_was_silent() {
    let (device, client) = start(DeviceOptions::default()).await;
    let point = Point::SupplyAirTemperature;
    device.stop_answering();
    device.set_value(point, Real(4.0)).await.unwrap();
    assert_eq!(device.value(point).await.unwrap(), Real(4.0));
    assert!(went_unanswered(&client.read(point).await));

    device.resume_answering();
    assert_eq!(client.read(point).await.unwrap(), Real(4.0));
}

/// The present value that the next change of value notification about the freezestat brings.
async fn next_freezestat(notifications: &mut broadcast::Receiver<CovEvent>) -> Vec<u8> {
    let CovEvent::Object(received) = notifications.recv().await.unwrap() else {
        panic!("a subscription to one object brings notifications about one object");
    };
    let notification = received.notification;
    let freezestat = Point::Freezestat.object();
    assert_eq!(notification.monitored_object_identifier, freezestat);
    // Present_Value comes first (Table 13-1).
    notification.list_of_values[0].value.clone()
}

#[tokio::test(start_paused = true)]
async fn a_subscriber_hears_of_each_change_unless_what_the_device_sends_is_lost() {
    // Application tag 9 (enumerated), one octet.
    const ENCODED_ACTIVE: [u8; 2] = [0x91, 1];
    const ENCODED_INACTIVE: [u8; 2] = [0x91, 0];

    let (device, client) = start(DeviceOptions::default()).await;
    let mut notifications = client.bacnet.cov_notifications();
    let point = Point::Freezestat;
    client
        .bacnet
        .subscribe_cov(&client.device_mac, 7, point.object(), false, Some(300))
        .await
        .unwrap();
    // The first one repeats the value at the time of the subscription.
    assert_eq!(next_freezestat(&mut notifications).await, ENCODED_INACTIVE);

    device.set_value(point, ACTIVE).await.unwrap();
    assert_eq!(next_freezestat(&mut notifications).await, ENCODED_ACTIVE);

    for lose in [
        SimulatedDevice::stop_answering,
        SimulatedDevice::lose_answers,
    ] {
        lose(&device);
        device.set_value(point, INACTIVE).await.unwrap();
        let heard = timeout(Duration::from_secs(30), notifications.recv()).await;
        assert!(heard.is_err(), "{heard:?}");

        device.resume_answering();
        device.set_value(point, ACTIVE).await.unwrap();
        assert_eq!(next_freezestat(&mut notifications).await, ENCODED_ACTIVE);
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_that_lost_its_fan_ends_by_itself_and_fails_every_later_action() {
    let (device, client) = start(DeviceOptions::default()).await;
    let running = timeout(Duration::from_secs(3600), device.ended()).await;
    assert!(running.is_err(), "a running device has not ended");
    let fan = Point::SupplyFanCommand.object();
    let delete = client.bacnet.delete_object(&client.device_mac, fan);
    delete.await.unwrap();
    let ended = timeout(ONE_SCAN * 2, device.ended()).await;
    assert!(ended.is_ok(), "the device has not ended within two scans");

    let action = device.hold_fan_status_off().await;
    assert!(matches!(action, Err(DeviceError::Stopped)), "{action:?}");
    let stop = device.stop().await;
    assert!(matches!(stop, Err(DeviceError::Bacnet(_))), "{stop:?}");
}

#[tokio::test(start_paused = true)]
async fn a_stopped_device_answers_nothing() {
    let (device, client) = start(DeviceOptions::default()).await;
    device.stop().await.unwrap();
    let outcome = client.read(Point::SupplyFanStatus).await;
    assert!(outcome.is_err(), "{outcome:?}");
}

#[tokio::test(start_paused = true)]
async fn a_dropped_device_stops_answering_too() {
    let (device, client) = start(DeviceOptions::default()).await;
    drop(device);
    sleep(Duration::from_secs(1)).await;
    let outcome = client.read(Point::SupplyFanStatus).await;
    assert!(outcome.is_err(), "{outcome:?}");
}

#[tokio::test(start_paused = true)]
async fn a_device_instance_out_of_range_is_refused_at_start() {
    for instance in [4_194_303, u32::MAX] {
        let options = DeviceOptions {
            instance,
            ..DeviceOptions::default()
        };
        let refused = SimulatedDevice::start_in_memory(options).await.map(drop);
        assert!(
            matches!(refused, Err(DeviceError::Bacnet(_))),
            "{instance}: {refused:?}"
        );
    }
}
