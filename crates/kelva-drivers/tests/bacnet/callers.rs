//! Callers that take long, or make a call and never come back for its answer. None of them stops the
//! regular reads.

use std::sync::Arc;
use std::time::Duration;

use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, DeviceState, NetworkState, Operation, Outcome, ScanScope,
};
use tokio::time::timeout;

use crate::support::{Bench, POLL, READ, SECOND, device_id, person, point, samples, waiting};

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
        let probes = records.filter(|record| record.operation == Operation::Probe);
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
