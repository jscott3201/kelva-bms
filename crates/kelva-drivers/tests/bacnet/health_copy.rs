//! The copy of the health that the driver leaves outside of its lock, while the device and the driver change.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::Duration;

use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{DeviceState, HealthCopy, NetworkHealth, NetworkState};

use crate::support::{Bench, READ, SECOND};

const STEP: Duration = Duration::from_millis(50);

/// How old a copy may be here: the time between two of them, and two steps of the test.
const OLDEST: Duration = Duration::from_millis(1100);

fn states(health: &NetworkHealth) -> (NetworkState, DeviceState) {
    (health.state, health.devices[0].state)
}

/// Lets time pass, and looks at every copy meanwhile: it is no older than it may be, and says what the driver says when that
/// was the same for as long. Gives the last one.
async fn follow(bench: &Bench, time: Duration) -> HealthCopy {
    let mut seen = VecDeque::from([(bench.now(), states(&bench.read.health()))]);
    for _ in 0..time.as_millis() / STEP.as_millis() {
        bench.pass(STEP).await;
        let (now, copy) = (bench.now(), bench.read.health_copy());
        seen.push_back((now, states(&bench.read.health())));
        let age = |at: kelva_base::clock::Moment| {
            let age = now.monotonic().checked_duration_since(at.monotonic());
            age.unwrap()
        };
        assert!(age(copy.at) <= OLDEST, "{:?}", age(copy.at));
        seen.retain(|(at, _)| age(*at) <= OLDEST + STEP);
        let is = seen[seen.len() - 1].1;
        if seen.iter().all(|(_, was)| *was == is) {
            assert_eq!(states(&copy.health), is);
        }
    }
    HealthCopy::clone(&bench.read.health_copy())
}

/// The driver goes on leaving copies while it reads, while the device is silent, and while it waits to start again.
#[tokio::test(start_paused = true)]
async fn a_copy_is_a_second_old_at_most_while_the_device_and_the_link_come_and_go() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    let there = (NetworkState::Up, DeviceState::Online);
    assert_eq!(states(&follow(&bench, 20 * SECOND).await.health), there);
    device.stop_answering();
    let lost = (NetworkState::Degraded, DeviceState::Offline);
    assert_eq!(states(&follow(&bench, 40 * SECOND).await.health), lost);
    device.resume_answering();
    let longest = Limits::default().longest_probe_wait;
    let back = follow(&bench, longest + 10 * SECOND).await;
    assert_eq!(states(&back.health), there);
    bench.defect.store(true, Ordering::Relaxed);
    let failed = follow(&bench, 40 * SECOND).await.health;
    assert!(matches!(failed.state, NetworkState::Down { .. }));
    assert!(failed.restarts > 1, "{failed:?}");
    bench.defect.store(false, Ordering::Relaxed);
    let back = follow(&bench, 2 * longest).await;
    assert_eq!(states(&back.health), there);
}

/// However it ends. Nobody leaves a copy after that, also not for what a call has cost that was cut off then.
#[tokio::test(start_paused = true)]
async fn the_last_copy_of_a_driver_that_is_over_says_so() {
    for is_told in [true, false] {
        let (bench, _device) = Bench::with_device().await;
        let _updates = bench.watch(&READ);
        follow(&bench, 5 * SECOND).await;
        let Bench { read, task, .. } = bench;
        if is_told {
            task.stop().await;
        } else {
            drop(task);
            tokio::time::sleep(STEP).await;
        }
        let last = read.health_copy();
        assert_eq!(states(&last.health).0, NetworkState::Stopped);
        assert_eq!(last.health.devices, read.health().devices);
        tokio::time::sleep(600 * SECOND).await;
        assert_eq!(read.health_copy(), last);
    }
}
