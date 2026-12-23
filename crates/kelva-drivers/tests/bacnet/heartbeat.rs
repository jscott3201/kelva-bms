//! What a look at the heartbeat of a network sees: a driver that has nothing to do is as alive as one whose device
//! takes its time.

use std::io;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::error::Error;
use kelva_base::clock::SimulatedClock;
use kelva_base::supervision::{Heartbeat, ROUND};
use kelva_bench_device::{NodePort, Point};
use kelva_drivers::bacnet::{Limits, start_on};
use kelva_drivers::contract::{DeviceState, NetworkState, NotSent, Report, WriteAnswer};
use tokio::time::sleep;

use crate::orders::{collecting_with, finished, write};
use crate::support::{Bench, SECOND, device_id, person, settings};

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

/// Writes the setpoint, and gives with what came of it the longest silence until then: of the network, or of whoever
/// waits for the order and goes by the calls that the driver tells of.
async fn waited_for_a_write(bench: &mut Bench) -> (Result<Report, NotSent>, Duration) {
    let (path, calls) = (Heartbeat::default(), bench.write.calls());
    let mut waits = path.pulse();
    let order = bench.write.apply(write(bench, 21.5));
    let order = tokio::spawn(async move { path.while_calling(&calls, order).await });
    let mut silence = Duration::ZERO;
    while !order.is_finished() {
        let of_the_network = longest_silence(bench, SECOND).await;
        silence = silence.max(of_the_network).max(waits.look(SECOND));
    }
    (order.await.unwrap(), silence)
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

/// The stack asks the operating system for the addresses of the machine when it opens a link, and that has no limit.
#[tokio::test(start_paused = true)]
async fn a_link_that_opens_late_leaves_no_silence_and_one_that_never_opens_is_down_until_it_does() {
    let mut bench = Bench::new(Limits::default());
    // In ten minutes there are thirteen tries of ten seconds, with waits from a second to a minute in between. The next one
    // opens the link.
    for (takes, is_open, restarts) in [(DAY, false, 12), (9 * SECOND, true, 13)] {
        *bench.opening.lock().unwrap() = takes;
        let silence = longest_silence(&mut bench, 600 * SECOND).await;
        assert!(silence <= ROUND, "{silence:?} with {takes:?}");
        let health = bench.read.health();
        assert_eq!(health.state == NetworkState::Up, is_open, "{health:?}");
        let failure = health.last_failure.unwrap();
        assert_eq!(failure.text, "the link did not open in time");
        assert_eq!(health.restarts, restarts);
    }
}

/// The driver waits for its own read, and then behind an order that takes as long at each of its steps.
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

        let (_, silence) = waited_for_a_write(&mut bench).await;
        assert!(silence <= 2 * ROUND, "{silence:?} at {delay}");
        let silence = longest_silence(&mut bench, 60 * SECOND).await;
        assert!(silence <= ROUND, "{silence:?} at {delay}");
    }
}

/// Each part of the list comes in time, and all of them take longer than a call may. The order stands behind that read.
#[tokio::test(start_paused = true)]
async fn an_order_behind_a_long_list_of_objects_leaves_no_silence_and_the_inventory_is_whole() {
    let limits = Limits {
        poll_interval: 60 * SECOND,
        ..Limits::default()
    };
    let (mut bench, device, _updates) = collecting_with(limits).await;
    device.send_whole_list_in_segments(16, SECOND * 14 / 5);
    let read = Arc::clone(&bench.read);
    let inventory = tokio::spawn(async move { read.inventory(device_id(), person()).await });
    // The facts are read by then, and the list is on its way.
    bench.pass(SECOND).await;
    let began = bench.now().monotonic();
    let (report, silence) = waited_for_a_write(&mut bench).await;
    assert!(silence <= 2 * ROUND, "{silence:?}");
    assert_eq!(report.unwrap().answer, WriteAnswer::Accepted);
    // It did wait for that read, and not for more than its limit.
    let took = bench.now().monotonic().checked_duration_since(began);
    let took = took.unwrap();
    let longest = limits.longest_call;
    assert!(
        (longest - 2 * SECOND..=longest + 2 * SECOND).contains(&took),
        "{took:?}"
    );

    let found = finished(&bench, Box::pin(inventory))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.points.len(), Point::ALL.len());
    assert_eq!((found.unread, found.stopped), (vec![], None));
}
