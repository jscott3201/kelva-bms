//! Callers that take long, or make a call and never come back for its answer. None of them stops the
//! regular reads.

use std::future::poll_fn;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, DeviceState, NetworkState, Operation, Outcome, ScanScope,
};
use tokio::runtime::{Builder, Runtime};
use tokio::time::timeout;

use crate::support::{
    Bench, POLL, READ, SECOND, calls_in, device_id, person, point, samples, waiting,
};

/// Looks for every device there could be, which takes as long as the limit for a scan.
fn everything() -> ScanScope {
    ScanScope::BacnetInstances(0..=4_194_302)
}

/// Polls `call` at least once and no further than it gets without time.
async fn begin<F: Future + Unpin>(call: &mut F)
where
    F::Output: std::fmt::Debug,
{
    let ended = timeout(Duration::ZERO, call).await;
    assert!(ended.is_err(), "it ended at once: {ended:?}");
}

#[tokio::test(start_paused = true)]
async fn a_long_call_does_not_keep_a_device_that_is_back_from_being_found() {
    let limits = Limits {
        longest_probe_wait: 20 * SECOND,
        scan_wait: 60 * SECOND,
        ..Limits::default()
    };
    for cause in [person(), Cause::CommandAuthority, Cause::Collection] {
        let (bench, device) = Bench::with_limits(limits).await;
        let mut updates = bench.watch(&READ);
        bench.settle().await;
        device.stop_answering();
        bench.pass(300 * SECOND).await;
        assert!(bench.read.health().reopened > 5);
        waiting(&mut updates).await;

        let read = Arc::clone(&bench.read);
        let scan = tokio::spawn(async move { read.scan(everything(), cause).await });
        bench.settle().await;
        device.resume_answering();
        // The next probe is due within the longest wait, and needs no turn.
        bench.pass(21 * SECOND).await;
        assert!(!scan.is_finished());
        assert_eq!(bench.device().state, DeviceState::Online);
        assert_eq!(samples(&mut updates).await.len(), 3);

        // The link over which the device answers stays, also when the call is over.
        let reopened = bench.read.health().reopened;
        bench.pass(60 * SECOND).await;
        assert!(scan.await.unwrap().is_ok());
        assert_eq!(bench.read.health().reopened, reopened);
        assert_eq!(bench.device().state, DeviceState::Online);
    }
}

#[tokio::test(start_paused = true)]
async fn a_silent_device_is_probed_at_its_pace_while_a_long_call_keeps_the_link_open() {
    let limits = Limits {
        longest_probe_wait: 10 * SECOND,
        scan_wait: 60 * SECOND,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let _updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(120 * SECOND).await;
    let scan = bench.read.scan(everything(), person());
    let probes = || {
        let records = bench.exchanges().into_iter();
        let probes = records.filter(|record| record.operation == Some(Operation::Probe));
        probes.count()
    };
    let (found, ()) = tokio::join!(scan, async {
        bench.settle().await;
        let (reopened, before) = (bench.read.health().reopened, probes());
        // Each probe takes 3 seconds, and the next one comes 10 seconds later.
        bench.pass(52 * SECOND).await;
        assert_eq!(probes() - before, 4);
        assert_eq!(bench.read.health().reopened, reopened);
        bench.pass(10 * SECOND).await;
        assert_eq!(bench.read.health().reopened, reopened + 1);
    });
    assert_eq!(found, Ok(vec![]));
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_back_during_a_long_call_keeps_its_link_and_its_callers_do_not_wait() {
    let limits = Limits {
        longest_probe_wait: 10 * SECOND,
        scan_wait: 60 * SECOND,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let mut updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(120 * SECOND).await;
    waiting(&mut updates).await;
    let read = Arc::clone(&bench.read);
    let scan = tokio::spawn(async move { read.scan(everything(), person()).await });
    // Two probes are missed while the scan is under way, so a new link is wanted.
    bench.pass(30 * SECOND).await;
    let reopened = bench.read.health().reopened;
    device.resume_answering();
    bench.pass(14 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(samples(&mut updates).await.len(), 3);
    assert!(!scan.is_finished());
    let points = [point(1)];
    let command = bench.read.read_now(&points, Cause::CommandAuthority);
    assert!(timeout(SECOND, command).await.unwrap().is_ok());
    bench.pass(30 * SECOND).await;
    assert!(scan.await.unwrap().is_ok());
    assert_eq!(bench.read.health().reopened, reopened);
}

/// Polls `call` as a task of `caller` does.
async fn polled_on<F: Future + Unpin>(caller: &Runtime, mut call: F) -> F::Output {
    let polled = poll_fn(|context| {
        let _is_there = caller.enter();
        Pin::new(&mut call).poll(context)
    });
    let ended = timeout(10 * SECOND, polled).await;
    ended.expect("the call runs without the runtime of its caller")
}

/// A service has a runtime of its own, and that may freeze while the call has the turn of the device. Nobody runs anything
/// on the one of the caller here.
#[tokio::test(start_paused = true)]
async fn a_call_runs_with_the_driver_and_not_on_the_runtime_of_its_caller() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    let caller = Builder::new_current_thread().build().unwrap();
    let points = [point(1)];
    let read = bench.read.read_now(&points, person());
    assert!(polled_on(&caller, read).await.is_ok());
    let inventory = bench.read.inventory(device_id(), person());
    assert!(polled_on(&caller, inventory).await.is_ok());
    let scan = bench.read.scan(everything(), person());
    assert!(polled_on(&caller, scan).await.is_ok());
    caller.shutdown_background();
}

#[tokio::test(start_paused = true)]
async fn a_call_that_is_begun_and_never_polled_again_holds_up_no_read() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    let points = [point(1)];
    let mut inventory = bench.read.inventory(device_id(), person());
    let mut scan = bench.read.scan(everything(), Cause::Collection);
    let mut read = bench.read.read_now(&points, Cause::CommandAuthority);
    begin(&mut inventory).await;
    begin(&mut scan).await;
    begin(&mut read).await;
    let before = bench.read.health().usage.collection.requests;
    bench.pass(60 * SECOND).await;
    let health = bench.read.health();
    assert_eq!((health.state, health.late_polls), (NetworkState::Up, 0));
    // Twelve regular reads, and the scan.
    assert_eq!(health.usage.collection.requests - before, 12 + 1);
    assert_eq!(bench.device().last_error, None);
    assert_eq!(samples(&mut updates).await.len(), 3);

    // Another call for the same cause did not wait either, and the answers are still there.
    let another = bench.read.read_now(&points, Cause::CommandAuthority);
    assert!(timeout(SECOND, another).await.unwrap().is_ok());
    assert_eq!(read.await.unwrap().len(), 1);
    assert_eq!(scan.await.unwrap().len(), 1);
    assert!(inventory.await.unwrap().points.len() > 3);
}

#[tokio::test(start_paused = true)]
async fn a_call_that_is_never_polled_again_does_not_keep_a_lost_device_away() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    device.stop_answering();
    let points = [point(1)];
    let mut kept = bench.read.read_now(&points, person());
    begin(&mut kept).await;
    bench.pass(300 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Offline);
    assert!(bench.read.health().reopened > 2);
    waiting(&mut updates).await;
    device.resume_answering();
    bench.pass(61 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Online);
    assert_eq!(samples(&mut updates).await.len(), 3);
    assert_eq!(kept.await, Err(CallError::NoAnswer));
}

#[tokio::test(start_paused = true)]
async fn a_call_that_is_given_up_sends_nothing_more_and_gives_its_turn_to_the_next() {
    let (bench, device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    bench.settle().await;
    device.stop_answering();
    let points = [point(1)];
    let mut given_up = bench.read.read_now(&points, person());
    begin(&mut given_up).await;
    bench.settle().await;
    drop(given_up);
    device.resume_answering();
    let next = timeout(SECOND, bench.read.read_now(&points, person()));
    assert!(next.await.unwrap().is_ok());
    let records = bench.exchanges();
    let outcomes: Vec<_> = records.iter().map(|record| record.outcome).collect();
    let expected = [Outcome::Answered, Outcome::Abandoned, Outcome::Answered];
    assert_eq!(outcomes, expected);
    bench.pass(POLL).await;
    assert_eq!(bench.device().missed, 0);
}

#[tokio::test(start_paused = true)]
async fn a_call_that_is_kept_ends_with_the_driver_and_sends_nothing_after_it() {
    for is_dropped in [true, false] {
        let (bench, device) = Bench::with_device().await;
        let _updates = bench.watch(&READ);
        bench.settle().await;
        // One thing at a time, so that it takes many requests.
        device.refuse_multiple();
        device.answer_after(SECOND / 5);
        let points = [point(1)];
        let mut inventory = bench.read.inventory(device_id(), person());
        let mut next = bench.read.inventory(device_id(), person());
        let mut scan = bench.read.scan(everything(), Cause::CommandAuthority);
        let mut not_begun = bench.read.inventory(device_id(), person());
        begin(&mut inventory).await;
        begin(&mut next).await;
        begin(&mut scan).await;
        bench.pass(SECOND).await;
        let (read, log, link) = (
            Arc::clone(&bench.read),
            Arc::clone(&bench.diagnose),
            bench.link.clone(),
        );
        let before = link.sent_by_node().len();
        bench.pass(SECOND).await;
        assert!(link.sent_by_node().len() > before + 1);

        if is_dropped {
            drop(bench.task);
            // Nobody waits for the end, so a request may still go out beside it.
            tokio::time::sleep(SECOND / 100).await;
        } else {
            assert!(!bench.closed.load(Ordering::Relaxed));
            bench.task.stop().await;
            assert!(bench.closed.load(Ordering::Relaxed));
        }
        let sent = link.sent_by_node().len();
        tokio::time::sleep(300 * SECOND).await;
        assert_eq!(link.sent_by_node().len(), sent, "{is_dropped}");
        assert_eq!(read.health().state, NetworkState::Stopped);
        for call in [&mut inventory, &mut next, &mut not_begun] {
            assert_eq!(call.await, Err(CallError::NotRunning), "{is_dropped}");
        }
        assert_eq!(scan.await, Err(CallError::NotRunning));
        let late = read.read_now(&points, person()).await;
        assert_eq!(late, Err(CallError::NotWatched(point(1))));
        // What was under way is in the log, with what it had cost.
        let records = calls_in(&*log);
        let abandoned = records
            .iter()
            .filter(|one| one.outcome == Outcome::Abandoned);
        let mut abandoned: Vec<_> = abandoned.map(|one| one.operation.unwrap()).collect();
        abandoned.retain(|one| *one != Operation::Poll);
        abandoned.sort_by_key(|one| *one == Operation::Scan);
        assert_eq!(abandoned, [Operation::Inventory, Operation::Scan]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_command_does_not_wait_for_one_who_looks_for_a_fault_when_a_new_link_is_wanted() {
    let limits = Limits {
        longest_probe_wait: 10 * SECOND,
        scan_wait: 60 * SECOND,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let _updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(120 * SECOND).await;
    let scan = bench.read.scan(everything(), person());
    let (found, ()) = tokio::join!(scan, async {
        // Two probes are missed, so the turns are waited for.
        bench.pass(30 * SECOND).await;
        let reopened = bench.read.health().reopened;
        let began = bench.now().monotonic();
        let command = bench.read.inventory(device_id(), Cause::CommandAuthority);
        let command = async { (command.await, bench.now().monotonic()) };
        let ((outcome, ended), ()) = tokio::join!(command, bench.pass(20 * SECOND));
        assert_eq!(outcome, Err(CallError::NoAnswer));
        // It may wait for one probe, and then for its own answer.
        let took = ended.checked_duration_since(began).unwrap();
        assert!(took <= 7 * SECOND, "{took:?}");
        assert_eq!(bench.read.health().reopened, reopened);
        bench.pass(20 * SECOND).await;
        assert_eq!(bench.read.health().reopened, reopened + 1);
    });
    assert_eq!(found, Ok(vec![]));
}

#[tokio::test(start_paused = true)]
async fn a_scan_whose_question_never_gets_out_ends_and_gives_its_turn_to_the_next() {
    let (bench, _device) = Bench::with_device().await;
    bench.stuck.store(true, Ordering::Relaxed);
    let limits = Limits::default();
    let longest = limits.scan_wait + limits.longest_call;
    let scan = timeout(
        longest + SECOND,
        bench.read.scan(everything(), Cause::Collection),
    );
    assert_eq!(scan.await.unwrap(), Err(CallError::TookTooLong));
    assert_eq!(bench.exchanges()[0].outcome, Outcome::Abandoned);
    bench.stuck.store(false, Ordering::Relaxed);
    let next = bench.read.scan(everything(), Cause::Collection).await;
    assert_eq!(next.unwrap().len(), 1);
}
