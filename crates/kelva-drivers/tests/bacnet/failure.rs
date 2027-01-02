//! The driver's own failures: its link, its task and its end.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::Clock;
use kelva_base::id::DeviceId;
use kelva_base::supervision::Heartbeat;
use kelva_bench_device::InMemoryLink;
use kelva_drivers::bacnet::{Limits, start_on};
use kelva_drivers::contract::{
    CallError, Cause, Collected, DeviceState, DownReason, FailureKind, NetworkState, Outcome,
    Reason, ScanScope, Update, Via, WatchRefused, WriteBlocked,
};

use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, downs, point, samples, settings, sources,
    waiting,
};

#[tokio::test(start_paused = true)]
async fn a_link_that_fails_takes_every_point_down_and_comes_back_with_first_reads() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;

    bench.link.cut_off_node();
    bench.pass(POLL).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert!(
        lost.iter()
            .all(|down| down.reason == DownReason::DriverFailed)
    );
    let health = bench.read.health();
    assert!(
        matches!(health.state, NetworkState::Down { .. }),
        "{health:?}"
    );
    let failure = health.last_failure.unwrap();
    assert_eq!(failure.kind, FailureKind::Link);
    assert_eq!(failure.at, lost[0].at);
    assert!(failure.text.contains("cut the node off"), "{failure:?}");
    assert_eq!(bench.device().state, DeviceState::NotAsked);
    let state = bench.read.collection(point(1)).unwrap();
    assert_eq!(state.collected, Collected::NotCollected(Reason::NoAnswer));
    let record = bench.exchanges().pop().unwrap();
    assert_eq!(record.outcome, Outcome::LinkFailed);

    // It tries again at a growing distance, and says how often.
    bench.pass(60 * SECOND).await;
    let restarts = bench.read.health().restarts;
    assert!((5..=6).contains(&restarts), "{restarts}");
    // It is one silence, and the marks keep the time at which it began.
    assert_eq!(waiting(&mut updates).await, []);

    bench.link.reconnect_node();
    bench.pass(61 * SECOND).await;
    let health = bench.read.health();
    assert_eq!(health.state, NetworkState::Up);
    assert!(health.last_failure.is_some());
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_panics_is_started_again_and_no_point_looks_fresh_meanwhile() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;

    bench.defect.store(true, Ordering::Relaxed);
    bench.pass(POLL).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert_eq!(lost[0].reason, DownReason::DriverFailed);
    let health = bench.read.health();
    let failure = health.last_failure.unwrap();
    assert_eq!(failure.kind, FailureKind::Panicked);
    assert_eq!(failure.text, "a defect\u{FFFD}in the driver");
    // The call that the panic ended is in the log too.
    let record = bench.exchanges().pop().unwrap();
    assert_eq!(record.outcome, Outcome::Abandoned);

    bench.defect.store(false, Ordering::Relaxed);
    let mut found = Vec::new();
    while found.is_empty() {
        bench.pass(SECOND).await;
        found = waiting(&mut updates).await;
    }
    assert_eq!(found.len(), 3);
    for update in found {
        let kelva_drivers::contract::Update::Sample(sample) = update else {
            panic!("{update:?}");
        };
        assert_eq!(sample.via, Via::FirstRead);
    }
    assert!(bench.read.health().restarts >= 1);
}

#[tokio::test(start_paused = true)]
async fn the_wait_before_a_start_doubles_to_a_minute_and_begins_anew_after_a_long_run() {
    let bench = Bench::new(Limits::default());
    bench.link.cut_off_node();
    let mut waits = Vec::new();
    for _ in 0..8 {
        let before = bench.read.health().restarts;
        while bench.read.health().restarts == before {
            bench.pass(SECOND / 2).await;
        }
        if let NetworkState::Down { next_start } = bench.read.health().state {
            waits.push(next_start.as_secs());
        }
    }
    assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60, 60]);

    bench.link.reconnect_node();
    let _device = bench.start_device(INSTANCE).await;
    let _updates = bench.watch(&READ);
    bench.pass(180 * SECOND).await;
    assert_eq!(bench.read.health().state, NetworkState::Up);
    bench.link.cut_off_node();
    bench.pass(POLL).await;
    // The first wait again, or the second when the first is over by now.
    let NetworkState::Down { next_start } = bench.read.health().state else {
        panic!("{:?}", bench.read.health());
    };
    assert!(next_start <= 4 * SECOND, "{next_start:?}");
}

#[tokio::test(start_paused = true)]
async fn a_link_that_never_opened_leaves_the_points_down_and_the_calls_without_an_answer() {
    let link = InMemoryLink::new();
    link.cut_off_node();
    let bench = Bench::on(link, Limits::default());
    let mut updates = bench.watch(&READ);
    bench.pass(10 * SECOND).await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);

    // A point that joins now is down from the start.
    bench.read.unwatch(&[point(1)]);
    let mut again = bench.watch(&READ[..1]);
    assert_eq!(downs(&mut again).await[0].reason, DownReason::DriverFailed);

    let scope = ScanScope::BacnetInstances(INSTANCE..=INSTANCE);
    let scan = bench.read.scan(scope, Cause::Collection).await;
    assert_eq!(scan.unwrap_err(), CallError::NotRunning);
    let now = bench.read.read_now(&[point(1)], Cause::Collection).await;
    assert_eq!(now.unwrap_err(), CallError::NotRunning);
    let found = bench.read.inventory(device_id(), Cause::Collection).await;
    assert_eq!(found.unwrap_err(), CallError::NotRunning);
    assert_eq!(bench.link.sent_by_node().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_driver_that_is_stopped_leaves_every_point_down_and_every_stream_ended() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    let (read, link) = (bench.read, bench.link);
    bench.task.stop().await;

    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert_eq!(lost[0].reason, DownReason::DriverStopped);
    assert_eq!(updates.next().await, None);
    assert_eq!(read.health().state, NetworkState::Stopped);
    let refused = read.watch(sources(&READ)).unwrap_err();
    assert_eq!(refused, WatchRefused::Stopped);
    let sent = link.sent_by_node().len();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(link.sent_by_node().len(), sent);
}

/// A device that the driver does not have is never lost.
#[tokio::test(start_paused = true)]
async fn a_failed_link_and_a_panic_are_losses_of_the_device_and_a_stop_is_none() {
    for is_silent in [false, true] {
        let (bench, device) = Bench::with_device().await;
        let _updates = bench.watch(&READ);
        bench.settle().await;
        let another = DeviceId::mint(UNIX_EPOCH, [7; 10]).unwrap();
        let losses = || {
            assert_eq!(bench.write.losses(another), 0);
            bench.write.losses(device_id())
        };
        assert_eq!(losses(), 0);
        bench.link.cut_off_node();
        bench.pass(POLL).await;
        let after_the_link = losses();
        assert!(after_the_link > 0);
        bench.link.reconnect_node();
        bench.pass(61 * SECOND).await;
        bench.defect.store(true, Ordering::Relaxed);
        bench.pass(POLL).await;
        bench.defect.store(false, Ordering::Relaxed);
        bench.pass(61 * SECOND).await;
        let after_the_panic = losses();
        assert!(after_the_panic > after_the_link);

        if is_silent {
            device.stop_answering();
            bench.pass(60 * SECOND).await;
        }
        let before = losses();
        assert_eq!(before, after_the_panic + u64::from(is_silent));
        bench.task.stop().await;
        tokio::time::sleep(60 * SECOND).await;
        assert_eq!(losses(), before);
        let blocked = bench.write.may_write(device_id());
        assert_eq!(blocked, Err(WriteBlocked::NotRunning));
    }
}

#[tokio::test(start_paused = true)]
async fn a_driver_whose_task_is_dropped_stops_too() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    // In the middle of a request.
    device.stop_answering();
    bench.pass(POLL).await;
    let (read, diagnose, link) = (bench.read, bench.diagnose, bench.link);
    drop(bench.task);
    tokio::time::sleep(SECOND).await;
    assert_eq!(downs(&mut updates).await.len(), 3);
    assert_eq!(updates.next().await, None);
    assert_eq!(read.health().state, NetworkState::Stopped);
    let last = diagnose.exchanges(None, 100).records.pop().unwrap();
    assert_eq!(last.outcome, Outcome::Abandoned);
    let sent = link.sent_by_node().len();
    tokio::time::sleep(Duration::from_secs(600)).await;
    assert_eq!(link.sent_by_node().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn a_driver_whose_task_is_dropped_before_it_ran_at_all_stops_too() {
    let bench = Bench::new(Limits::default());
    let mut updates = bench.read.watch(sources(&READ)).unwrap();
    // Nothing was waited for since the start, so the task had no turn yet.
    assert_eq!(bench.read.health().state, NetworkState::Starting);
    drop(bench.task);
    for number in 1..=3 {
        let Some(Update::Down(down)) = updates.next().await else {
            panic!("no end for {number}");
        };
        assert_eq!(down.point, point(number));
        assert_eq!(down.reason, DownReason::DriverStopped);
    }
    assert_eq!(updates.next().await, None);
    assert_eq!(bench.read.health().state, NetworkState::Stopped);
    let refused = bench.read.watch(sources(&READ)).unwrap_err();
    assert_eq!(refused, WatchRefused::Stopped);
    let asked = bench.read.read_now(&[point(1)], Cause::CommandAuthority);
    assert!(asked.await.is_err());
    assert_eq!(bench.link.sent_by_node().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_call_that_waits_when_the_link_fails_ends_without_a_value() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    device.stop_answering();
    let points = [point(1)];
    let read = bench.read.read_now(&points, Cause::CommandAuthority);
    let (outcome, ()) = tokio::join!(read, async {
        bench.pass(SECOND).await;
        bench.link.cut_off_node();
        bench.pass(POLL).await;
    });
    let error = outcome.unwrap_err();
    assert!(
        matches!(error, CallError::NoAnswer | CallError::LinkFailed),
        "{error:?}"
    );
}

#[test]
fn a_driver_that_is_dropped_while_its_link_opens_stays_stopped() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_time()
        .build()
        .unwrap();
    let link = InMemoryLink::new();
    let (opens, opening) = mpsc::channel();
    let (go_on, waits) = mpsc::channel();
    let (port, waits) = (link.clone(), Mutex::new(waits));
    let connect = move || {
        opens.send(()).unwrap();
        waits.lock().unwrap().recv().unwrap();
        Ok(port.node_port())
    };
    let driver = runtime.block_on(async {
        let heartbeat = Heartbeat::default();
        start_on(
            settings(Limits::default()),
            Clock::system(),
            heartbeat,
            connect,
        )
        .unwrap()
    });
    let mut updates = driver.read.watch(sources(&READ)).unwrap();
    opening.recv().unwrap();
    // One thread is in the middle of opening the link while another ends the supervisor.
    drop(driver.task);
    while driver.read.health().state != NetworkState::Stopped {
        std::thread::sleep(Duration::from_millis(1));
    }
    let stopped = driver.read.health();
    go_on.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(driver.read.health(), stopped);
    let now = driver.read.read_now(&[], Cause::Collection);
    assert_eq!(runtime.block_on(now), Ok(vec![]));
    let scope = ScanScope::BacnetInstances(INSTANCE..=INSTANCE);
    let scan = runtime.block_on(driver.read.scan(scope, Cause::Collection));
    assert_eq!(scan, Err(CallError::NotRunning));
    assert_eq!(link.sent_by_node().len(), 0);
    let lost = runtime.block_on(async {
        let mut lost = Vec::new();
        while let Some(update) = updates.next().await {
            lost.push(update);
        }
        lost
    });
    assert_eq!(lost.len(), 3);
}
