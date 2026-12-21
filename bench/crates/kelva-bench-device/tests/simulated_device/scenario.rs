//! The scripted fault, proven on the trace of points that a client reads.

use std::time::Duration;

use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::scenario::{
    END, FAN_COMMANDED_AT, FAN_PROVES_AT, supply_fan_fails_to_start,
};
use kelva_bench_device::{ACTIVE, DeviceOptions, INACTIVE, Point};
use tokio::time::{Instant, sleep_until};

use crate::support::start;

/// How often the test reads every point. No step of the scenario falls on a reading, so each
/// reading sees the device before a step or after it, never the step itself.
const STEP: Duration = Duration::from_secs(5);

/// One reading of every point, at a time from the start of the scenario.
#[derive(Debug, PartialEq)]
struct Sample {
    at: Duration,
    values: [PropertyValue; Point::ALL.len()],
}

impl Sample {
    fn value(&self, point: Point) -> &PropertyValue {
        let index = Point::ALL.iter().position(|each| *each == point).unwrap();
        &self.values[index]
    }

    /// Whether the fan is commanded on and does not prove.
    fn fails_to_start(&self) -> bool {
        *self.value(Point::SupplyFanCommand) == ACTIVE
            && *self.value(Point::SupplyFanStatus) == INACTIVE
    }
}

/// Plays the scenario on a new device and reads every point over BACnet at each step.
async fn play() -> Vec<Sample> {
    let (device, client) = start(DeviceOptions::default()).await;
    let start = Instant::now();
    let read_points = async {
        let mut trace = Vec::new();
        for step in 0..=(END.as_secs() / STEP.as_secs()) {
            let at = STEP * u32::try_from(step).unwrap();
            sleep_until(start + at).await;
            let mut values = [const { PropertyValue::Null }; Point::ALL.len()];
            for (value, point) in values.iter_mut().zip(Point::ALL) {
                *value = client.read(point).await.unwrap();
            }
            assert_eq!(start.elapsed(), at, "reading the points moved the clock");
            trace.push(Sample { at, values });
        }
        trace
    };
    let (played, trace) = tokio::join!(supply_fan_fails_to_start(&device), read_points);
    played.unwrap();
    device.stop().await.unwrap();
    trace
}

#[tokio::test(start_paused = true)]
async fn the_fan_is_commanded_on_and_proves_only_after_the_hold() {
    let trace = play().await;
    let fan: Vec<_> = trace
        .iter()
        .map(|sample| {
            let command = sample.value(Point::SupplyFanCommand).clone();
            let status = sample.value(Point::SupplyFanStatus).clone();
            (sample.at.as_secs(), command, status)
        })
        .collect();
    let expected = [
        (0, INACTIVE, INACTIVE),
        (5, INACTIVE, INACTIVE),
        (10, ACTIVE, INACTIVE),
        (15, ACTIVE, INACTIVE),
        (20, ACTIVE, INACTIVE),
        (25, ACTIVE, INACTIVE),
        (30, ACTIVE, INACTIVE),
        (35, ACTIVE, ACTIVE),
        (40, ACTIVE, ACTIVE),
        (45, ACTIVE, ACTIVE),
        (50, ACTIVE, ACTIVE),
    ];
    assert_eq!(fan, expected);
}

#[tokio::test(start_paused = true)]
async fn the_fan_fails_to_start_once_from_its_command_until_it_proves() {
    let trace = play().await;
    let runs: Vec<_> = trace
        .chunk_by(|a, b| a.fails_to_start() == b.fails_to_start())
        .collect();
    let [before, failing, after] = runs[..] else {
        panic!("the fan fails to start once: {trace:#?}");
    };
    assert!(failing[0].fails_to_start());
    // The readings are a step apart, so the failure is read from the first reading after the
    // command to the last one before the fan proves, and at no other.
    let (first, last) = (failing[0].at, failing[failing.len() - 1].at);
    let (read_before, read_after) = (before[before.len() - 1].at, after[0].at);
    assert!(
        read_before < FAN_COMMANDED_AT && FAN_COMMANDED_AT < first,
        "{trace:#?}"
    );
    assert!(
        last < FAN_PROVES_AT && FAN_PROVES_AT < read_after,
        "{trace:#?}"
    );
    assert!(after.len() > 1, "the fan keeps running: {trace:#?}");
}

#[test]
fn no_step_of_the_scenario_falls_on_a_reading() {
    for at in [FAN_COMMANDED_AT, FAN_PROVES_AT] {
        assert_ne!(at.as_millis() % STEP.as_millis(), 0, "{at:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn two_runs_give_the_same_trace_of_every_point() {
    assert_eq!(play().await, play().await);
}
