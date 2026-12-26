//! The copy of the health that the driver leaves for whoever may not wait for it.

use std::sync::mpsc::channel;
use std::thread;

use proptest::prelude::*;
use tokio::select;
use tokio::time::advance;

use super::*;

/// Lets time pass on both clocks, in steps that are shorter than anything here waits.
async fn pass(clock: &SimulatedClock, time: Duration) {
    let step = Duration::from_millis(50);
    for _ in 0..time.as_millis() / step.as_millis() {
        clock.advance(step);
        advance(step).await;
    }
}

/// The time between two copies, and a step of the clocks.
const A_TURN: Duration = Duration::from_millis(1050);

/// How old the copy is, by the clock of the driver.
fn age(board: &Board, clock: &SimulatedClock) -> Duration {
    let (now, at) = (clock.clock().now(), board.health_copy().at);
    let age = now.monotonic().checked_duration_since(at.monotonic());
    age.unwrap()
}

/// An order that hangs in the driver has the lock for good. Whoever wants the health itself waits for it.
#[test]
fn the_copy_is_read_while_an_order_has_the_lock_of_the_driver_for_good() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = Arc::new(board(&clock));
    board.starting();
    board.started();
    let before = board.health();

    let (tell, told) = channel();
    let hangs = board.state();
    for reads_the_copy in [true, false] {
        let (board, tell) = (Arc::clone(&board), tell.clone());
        thread::spawn(move || {
            let health = match reads_the_copy {
                true => board.health_copy().health.clone(),
                false => board.health(),
            };
            let _ = tell.send((reads_the_copy, health));
        });
    }
    let first = told.recv_timeout(20 * SECOND);
    assert_eq!(first, Ok((true, before.clone())));
    assert!(told.recv_timeout(SECOND / 5).is_err(), "nothing hangs");
    drop(hangs);
    assert_eq!(told.recv_timeout(20 * SECOND), Ok((false, before)));
}

/// Neither does the task of the driver wait, which stops the driver too. It leaves the next copy as soon as the lock is free
/// at its turn.
#[tokio::test(start_paused = true)]
async fn a_copy_is_as_old_as_a_turn_while_nothing_hangs_and_grows_older_while_somebody_has_the_lock() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = board(&clock);
    let ages = async {
        for _ in 0..100 {
            pass(&clock, SECOND / 20).await;
            assert!(age(&board, &clock) <= A_TURN, "{:?}", age(&board, &clock));
        }
        let hangs = board.state();
        pass(&clock, 10 * SECOND).await;
        assert!(age(&board, &clock) >= 9 * SECOND);
        drop(hangs);
        pass(&clock, A_TURN).await;
        assert!(age(&board, &clock) <= A_TURN);
    };
    select! {
        never = board.leave_copies() => match never {},
        () = ages => {}
    }
}

/// A panic of whoever had the lock leaves it poisoned, and all others go on with the state as it is.
#[tokio::test(start_paused = true)]
async fn copies_go_on_after_somebody_has_panicked_with_the_lock_in_his_hand() {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let board = Arc::new(board(&clock));
    let panics = Arc::clone(&board);
    let panicked = thread::spawn(move || {
        let _held = panics.state();
        panic!("a bug");
    });
    assert!(panicked.join().is_err() && board.state.is_poisoned());
    select! {
        never = board.leave_copies() => match never {},
        () = pass(&clock, 5 * SECOND) => {}
    }
    assert!(age(&board, &clock) <= A_TURN);
}

/// What becomes of the network at one time.
#[derive(Clone, Copy, Debug)]
enum Turn {
    Starting,
    Started,
    Failed,
    Stopped,
}

proptest! {
    /// Nobody leaves copies in between here.
    #[test]
    fn a_change_of_the_network_is_in_the_copy_at_once_and_the_last_one_says_that_the_driver_was_stopped(
        turns in prop::collection::vec(
            prop::sample::select(vec![Turn::Starting, Turn::Started, Turn::Failed]),
            0..12,
        ),
    ) {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let board = board(&clock);
        prop_assert_eq!(&board.health_copy().health, &board.health());
        let _updates = board.watch(inputs(2)).unwrap();
        for turn in turns.into_iter().chain([Turn::Stopped, Turn::Starting, Turn::Failed]) {
            clock.advance(SECOND);
            let at = clock.clock().now();
            let (kind, text) = (FailureKind::Link, String::new());
            match turn {
                Turn::Starting => board.starting(),
                Turn::Started => board.started(),
                Turn::Failed => board.failed(Failure { at, kind, text }, SECOND),
                Turn::Stopped => board.stopped(),
            }
            prop_assert_eq!(&board.health_copy().health, &board.health(), "{:?}", turn);
        }
        prop_assert_eq!(board.health_copy().health.state, NetworkState::Stopped);
    }
}
