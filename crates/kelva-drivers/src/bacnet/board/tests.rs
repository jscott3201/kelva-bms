//! The board by itself, for what no link can bring about at a chosen moment.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod copy;
mod order;
mod read_back;

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::id::{DeviceId, NetworkId};
use kelva_bench_device::InMemoryLink;

use super::*;
use crate::bacnet::connection::{Answer, Failed, MOST_POINTS, Why};
use crate::bacnet::settings::{DAY, DeviceSettings, Limits, NetworkSettings};
use crate::contract::{
    Cause, FailureKind, Operation, Outcome, PointAddress, Sample, StationAddress, Value, Via,
};

const SECOND: Duration = Duration::from_secs(1);

fn device() -> DeviceId {
    DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

pub(in crate::bacnet) fn board(clock: &SimulatedClock) -> Board {
    board_with(clock, Limits::default())
}

pub(in crate::bacnet) fn board_with(clock: &SimulatedClock, limits: Limits) -> Board {
    let settings = NetworkSettings {
        network: NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
        device: DeviceSettings {
            id: device(),
            instance: 1001,
            address: StationAddress::Mac(InMemoryLink::DEVICE_MAC.to_vec()),
        },
        limits,
    };
    Board::new(
        settings.check().unwrap(),
        clock.clock(),
        Heartbeat::default(),
    )
}

/// `count` analog inputs, as points of the same numbers.
fn inputs(count: u8) -> Vec<PointSource> {
    let input = |number: u8| PointSource {
        point: PointId::mint(UNIX_EPOCH, [number; 10]).unwrap(),
        device: device(),
        address: PointAddress::present_value(0, number.into()),
    };
    (1..=count).map(input).collect()
}

fn poll(board: &Board) -> Call<'_> {
    board.begin(Some(device()), Cause::Collection, Operation::Poll)
}

/// The end of `call` with nothing usable.
fn nothing(board: &Board, call: Call<'_>, why: Why) -> Failed {
    let (began, ended) = (call.began.place, board.mark());
    Failed {
        exchange: call.end(ended.at, why.outcome(), Vec::new()),
        began,
        ended,
        why,
        text: String::from("made up"),
    }
}

/// The end of `call` with a value for each of `targets`.
fn values(board: &Board, call: Call<'_>, targets: &[Target]) -> Answer {
    let (began, ended) = (call.began.place, board.mark());
    let sample = |target: &Target| Sample {
        point: target.point,
        value: Ok(Value::Boolean(true)),
        unit: Ok(None),
        flags: None,
        arrived: ended.at,
        device_time: None,
        via: Via::Poll,
    };
    Answer {
        exchange: call.end(ended.at, Outcome::Answered, Vec::new()),
        began,
        ended,
        samples: targets.iter().map(sample).collect(),
    }
}

/// A poll that began just now and ends with nothing usable.
fn failed(board: &Board, why: Why) -> Failed {
    nothing(board, poll(board), why)
}

/// A poll that began just now and was answered, without a sample.
pub(in crate::bacnet) fn answer(board: &Board) -> Answer {
    values(board, poll(board), &[])
}

#[test]
fn a_board_takes_memory_for_each_point_that_is_watched_and_for_each_exchange_that_is_kept() {
    let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
    // The queue before the log has its room from the start.
    let empty = board.memory();
    assert_eq!(empty, board.log.memory() as u64);
    let updates = board.watch(inputs(1)).unwrap();
    let one = board.memory() - empty;
    assert!(one > 0);
    let more = board.watch(inputs(9).split_off(1)).unwrap();
    assert_eq!(board.memory(), empty + 9 * one);
    answer(&board);
    assert_eq!(board.memory(), 9 * one + board.log.memory() as u64);
    assert!(board.log.memory() as u64 > empty);
    drop((updates, more));
    board.unwatch(&[inputs(1)[0].point]);
    assert_eq!(board.memory(), 8 * one + board.log.memory() as u64);
}

/// All watched points that are due.
fn due(board: &Board) -> Vec<Target> {
    let round = board.round(Which::All);
    [round.sound, round.doubtful].concat()
}

#[tokio::test]
async fn nothing_that_a_part_of_the_task_still_does_changes_a_board_that_was_stopped() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = board(&clock);
    board.starting();
    board.started();
    let mut updates = board.watch(inputs(2)).unwrap();
    let targets = board.round(Which::All).sound;
    assert_eq!(targets.len(), 2);
    let answer = answer(&board);
    let silent = failed(&board, Why::NoAnswer);
    let replaced = failed(&board, Why::WrongDevice { instance: Some(7) });
    let late = self::answer(&board);

    clock.advance(SECOND);
    board.stopped();
    let stopped = board.health();
    assert_eq!(stopped.state, NetworkState::Stopped);
    assert_eq!(stopped.devices[0].state, DeviceState::NotAsked);

    clock.advance(SECOND);
    let failure = Failure {
        at: board.clock.now(),
        kind: FailureKind::Link,
        text: String::new(),
    };
    board.failed(failure, SECOND);
    board.starting();
    board.started();
    board.reopened();
    assert!(!board.answered(answer, &targets));
    board.missed(&silent, &targets, Blame::Device);
    board.missed(&replaced, &targets, Blame::Device);
    assert!(!board.proven(late, targets[0], &silent, &targets));
    board.found_another(replaced.ended, Some(7));
    board.round_done(true);
    board.stopped();
    assert_eq!(board.health(), stopped);
    assert_eq!(board.watch(inputs(3)).unwrap_err(), WatchRefused::Stopped);
    for _ in 0..2 {
        let down = updates.next().await.unwrap();
        let Update::Down(Down { reason, .. }) = down else {
            panic!("{down:?}");
        };
        assert_eq!(reason, DownReason::DriverStopped);
    }
    assert_eq!(updates.next().await, None);
}

#[test]
fn a_device_that_left_large_calls_unanswered_is_tried_with_them_again_after_a_day() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = board(&clock);
    board.started();
    let _updates = board.watch(inputs(10)).unwrap();
    for missed in 0..3 {
        assert_eq!(board.most_points(), MOST_POINTS, "{missed}");
        let targets = due(&board);
        assert_eq!(targets.len(), 10);
        // Another call in the same round was answered.
        assert!(board.answered(answer(&board), &[]));
        let verdict = board.missed(&failed(&board, Why::NoAnswer), &targets, Blame::Points);
        assert_eq!(verdict, Verdict::Missed);
    }
    assert_eq!(board.most_points(), 5);
    clock.advance(DAY - SECOND);
    assert_eq!(board.most_points(), 5);
    clock.advance(SECOND);
    assert_eq!(board.most_points(), MOST_POINTS);
}

#[test]
fn the_last_silence_of_a_device_that_stops_says_nothing_of_the_size_of_its_calls() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let limits = Limits {
        misses_before_offline: 1,
        ..Limits::default()
    };
    for is_there in [false, true] {
        let board = board_with(&clock, limits);
        board.started();
        let _updates = board.watch(inputs(10)).unwrap();
        let targets = due(&board);
        assert!(board.answered(answer(&board), &[]));
        let silent = failed(&board, Why::NoAnswer);
        let verdict = board.missed(&silent, &targets, Blame::Points);
        assert_eq!(verdict, Verdict::Unproven);
        assert_eq!(board.most_points(), MOST_POINTS);
        let proof = board.proof().unwrap();
        if is_there {
            assert!(board.proven(answer(&board), proof, &silent, &targets));
            assert_eq!(board.most_points(), 5);
        } else {
            let silent = failed(&board, Why::NoAnswer);
            let verdict = board.missed(&silent, &[proof], Blame::Device);
            assert_eq!(verdict, Verdict::Lost);
            assert_eq!(board.lost(), Some(DownReason::NoAnswer { missed: 2 }));
            assert_eq!(board.most_points(), MOST_POINTS);
        }
    }
}

#[test]
fn a_device_is_not_silent_any_more_when_another_one_is_heard_at_its_address() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let limits = Limits {
        misses_before_offline: 1,
        ..Limits::default()
    };
    let board = board_with(&clock, limits);
    board.started();
    let _updates = board.watch(inputs(1)).unwrap();
    board.missed(&failed(&board, Why::NoAnswer), &due(&board), Blame::Device);
    assert!(board.is_silent());
    // So the link is not at fault, and no new one is wanted.
    board.found_another(board.mark(), Some(7));
    assert!(!board.is_silent());
    assert_eq!(board.lost(), Some(DownReason::Replaced));
}

#[test]
fn a_release_is_held_back_by_another_device_and_by_a_driver_that_stands_still_and_by_no_silence() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let limits = Limits {
        misses_before_offline: 1,
        ..Limits::default()
    };
    let board = board_with(&clock, limits);
    let device = board.settings.device;
    let stands_still = Err(WriteBlocked::NotRunning);
    assert_eq!(board.may_release(device, None), stands_still);
    board.started();
    assert_eq!(board.may_release(device, None), Ok(()));
    assert_eq!(board.may_write(device), Err(WriteBlocked::NotConfirmed));

    let updates = board.watch(inputs(1)).unwrap();
    board.missed(&failed(&board, Why::NoAnswer), &due(&board), Blame::Device);
    let blocked = board.may_write(device);
    assert!(matches!(blocked, Err(WriteBlocked::DeviceLost(_))));
    assert_eq!(board.may_release(device, None), Ok(()));

    let before = board.mark().place;
    board.found_another(board.mark(), Some(7));
    let after = board.mark().place;
    let is_another = Err(WriteBlocked::Replaced);
    for since in [None, Some(before), Some(after)] {
        assert_eq!(board.may_release(device, since), is_another);
    }
    // No regular read comes any more that could end this. So it counts what the release found itself.
    drop(updates);
    assert_eq!(board.may_release(device, None), Ok(()));
    assert_eq!(board.may_release(device, Some(after)), Ok(()));
    assert_eq!(board.may_release(device, Some(before)), is_another);

    board.stopped();
    assert_eq!(board.may_release(device, None), stands_still);
}

/// Whoever looks now and then sees the state at that moment, and by the count what came and went in between.
#[test]
fn each_change_of_a_state_is_counted_and_what_stays_as_it_was_is_not() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let limits = Limits {
        misses_before_offline: 1,
        ..Limits::default()
    };
    let board = board_with(&clock, limits);
    let changes = || {
        let health = board.health();
        (health.changes, health.devices[0].changes)
    };
    assert_eq!(changes(), (0, 0));
    board.starting();
    assert_eq!(changes(), (0, 0));
    board.started();
    assert_eq!(changes(), (1, 0));
    let _updates = board.watch(inputs(1)).unwrap();
    let answers = || {
        let targets = due(&board);
        board.answered(values(&board, poll(&board), &targets), &targets)
    };
    let misses = || {
        clock.advance(SECOND * 60);
        board.missed(&failed(&board, Why::NoAnswer), &due(&board), Blame::Device)
    };
    assert!(answers());
    assert_eq!(changes(), (1, 1));
    for lost in 1..=3 {
        misses();
        assert_eq!(changes(), (2 * lost, 2 * lost));
        misses();
        assert_eq!(changes(), (2 * lost, 2 * lost));
        assert!(answers());
        assert_eq!(changes(), (2 * lost + 1, 2 * lost + 1));
    }
}

#[test]
fn a_call_that_is_dropped_is_in_the_log_as_one_that_was_given_up() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = board(&clock);
    drop(board.begin(None, Cause::Collection, Operation::Scan));
    let records = board.log.page(None, 10).records;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].outcome, Outcome::Abandoned);
}
