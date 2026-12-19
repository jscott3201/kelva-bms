//! A device that answers, and never when it is asked for some of its objects.

use std::collections::BTreeSet;
use std::time::Duration;

use kelva_base::id::PointId;
use kelva_bench_device::SimulatedDevice;
use kelva_drivers::bacnet::Limits;
use kelva_drivers::contract::{
    Collected, DeviceState, Down, DownReason, NetworkState, Outcome, Reason, Update, Updates, Via,
};

use crate::support::{Bench, POLL, SECOND, input, inputs, point, samples, waiting};

/// The points with a sample that waits in the stream, and the down marks there.
async fn found(updates: &mut Updates) -> (BTreeSet<PointId>, Vec<Down>) {
    let (mut read, mut down) = (BTreeSet::new(), Vec::new());
    for update in waiting(updates).await {
        match update {
            Update::Sample(sample) => {
                read.insert(sample.point);
            }
            Update::Down(one) => down.push(one),
        }
    }
    (read, down)
}

/// The points from 1 to `last` without those of the `silent` inputs.
fn without(last: u8, silent: &[u8]) -> BTreeSet<PointId> {
    let others = (1..=last).filter(|number| !silent.contains(number));
    others.map(point).collect()
}

/// Lets `time` pass and fails if the device is offline on the way.
async fn pass_online(bench: &Bench, time: Duration) {
    let until = bench.now().monotonic().saturating_add(time);
    while bench.now().monotonic() < until {
        bench.pass(SECOND / 2).await;
        // The first call for a silent object ends before the device has said anything.
        let state = bench.device().state;
        assert!(
            matches!(state, DeviceState::NotAsked | DeviceState::Online),
            "{state:?}"
        );
    }
}

/// A device that loses every request for the `silent` ones of the inputs 1 to `last`.
async fn bench(last: u8, silent: &[u8]) -> (Bench, SimulatedDevice, Updates) {
    let (bench, device) = Bench::with_device().await;
    for &number in silent {
        device.ignore(input(number));
    }
    let updates = bench.read.watch(inputs(last)).unwrap();
    (bench, device, updates)
}

#[tokio::test(start_paused = true)]
async fn only_the_point_that_is_never_answered_goes_down_and_the_device_stays_online() {
    // In the last of two calls, in the only call, first in it, and several at once in two calls and
    // in three of four.
    for (last, silent) in [
        (20, &[17][..]),
        (40, &[15, 25, 35]),
        (10, &[4]),
        (10, &[1]),
        (20, &[3, 12, 13]),
        (2, &[2]),
    ] {
        let (bench, _device, mut updates) = bench(last, silent).await;
        pass_online(&bench, 90 * SECOND).await;
        let (read, down) = found(&mut updates).await;
        assert!(read.is_superset(&without(last, silent)), "{silent:?}");
        let named: BTreeSet<_> = down.iter().map(|down| down.point).collect();
        let expected: BTreeSet<_> = silent.iter().copied().map(point).collect();
        assert_eq!(named, expected, "{silent:?}");
        for down in down {
            assert!(down.is_alone);
            assert!(matches!(down.reason, DownReason::NoAnswer { missed } if missed >= 3));
            let state = bench.read.collection(down.point).unwrap();
            assert_eq!(state.collected, Collected::NotCollected(Reason::NoAnswer));
        }
        let device = bench.device();
        assert_eq!(device.points_down, silent.len());
        assert!(device.last_error.is_some());

        // From then on the others are read at their pace, and nobody hears of the silent ones again.
        let late = bench.read.health().late_polls;
        for _ in 0..24 {
            pass_online(&bench, POLL).await;
            let (read, down) = found(&mut updates).await;
            assert_eq!((read, down), (without(last, silent), vec![]), "{silent:?}");
        }
        assert_eq!(bench.read.health().late_polls, late);
        assert_eq!(bench.read.health().state, NetworkState::Up);
    }
}

#[tokio::test(start_paused = true)]
async fn a_point_that_is_down_alone_costs_one_request_in_each_longest_wait() {
    let (bench, _device, _updates) = bench(20, &[17]).await;
    bench.pass(300 * SECOND).await;
    let before = bench.read.health().usage.collection.requests;
    bench.pass(630 * SECOND).await;
    let requests = bench.read.health().usage.collection.requests - before;
    // Two for the others at each of 126 polls.
    assert!((252 + 9..=252 + 11).contains(&requests), "{requests}");
}

#[tokio::test(start_paused = true)]
async fn a_silent_point_that_answers_again_is_read_like_any_other() {
    let (bench, device, mut updates) = bench(20, &[17]).await;
    bench.pass(120 * SECOND).await;
    found(&mut updates).await;
    device.answer_truly();
    bench.pass(70 * SECOND).await;
    let (read, down) = found(&mut updates).await;
    assert_eq!((read, down), (without(20, &[]), vec![]));
    assert_eq!(bench.device().points_down, 0);
    let before = bench.exchanges().len();
    bench.pass(10 * POLL).await;
    assert_eq!(bench.exchanges().len() - before, 20);
}

#[tokio::test(start_paused = true)]
async fn a_loss_of_the_device_takes_the_silent_point_down_with_the_others_and_back_alone() {
    let (bench, device, mut updates) = bench(10, &[4]).await;
    bench.pass(120 * SECOND).await;
    found(&mut updates).await;
    device.stop_answering();
    bench.pass(30 * SECOND).await;
    let (_, down) = found(&mut updates).await;
    assert_eq!(down.len(), 10);
    assert!(down.iter().all(|one| !one.is_alone && one.at == down[0].at));

    device.resume_answering();
    bench.pass(90 * SECOND).await;
    let (read, down) = found(&mut updates).await;
    assert_eq!(read, without(10, &[4]));
    let [alone] = &down[..] else {
        panic!("{down:?}");
    };
    assert_eq!((alone.point, alone.is_alone), (point(4), true));
    assert_eq!(bench.device().state, DeviceState::Online);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_answers_for_no_point_at_all_counts_as_lost() {
    let (bench, device, mut updates) = bench(3, &[1, 2, 3]).await;
    bench.pass(60 * SECOND).await;
    let (read, down) = found(&mut updates).await;
    assert_eq!((read.len(), down.len()), (0, 3));
    assert!(down.iter().all(|down| !down.is_alone));
    assert_eq!(bench.device().state, DeviceState::Offline);

    // The answer for one of them is the proof that it is there.
    device.answer_truly();
    device.ignore(input(1));
    bench.pass(240 * SECOND).await;
    let (read, down) = found(&mut updates).await;
    assert_eq!(read, without(3, &[1]));
    assert_eq!((down.len(), down[0].is_alone), (1, true));
}

#[tokio::test(start_paused = true)]
async fn a_device_that_never_answers_a_large_request_is_asked_in_smaller_ones() {
    let (bench, device) = Bench::with_device().await;
    device.ignore_more_objects_than(5);
    let mut updates = bench.read.watch(inputs(20)).unwrap();
    pass_online(&bench, 120 * SECOND).await;
    let (read, down) = found(&mut updates).await;
    assert_eq!((read, down), (without(20, &[]), vec![]));

    let missed = bench.device().last_error.unwrap().at;
    for _ in 0..24 {
        pass_online(&bench, POLL).await;
        assert_eq!(samples(&mut updates).await.len(), 20);
    }
    assert_eq!(bench.device().last_error.unwrap().at, missed);
    assert_eq!(bench.read.health().state, NetworkState::Up);
}

#[tokio::test(start_paused = true)]
async fn a_point_watched_later_that_is_never_answered_leaves_the_others_alone() {
    let (bench, _device, mut updates) = bench(5, &[9]).await;
    bench.pass(2 * SECOND).await;
    let later = vec![crate::support::source(9, input(9))];
    let mut later = bench.read.watch(later).unwrap();
    pass_online(&bench, 60 * SECOND).await;
    let (read, down) = found(&mut updates).await;
    assert_eq!((read.len(), down.len()), (5, 0));
    let (read, down) = found(&mut later).await;
    assert_eq!((read.len(), down.len()), (0, 1));
    assert!(down[0].is_alone);
}

#[tokio::test(start_paused = true)]
async fn with_a_limit_of_one_miss_a_silent_point_still_ends_up_down_alone() {
    let limits = Limits {
        misses_before_offline: 1,
        ..Limits::default()
    };
    let (bench, device) = Bench::with_limits(limits).await;
    device.ignore(input(17));
    let mut updates = bench.read.watch(inputs(20)).unwrap();
    bench.pass(120 * SECOND).await;
    found(&mut updates).await;
    for _ in 0..24 {
        pass_online(&bench, POLL).await;
        let found = samples(&mut updates).await;
        assert_eq!(found.len(), 19);
        assert!(found.iter().all(|sample| sample.via == Via::Poll));
    }
}

#[tokio::test(start_paused = true)]
async fn a_silent_point_and_large_requests_that_are_never_answered_are_told_apart_once() {
    let (bench, device) = Bench::with_device().await;
    device.ignore(input(7));
    device.ignore_more_objects_than(5);
    let mut updates = bench.read.watch(inputs(20)).unwrap();
    bench.pass(300 * SECOND).await;
    found(&mut updates).await;
    let before = bench.exchanges().len();
    bench.pass(315 * SECOND).await;
    let records = bench.exchanges().split_off(before);
    let missed = records
        .iter()
        .filter(|one| one.outcome == Outcome::NoAnswer);
    // The silent point itself, about once a minute, and nothing else.
    let missed = missed.count();
    assert!((4..=6).contains(&missed), "{missed}");
    let (read, down) = found(&mut updates).await;
    assert_eq!((read, down), (without(20, &[7]), vec![]));
}
