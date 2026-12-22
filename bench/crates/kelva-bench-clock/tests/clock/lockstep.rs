//! The node's clock and Tokio's move together, and only by a step.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use kelva_bench_clock::LockstepClock;
use tokio::sync::mpsc::unbounded_channel;
use tokio::time::{Instant, advance, sleep};

const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(3600);

#[tokio::test(start_paused = true)]
async fn a_step_moves_what_the_node_reads_and_what_it_waits_by_together() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH + HOUR);
    let clock = lockstep.clock();
    let (began, monotonic) = (Instant::now(), clock.now().monotonic());

    // A part of the node that waits for five seconds, and then reads how long that was on both clocks.
    let read = clock.clone();
    let part = tokio::spawn(async move {
        sleep(5 * SECOND).await;
        (began.elapsed(), read.now())
    });
    // It begins to wait before the first step.
    tokio::task::yield_now().await;

    lockstep.step(5 * SECOND - Duration::from_millis(1)).await;
    assert!(!part.is_finished());
    lockstep.step(Duration::from_millis(1)).await;
    let (waited, woke) = part.await.unwrap();
    assert_eq!(waited, 5 * SECOND);
    let passed = woke.monotonic().checked_duration_since(monotonic);
    assert_eq!(passed, Some(5 * SECOND));
    assert_eq!(woke.civil(), UNIX_EPOCH + HOUR + 5 * SECOND);
}

/// Without the hold, Tokio would go to the end of the sleep as soon as every task waits, and the node's clock would
/// stay where it is.
#[tokio::test(start_paused = true)]
async fn no_clock_moves_while_every_task_waits_and_nobody_steps() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    let (began, clock) = (Instant::now(), lockstep.clock());
    let sleeper = tokio::spawn(sleep(HOUR));

    // Another thread answers, so every task here waits each time.
    let (ask, asked) = mpsc::channel();
    let (answer, mut answers) = unbounded_channel();
    let other = thread::spawn(move || asked.iter().try_for_each(|()| answer.send(())));
    for _ in 0..1000 {
        ask.send(()).unwrap();
        answers.recv().await.unwrap();
    }
    drop(ask);
    other.join().unwrap().unwrap();

    assert_eq!(began.elapsed(), Duration::ZERO);
    assert_eq!(clock.now().civil(), UNIX_EPOCH);
    assert!(!sleeper.is_finished());
}

#[tokio::test(start_paused = true)]
async fn a_civil_time_that_is_set_moves_no_wait() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    let (began, before) = (Instant::now(), lockstep.clock().now());
    lockstep.set_civil(UNIX_EPOCH + HOUR);
    let after = lockstep.clock().now();
    assert_eq!(after.civil(), UNIX_EPOCH + HOUR);
    assert_eq!(after.monotonic(), before.monotonic());
    assert_eq!(began.elapsed(), Duration::ZERO);
    lockstep.step(SECOND).await;
    let civil = lockstep.clock().now().civil();
    assert_eq!(civil, UNIX_EPOCH + HOUR + SECOND);
}

#[tokio::test(start_paused = true)]
#[should_panic(expected = "have parted")]
async fn a_step_after_something_else_moved_the_clock_of_tokio_is_refused() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    lockstep.step(SECOND).await;
    advance(SECOND).await;
    lockstep.step(SECOND).await;
}

#[tokio::test]
#[should_panic(expected = "have parted")]
async fn a_step_beside_a_clock_that_was_never_paused_is_refused() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    lockstep.step(SECOND).await;
}
