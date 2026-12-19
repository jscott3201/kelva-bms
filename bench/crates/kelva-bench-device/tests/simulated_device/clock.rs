//! The device reads its local time from the clock it is given, and from nowhere else.

use std::sync::{Arc, Mutex};

use bacnet_objects::clock::{ClockFrame, ClockReader};
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::error::Error;
use bacnet_types::primitives::{Date, PropertyValue, Time};
use kelva_bench_device::DeviceOptions;

use crate::support::{device_object, start};

/// A wall clock that stands still until the test moves it.
struct SetClock(Mutex<ClockFrame>);

impl ClockReader for SetClock {
    fn read_clock(&self) -> Option<ClockFrame> {
        Some(*self.0.lock().unwrap())
    }
}

#[tokio::test(start_paused = true)]
async fn the_devices_local_time_is_the_given_clocks() {
    let date = Date {
        year: 124, // 2024, counted from 1900
        month: 2,
        day: 29,
        day_of_week: 4,
    };
    let mut time = Time {
        hour: 6,
        minute: 0,
        second: 0,
        hundredths: 0,
    };
    let frame = ClockFrame {
        local_date: date,
        local_time: time,
        utc_offset: 360,
        daylight_savings_status: false,
    };
    let clock = Arc::new(SetClock(Mutex::new(frame)));
    let options = DeviceOptions {
        clock: Some(clock.clone()),
        ..DeviceOptions::default()
    };
    let object = device_object(&options);
    let (_device, client) = start(options).await;

    let local_date = client.read_all(object, PropertyIdentifier::LOCAL_DATE);
    assert_eq!(local_date.await.unwrap(), [PropertyValue::Date(date)]);
    // One step forward, then one back, as a corrected clock takes.
    for hour in [18, 3] {
        time.hour = hour;
        clock.0.lock().unwrap().local_time = time;
        let local_time = client.read_all(object, PropertyIdentifier::LOCAL_TIME);
        assert_eq!(local_time.await.unwrap(), [PropertyValue::Time(time)]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_with_no_clock_reports_no_local_time() {
    let options = DeviceOptions::default();
    let object = device_object(&options);
    let (_device, client) = start(options).await;
    for property in [
        PropertyIdentifier::LOCAL_DATE,
        PropertyIdentifier::LOCAL_TIME,
    ] {
        let outcome = client.read_all(object, property).await;
        assert!(matches!(outcome, Err(Error::Remote(_))), "{outcome:?}");
    }
}
