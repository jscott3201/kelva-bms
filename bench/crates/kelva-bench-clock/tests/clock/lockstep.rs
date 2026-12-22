//! The node's clock and Tokio's move together, and only by a step.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use kelva_bench_clock::LockstepClock;
use tokio::sync::oneshot::channel;
use tokio::task::yield_now;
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
    yield_now().await;

    lockstep.step(5 * SECOND - Duration::from_millis(1)).await;
    assert!(!part.is_finished());
    lockstep.step(Duration::from_millis(1)).await;
    let (waited, woke) = part.await.unwrap();
    assert_eq!(waited, 5 * SECOND);
    let passed = woke.monotonic().checked_duration_since(monotonic);
    assert_eq!(passed, Some(5 * SECOND));
    assert_eq!(woke.civil(), UNIX_EPOCH + HOUR + 5 * SECOND);
}

#[tokio::test(start_paused = true)]
async fn a_wait_for_a_part_of_a_millisecond_ends_with_the_step_that_ends_it() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    let part = tokio::spawn(sleep(Duration::from_micros(1500)));
    yield_now().await;

    lockstep.step(Duration::from_millis(1)).await;
    yield_now().await;
    assert!(!part.is_finished());
    lockstep.step(Duration::from_millis(1)).await;
    yield_now().await;
    assert!(part.is_finished());
}

/// Tokio would leave a timer that is due asleep.
#[tokio::test(start_paused = true)]
async fn a_step_that_ends_between_two_milliseconds_is_refused_and_moves_no_clock() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    let (began, clock) = (Instant::now(), lockstep.clock());
    let lockstep = Arc::new(lockstep);
    for by in [Duration::from_nanos(1), Duration::from_micros(1500)] {
        let lockstep = Arc::clone(&lockstep);
        let refused = tokio::spawn(async move { lockstep.step(by).await }).await;
        let said = refused.unwrap_err().into_panic();
        let said = said.downcast::<String>().unwrap();
        assert!(said.contains("whole milliseconds"), "{said}");
    }
    assert_eq!(began.elapsed(), Duration::ZERO);
    assert_eq!(clock.now().civil(), UNIX_EPOCH);
}

#[tokio::test(start_paused = true)]
async fn no_task_finds_one_clock_moved_and_not_the_other() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    let clock = lockstep.clock();
    let (began, start) = (Instant::now(), clock.now().monotonic());
    // It runs whenever the step gives way, and ends when the two have parted.
    let watcher = tokio::spawn(async move {
        while clock.now().monotonic().checked_duration_since(start) == Some(began.elapsed()) {
            yield_now().await;
        }
    });
    for _ in 0..10 {
        lockstep.step(SECOND).await;
        yield_now().await;
    }
    assert!(!watcher.is_finished());
}

/// Without the hold, Tokio would go to the end of the sleep as soon as every task waits, and the node's clock would
/// stay where it is. A moment of real time shows that it does not, and a slow machine makes it only longer.
#[tokio::test(start_paused = true)]
async fn no_clock_moves_while_every_task_waits_and_nobody_steps() {
    let lockstep = LockstepClock::starting_at(UNIX_EPOCH);
    let (began, clock) = (Instant::now(), lockstep.clock());
    let sleeper = tokio::spawn(sleep(HOUR));

    let (wake, woken) = channel();
    let other = thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        wake.send(())
    });
    woken.await.unwrap();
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
    let began = Instant::now();
    while began.elapsed().is_zero() {}
    lockstep.step(SECOND).await;
}
