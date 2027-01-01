//! The end of the link's receive side, with the reason that the stack gives for it: while the driver collects,
//! with a call under way, and while the driver closes the link itself.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kelva_bench_device::InMemoryLink;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, DeviceState, DownReason, FailureKind, NetworkState, NotSent, Operation, Outcome,
    ScanScope, Value, Via, WriteAnswer,
};
use tokio::task::yield_now;

use crate::orders::{collecting, finished, release, write};
use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, downs, person, point, samples, written,
};

/// Ends the receive side of the node's open port. The second argument is the defect of the port.
type End = fn(&InMemoryLink, &AtomicBool);

/// Every way in which the receive side can end that is not the driver's own, and what the failure says of it.
const ENDS: [(End, &str); 3] = [
    (
        |link, _| link.end_receiving(),
        "its transport stopped receiving by itself",
    ),
    (
        |link, _| link.close_node(),
        "its transport was closed on purpose",
    ),
    (
        |link, defect| {
            defect.store(true, Ordering::Relaxed);
            link.end_receiving();
        },
        "the task that takes what it receives has ended",
    ),
];

/// How long a port takes to close here: a part of the time that the driver gives it, and longer than that.
const CLOSINGS: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(60 * 60)];

fn everything() -> ScanScope {
    ScanScope::BacnetInstances(0..=4_194_302)
}

impl Bench {
    fn end(&self, end: End) {
        end(&self.link, &self.defect);
    }

    /// Lets time pass until the driver closes its port, which takes `takes`, and ends the receive side then.
    /// Gives the driver time to open another, which works.
    async fn end_while_it_closes(&self, takes: Duration, end: End) {
        *self.closing.takes.lock().unwrap() = takes;
        let before = self.closing.begun.load(Ordering::Relaxed);
        while self.closing.begun.load(Ordering::Relaxed) == before {
            self.pass(SECOND / 20).await;
        }
        self.end(end);
        self.settle().await;
        self.defect.store(false, Ordering::Relaxed);
        self.link.reconnect_node();
        *self.closing.takes.lock().unwrap() = Duration::ZERO;
        self.pass(3 * SECOND).await;
    }
}

#[tokio::test(start_paused = true)]
async fn whatever_ends_the_receive_side_while_the_driver_collects_the_link_has_failed_and_opens_again()
 {
    for (end, reason) in ENDS {
        let (bench, _device) = Bench::with_device().await;
        let mut updates = bench.watch(&READ);
        bench.settle().await;
        samples(&mut updates).await;
        for (restarts, wait) in [(1, 1), (2, 2), (3, 4)] {
            bench.end(end);
            bench.settle().await;
            bench.defect.store(false, Ordering::Relaxed);
            let lost = downs(&mut updates).await;
            assert_eq!(lost.len(), 3, "{reason}");
            assert!(lost.iter().all(|it| it.reason == DownReason::DriverFailed));
            let health = bench.read.health();
            let next_start = wait * SECOND;
            assert_eq!(health.state, NetworkState::Down { next_start }, "{reason}");
            let failure = health.last_failure.unwrap();
            assert_eq!(failure.kind, FailureKind::Link);
            let text = format!("the link no longer receives: {reason}");
            assert_eq!(failure.text, text);

            bench.pass(next_start).await;
            let health = bench.read.health();
            assert_eq!(health.state, NetworkState::Up, "{reason}");
            assert_eq!((health.restarts, health.reopened), (restarts, 0));
            let found = samples(&mut updates).await;
            assert_eq!(found.len(), 3, "{reason}");
            assert!(found.iter().all(|sample| sample.via == Via::FirstRead));
        }
    }
}

/// What a caller of `operation` is told. Nobody asks for the regular read, so nobody is told of it.
async fn told(bench: &Bench, operation: Operation) -> CallError {
    let points = [point(1)];
    let told = match operation {
        Operation::ReadNow => bench.read.read_now(&points, person()).await.err(),
        Operation::Inventory => bench.read.inventory(device_id(), person()).await.err(),
        Operation::Write => match bench.write.apply(write(bench, 21.0)).await {
            Err(NotSent::Unread(error)) => Some(error),
            other => panic!("{other:?}"),
        },
        _ => Some(CallError::LinkFailed),
    };
    told.unwrap()
}

#[tokio::test(start_paused = true)]
async fn what_waits_for_the_device_when_the_receive_side_ends_fails_at_once_and_is_no_miss_of_it() {
    for operation in [
        Operation::Poll,
        Operation::ReadNow,
        Operation::Inventory,
        Operation::Write,
    ] {
        for (end, reason) in ENDS {
            let (bench, device, mut updates) = collecting().await;
            samples(&mut updates).await;
            if operation == Operation::Poll {
                bench.pass(POLL - 2 * SECOND).await;
            }
            device.stop_answering();
            let sent = bench.link.sent_by_node().len();
            let ends = async {
                // The regular read comes in the middle of this, and the others at once.
                bench.pass(5 * SECOND / 2).await;
                let waits = bench.link.sent_by_node().len() == sent + 1;
                assert!(waits, "{operation:?}");
                let before = bench.exchanges().len();
                bench.end(end);
                bench.settle().await;
                let ended = bench.exchanges().split_off(before);
                let ended = ended.iter().map(|one| (one.operation, one.outcome));
                let ended: Vec<_> = ended.collect();
                assert_eq!(ended, [(operation, Outcome::LinkFailed)], "{reason}");
            };
            let (told, ()) = tokio::join!(told(&bench, operation), ends);
            assert_eq!(told, CallError::LinkFailed, "{operation:?}");
            let lost = downs(&mut updates).await;
            let reasons: Vec<_> = lost.iter().map(|down| down.reason).collect();
            assert_eq!(reasons, [DownReason::DriverFailed; 3], "{operation:?}");
            assert_eq!(bench.device().state, DeviceState::NotAsked, "{operation:?}");
            let health = bench.read.health();
            assert!(matches!(health.state, NetworkState::Down { .. }));
            let failure = health.last_failure.unwrap();
            assert!(failure.text.ends_with(reason), "{failure:?}");
            assert_eq!(written(&bench.link), []);
        }
    }
}

/// The write has reached the device by then, so nobody may say that it was not sent, and nobody sends it again.
#[tokio::test(start_paused = true)]
async fn an_order_whose_answer_is_cut_off_is_sent_once_and_the_slot_says_over_the_new_link_what_came_of_it()
 {
    for is_release in [false, true] {
        for (end, reason) in ENDS {
            let (bench, device, _updates) = collecting().await;
            if is_release {
                let written = finished(&bench, bench.write.apply(write(&bench, 21.0))).await;
                assert_eq!(written.unwrap().answer, WriteAnswer::Accepted);
            }
            device.answer_after(SECOND / 2);
            let before = written(&bench.link).len();
            let order = if is_release {
                bench.write.release(release(&bench, &[21.0]))
            } else {
                bench.write.apply(write(&bench, 21.0))
            };
            let order = tokio::spawn(order);
            // The slot was read, and the request waits at the device.
            bench.pass(SECOND * 3 / 4).await;
            assert_eq!(written(&bench.link).len(), before + 1, "{reason}");
            bench.end(end);
            bench.settle().await;
            bench.defect.store(false, Ordering::Relaxed);
            assert!(order.is_finished(), "{reason}");
            let report = order.await.unwrap().unwrap();
            assert!(report.taken);
            assert_eq!(report.answer, WriteAnswer::Nothing, "{reason}");
            assert_eq!(report.after, Err(CallError::LinkFailed), "{reason}");

            bench.pass(10 * SECOND).await;
            assert_eq!(bench.read.health().state, NetworkState::Up);
            let place = bench.write.place_of(point(1)).unwrap();
            let levels = finished(&bench, bench.write.inspect(place)).await.unwrap();
            let held = (!is_release).then_some(Ok(Value::Number(21.0)));
            assert_eq!(levels.at(Some(8)), held.as_ref(), "{reason}");
            assert_eq!(written(&bench.link).len(), before + 1, "{reason}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_end_that_comes_while_the_driver_stops_is_no_failure() {
    for takes in CLOSINGS {
        for (end, reason) in ENDS {
            let (bench, _device) = Bench::with_device().await;
            let _updates = bench.watch(&READ);
            bench.settle().await;
            *bench.closing.takes.lock().unwrap() = takes;
            let Bench {
                read,
                task,
                closing,
                link,
                defect,
                ..
            } = bench;
            let stopped = tokio::spawn(task.stop());
            while closing.begun.load(Ordering::Relaxed) == 0 {
                yield_now().await;
            }
            end(&link, &defect);
            stopped.await.unwrap();
            let health = read.health();
            assert_eq!(health.state, NetworkState::Stopped, "{reason}");
            assert_eq!(
                (health.last_failure, health.restarts),
                (None, 0),
                "{reason}"
            );
        }
    }
}

/// The stop is asked for this many steps of the other tasks after the end, or before it.
#[tokio::test(start_paused = true)]
async fn an_end_at_any_moment_around_the_stop_is_no_failure_once_the_stop_was_asked_for() {
    for steps in -12_i32..=12 {
        for (end, reason) in ENDS {
            let (bench, _device) = Bench::with_device().await;
            let _updates = bench.watch(&READ);
            bench.settle().await;
            if steps >= 0 {
                bench.end(end);
            }
            for _ in 0..steps {
                yield_now().await;
            }
            let before = bench.read.health();
            let Bench {
                read,
                task,
                link,
                defect,
                ..
            } = bench;
            let stopped = tokio::spawn(task.stop());
            for _ in steps..0 {
                yield_now().await;
            }
            if steps < 0 {
                end(&link, &defect);
            }
            stopped.await.unwrap();
            let health = read.health();
            assert_eq!(health.state, NetworkState::Stopped, "{reason}");
            assert_eq!(health.last_failure, before.last_failure, "{steps} {reason}");
        }
    }
}

/// The driver closes the old link after a failure. That one is told, and no other comes with the close.
#[tokio::test(start_paused = true)]
async fn an_end_that_comes_while_the_driver_closes_a_failed_link_is_no_second_failure() {
    for takes in CLOSINGS {
        for (end, reason) in ENDS {
            let (bench, _device) = Bench::with_device().await;
            let _updates = bench.watch(&READ);
            bench.settle().await;
            bench.link.cut_off_node();
            bench.end_while_it_closes(takes, end).await;
            let health = bench.read.health();
            assert_eq!(health.state, NetworkState::Up, "{reason}");
            assert_eq!(health.restarts, 1, "{reason}");
            let failure = health.last_failure.unwrap();
            assert!(failure.text.contains("cut the node off"), "{failure:?}");
        }
    }
}

/// The driver closes a link over which the device is silent, and opens another.
#[tokio::test(start_paused = true)]
async fn an_end_that_comes_while_the_driver_closes_a_silent_link_is_no_failure() {
    let limits = Limits {
        longest_probe_wait: 10 * SECOND,
        ..Limits::default()
    };
    for takes in CLOSINGS {
        for (end, reason) in ENDS {
            let (bench, device) = Bench::with_limits(limits).await;
            let _updates = bench.watch(&READ);
            bench.settle().await;
            device.stop_answering();
            bench.end_while_it_closes(takes, end).await;
            let health = bench.read.health();
            assert_eq!((health.reopened, health.restarts), (1, 0), "{reason}");
            assert_eq!(health.last_failure, None, "{reason}");

            device.resume_answering();
            bench.pass(11 * SECOND).await;
            assert_eq!(bench.device().state, DeviceState::Online, "{reason}");
            assert_eq!(bench.read.health().restarts, 0, "{reason}");
        }
    }
}

/// The first of these is a scan that runs to its end, which shows what the others had found.
#[tokio::test(start_paused = true)]
async fn a_scan_whose_link_ends_fails_at_once_whether_it_had_an_answer_or_not() {
    for answers in [0, 1] {
        for end in std::iter::once(None).chain(ENDS.map(Some)) {
            let bench = Bench::new(Limits::default());
            let _device = match answers {
                0 => None,
                _ => Some(bench.start_device(INSTANCE).await),
            };
            bench.settle().await;
            let scan = tokio::spawn({
                let read = Arc::clone(&bench.read);
                async move { read.scan(everything(), person()).await }
            });
            bench.pass(SECOND).await;
            assert!(!scan.is_finished());
            let Some((end, reason)) = end else {
                let found = finished(&bench, Box::pin(scan)).await.unwrap();
                assert_eq!(found.unwrap().len(), answers);
                continue;
            };
            bench.end(end);
            bench.settle().await;
            assert!(scan.is_finished(), "{reason}");
            let failed = scan.await.unwrap();
            assert_eq!(failed, Err(CallError::LinkFailed), "{answers} {reason}");
            let record = bench.exchanges().pop().unwrap();
            let record = (record.operation, record.outcome);
            assert_eq!(record, (Operation::Scan, Outcome::LinkFailed), "{reason}");
        }
    }
}

/// The driver closes the link then, and the scan that is under way cannot hear the rest.
#[tokio::test(start_paused = true)]
async fn a_scan_under_way_when_the_link_fails_for_another_reason_fails_too() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.pass(POLL - SECOND).await;
    let scan = bench.read.scan(everything(), person());
    let ((), failed) = tokio::join!(
        async {
            bench.settle().await;
            bench.link.cut_off_node();
            bench.pass(2 * SECOND).await;
        },
        scan
    );
    assert_eq!(failed, Err(CallError::LinkFailed));
}
