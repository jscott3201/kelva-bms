//! A link that hears nothing any more, with a sign of it and without one.

use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    CallError, Cause, DeviceState, DownReason, FailureKind, NetworkState, ScanScope, Via,
};

use crate::support::{
    Bench, INSTANCE, POLL, READ, SECOND, device_id, downs, person, samples, waiting,
};

#[tokio::test(start_paused = true)]
async fn a_link_whose_receive_side_ends_has_failed_and_is_opened_again() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;

    bench.link.end_receiving();
    bench.settle().await;
    let lost = downs(&mut updates).await;
    assert_eq!(lost.len(), 3);
    assert!(
        lost.iter()
            .all(|down| down.reason == DownReason::DriverFailed)
    );
    let health = bench.read.health();
    assert!(matches!(health.state, NetworkState::Down { .. }));
    let failure = health.last_failure.unwrap();
    assert_eq!(failure.kind, FailureKind::Link);
    assert!(failure.text.contains("no longer receives"), "{failure:?}");

    bench.pass(2 * SECOND).await;
    let health = bench.read.health();
    assert_eq!((health.state, health.restarts), (NetworkState::Up, 1));
    assert_eq!(health.reopened, 0);
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|sample| sample.via == Via::FirstRead));
}

#[tokio::test(start_paused = true)]
async fn a_receive_side_that_ends_again_and_again_is_waited_for_at_a_growing_distance() {
    let (bench, _device) = Bench::with_device().await;
    let _updates = bench.watch(&READ);
    for _ in 0..1_200 {
        bench.link.end_receiving();
        bench.pass(SECOND / 10).await;
    }
    // After 1, 2, 4, 8, 16, 32 and 60 seconds.
    let restarts = bench.read.health().restarts;
    assert!((5..=7).contains(&restarts), "{restarts}");
}

#[tokio::test(start_paused = true)]
async fn a_link_that_is_deaf_without_a_sign_is_opened_again_while_the_device_is_silent() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;

    bench.link.silence_receiving();
    bench.pass(30 * SECOND).await;
    assert_eq!(downs(&mut updates).await.len(), 3);
    assert_eq!(bench.device().state, DeviceState::Offline);
    assert_eq!(bench.read.health().reopened, 0);

    bench.pass(100 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Online);
    let found = samples(&mut updates).await;
    assert_eq!(found.len(), 3);
    // It is no failure: the device may have been silent for a reason of its own.
    let health = bench.read.health();
    assert_eq!((health.reopened, health.restarts), (1, 0));
    assert_eq!(health.last_failure, None);
    assert_eq!(health.state, NetworkState::Up);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_gone_costs_one_new_link_in_each_longest_wait_and_no_news() {
    let (bench, device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    device.stop_answering();
    bench.pass(60 * SECOND).await;
    assert_eq!(downs(&mut updates).await.len(), 3);
    let since = bench.device().since;

    bench.pass(630 * SECOND).await;
    let reopened = bench.read.health().reopened;
    assert!((9..=10).contains(&reopened), "{reopened}");
    assert_eq!(waiting(&mut updates).await, []);
    assert_eq!(bench.device().since, since);
    assert_eq!(bench.read.health().restarts, 0);
    // The probes keep their distance over it.
    let asked = bench.exchanges().len();
    bench.pass(189 * SECOND).await;
    assert_eq!(bench.exchanges().len() - asked, 3);
}

#[tokio::test(start_paused = true)]
async fn a_link_over_which_a_device_answers_is_left_open_whatever_the_answer_is() {
    let (bench, _device) = Bench::with_device().await;
    let mut updates = bench.watch(&READ);
    bench.settle().await;
    samples(&mut updates).await;
    let _other = bench.start_device(INSTANCE + 1).await;
    bench.pass(600 * SECOND).await;
    assert_eq!(bench.device().state, DeviceState::Replaced);
    assert_eq!(bench.read.health().reopened, 0);
}

#[tokio::test(start_paused = true)]
async fn no_other_call_is_cut_off_when_the_link_is_opened_again() {
    let limits = Limits {
        longest_probe_wait: POLL,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    let _updates = bench.watch(&READ);
    device.stop_answering();
    // Something is under way at every moment. It waits for the device until its timeout and never
    // meets a closed link.
    let looks = |cause| {
        let read = &bench.read;
        async move {
            loop {
                let inventory = read.inventory(device_id(), cause).await;
                assert_eq!(inventory, Err(CallError::NoAnswer));
                let scope = ScanScope::BacnetInstances(INSTANCE..=INSTANCE);
                assert_eq!(read.scan(scope, cause).await, Ok(vec![]));
            }
        }
    };
    tokio::select! {
        () = looks(person()) => {}
        () = looks(Cause::CommandAuthority) => {}
        () = bench.pass(300 * SECOND) => {}
    }
    let reopened = bench.read.health().reopened;
    assert!(reopened > 10, "{reopened}");
}
