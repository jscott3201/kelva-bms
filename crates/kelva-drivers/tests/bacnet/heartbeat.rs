//! What a look at the heartbeat of a network sees: a driver that has nothing to do is as alive as one whose device
//! takes its time.

use std::io;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::error::Error;
use kelva_base::clock::SimulatedClock;
use kelva_base::supervision::{Heartbeat, ROUND};
use kelva_bench_device::{NodePort, Point};
use kelva_drivers::bacnet::{Limits, start_on};
use kelva_drivers::contract::{DeviceState, NetworkState};
use tokio::time::sleep;

use crate::orders::{collecting_with, write};
use crate::support::{Bench, SECOND, settings};

const DAY: Duration = Duration::from_secs(86_400);

/// The longest silence that a look each second sees in the next `time`.
async fn longest_silence(bench: &mut Bench, time: Duration) -> Duration {
    let mut longest = Duration::ZERO;
    for _ in 0..time.as_secs() {
        bench.clock.advance(SECOND);
        sleep(SECOND).await;
        longest = longest.max(bench.pulse.look(SECOND));
    }
    longest
}

#[tokio::test(start_paused = true)]
async fn a_network_with_the_longest_waits_marks_all_the_time_with_a_device_and_without_one() {
    let limits = Limits {
        poll_interval: DAY,
        longest_probe_wait: DAY,
        misses_before_offline: 1,
        ..Limits::default()
    };
    // The next read is a day after the first one, and so is the next probe of the device that is lost.
    let (with_device, _device) = Bench::with_limits(limits).await;
    let without_one = Bench::new(limits);
    for (mut bench, expected) in [
        (with_device, DeviceState::Online),
        (without_one, DeviceState::Offline),
    ] {
        let _updates = bench.watch(&[Point::SupplyAirTemperature]);
        let silence = longest_silence(&mut bench, 3600 * SECOND).await;
        assert!(silence <= ROUND, "{silence:?}");
        let state = bench.device().state;
        assert_eq!(state, expected);
    }
}

/// Up to a minute passes between two tries.
#[tokio::test(start_paused = true)]
async fn a_network_that_waits_to_open_its_link_again_marks_all_the_time() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let heartbeat = Heartbeat::default();
    let mut pulse = heartbeat.pulse();
    let fails = || Err::<NodePort, _>(Error::from(io::Error::other("no such interface")));
    let driver = start_on(settings(Limits::default()), clock.clock(), heartbeat, fails).unwrap();
    for second in 0..3600 {
        sleep(SECOND).await;
        let silence = pulse.look(SECOND);
        assert!(silence <= ROUND, "{silence:?} at {second}");
    }
    let state = driver.read.health().state;
    assert!(matches!(state, NetworkState::Down { .. }), "{state:?}");
}

/// The driver waits for its own read, and then behind an order that takes as long at each of its steps. Whoever waits for
/// the order goes by the calls that the driver tells of.
#[tokio::test(start_paused = true)]
async fn a_device_that_takes_its_time_within_the_limit_of_a_call_leaves_no_silence() {
    // A request may wait for a minute at most, and here a call may take no longer. With 20 seconds the write is still in
    // time to be sent, and its order takes longer than a call may.
    for delay in [9_000, 15_000, 20_000, 59_999] {
        let limits = Limits {
            request_timeout: 60 * SECOND,
            longest_call: 60 * SECOND,
            ..Limits::default()
        };
        let (mut bench, device, _updates) = collecting_with(limits).await;
        device.answer_after(Duration::from_millis(delay));
        let silence = longest_silence(&mut bench, 300 * SECOND).await;
        assert!(silence <= ROUND, "{silence:?} at {delay}");

        let (path, calls) = (Heartbeat::default(), bench.write.calls());
        let mut waits = path.pulse();
        let order = bench.write.apply(write(&bench, 21.5));
        let order = tokio::spawn(async move { path.while_calling(&calls, order).await });
        let mut silence = Duration::ZERO;
        while !order.is_finished() {
            let of_the_network = longest_silence(&mut bench, SECOND).await;
            silence = silence.max(of_the_network).max(waits.look(SECOND));
        }
        assert!(silence <= 2 * ROUND, "{silence:?} at {delay}");
        let silence = longest_silence(&mut bench, 60 * SECOND).await;
        assert!(silence <= ROUND, "{silence:?} at {delay}");
    }
}
