#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Barrier, mpsc};
use std::thread;
use std::time::{Instant, UNIX_EPOCH};

use proptest::collection::vec;
use proptest::prelude::*;

use super::*;
use crate::cases::{Failure, UnderTest, after, at_once, run};
use crate::id::PointId;

const SECOND: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(3600);
const WEEK: Duration = Duration::from_secs(7 * 24 * 3600);

/// An ordinary date for a clock to start at.
fn ordinary_date() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// A simulated clock at an ordinary date, and the clock a service would get from it.
fn simulated() -> (SimulatedClock, Clock) {
    let simulated = SimulatedClock::starting_at(ordinary_date());
    let clock = simulated.clock();
    (simulated, clock)
}

/// How far each time moved from one moment to a later one.
fn moved(from: Moment, to: Moment) -> (Duration, Duration) {
    (
        to.monotonic()
            .checked_duration_since(from.monotonic())
            .unwrap(),
        to.civil().duration_since(from.civil()).unwrap(),
    )
}

// A service on the clock.

/// A service as the node's are: it takes its clock when built, says when it is next due, and runs
/// one frame when asked. Frame `k` is due at the start plus `k` periods, and a missed frame is
/// skipped.
struct Frames {
    clock: Clock,
    start: MonotonicTime,
    period: Duration,
    next: u32,
}

impl Frames {
    fn new(clock: Clock, period: Duration) -> Self {
        let start = clock.now().monotonic();
        Self {
            clock,
            start,
            period,
            next: 1,
        }
    }

    fn next_due(&self) -> MonotonicTime {
        self.start.saturating_add(self.period * self.next)
    }

    /// The number of the frame that ran and its civil label, or `None` when none was due.
    fn run_due(&mut self) -> Option<(u32, SystemTime)> {
        let now = self.clock.now();
        let late = now.monotonic().checked_duration_since(self.next_due())?;
        let frame = self.next + (late.as_nanos() / self.period.as_nanos()) as u32;
        self.next = frame + 1;
        Some((frame, now.civil()))
    }
}

impl UnderTest for Frames {
    /// The period.
    type Stored = Duration;
    type Inputs = ();
    /// What [`Frames::run_due`] says of a frame, and how long after the start it ran.
    type Output = (u32, SystemTime, Duration);

    fn start(period: Duration, clock: Clock, _: BootId) -> Self {
        Self::new(clock, period)
    }

    fn stop(self) -> Duration {
        self.period
    }

    fn step(&mut self, (): &mut ()) -> Option<Self::Output> {
        let (frame, label) = self.run_due()?;
        let now = self.clock.now().monotonic();
        Some((frame, label, now.checked_duration_since(self.start)?))
    }
}

#[test]
fn a_service_runs_a_simulated_week_in_under_a_second_with_both_times_in_step() {
    let real = Instant::now();
    let (simulated, clock) = simulated();
    let start = clock.now();
    let period = Duration::from_secs(60);
    let mut service = Frames::new(clock.clone(), period);

    let mut frames = 0;
    while moved(start, clock.now()).0 < WEEK {
        // The caller does the waiting. Half the wait first: the service must not run early.
        let now = clock.now().monotonic();
        let wait = service.next_due().checked_duration_since(now).unwrap();
        simulated.advance(wait / 2);
        assert_eq!(service.run_due(), None);
        simulated.advance(wait - wait / 2);

        frames += 1;
        assert_eq!(
            service.run_due(),
            Some((frames, start.civil() + period * frames))
        );
        assert_eq!(
            moved(start, clock.now()),
            (period * frames, period * frames)
        );
    }

    assert_eq!(frames, 10_080);
    assert!(real.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_civil_jump_moves_labels_and_neither_ages_nor_frames() -> Result<(), Failure> {
    let right = ordinary_date();
    // Nothing is due because the clock was set, and the next frame comes when it would have.
    let rows = [
        // A correction.
        at_once().set_civil(right + 3 * SECOND).expect_nothing(),
        after(5 * SECOND).expect((1, right + 8 * SECOND, 5 * SECOND)),
        at_once().set_civil(right - 3 * SECOND).expect_nothing(),
        after(5 * SECOND).expect((2, right + 2 * SECOND, 10 * SECOND)),
        // An hour each way.
        at_once().set_civil(right + HOUR).expect_nothing(),
        after(5 * SECOND).expect((3, right + HOUR + 5 * SECOND, 15 * SECOND)),
        at_once().set_civil(right - HOUR).expect_nothing(),
        after(5 * SECOND).expect((4, right - HOUR + 5 * SECOND, 20 * SECOND)),
        // A board that lost its battery and woke in 1970 or before.
        at_once().set_civil(UNIX_EPOCH).expect_nothing(),
        after(5 * SECOND).expect((5, UNIX_EPOCH + 5 * SECOND, 25 * SECOND)),
        at_once().set_civil(UNIX_EPOCH - HOUR).expect_nothing(),
        after(5 * SECOND).expect((6, UNIX_EPOCH - HOUR + 5 * SECOND, 30 * SECOND)),
        at_once().set_civil(right).expect_nothing(),
        after(5 * SECOND).expect((7, right + 5 * SECOND, 35 * SECOND)),
    ];
    run::<Frames>(right, 5 * SECOND, rows)
}

#[test]
fn an_id_takes_its_time_from_the_clock() {
    // The ULID specification's example time, `01ARYZ6S41`.
    let at = UNIX_EPOCH + Duration::from_millis(1_469_918_176_385);
    let clock = SimulatedClock::starting_at(at).clock();
    let id = PointId::mint(clock.now().civil(), [0; 10]).unwrap();
    assert_eq!(id.to_string(), "pt_01aryz6s410000000000000000");
}

// The simulated clock.

#[test]
fn a_simulated_clock_stands_still_until_it_is_stepped() {
    let (simulated, clock) = simulated();
    let start = clock.now();
    assert_eq!(clock.now(), start);
    simulated.advance(Duration::ZERO);
    assert_eq!(clock.now(), start);
    simulated.advance(Duration::from_nanos(1));
    let step = Duration::from_nanos(1);
    assert_eq!(moved(start, clock.now()), (step, step));
}

/// The example in the documentation of [`SimulatedClock`], which a doctest of this crate alone leaves out.
#[test]
fn a_step_moves_both_times_by_the_same_amount() {
    let simulated = SimulatedClock::starting_at(UNIX_EPOCH);
    let clock = simulated.clock();
    let before = clock.now();

    simulated.advance(Duration::from_secs(5));
    let after = clock.now();
    assert_eq!(
        after.monotonic().checked_duration_since(before.monotonic()),
        Some(Duration::from_secs(5))
    );
    assert_eq!(after.civil(), UNIX_EPOCH + Duration::from_secs(5));
}

#[test]
fn every_clock_made_from_one_simulated_clock_tells_one_time() {
    let (simulated, first) = simulated();
    let second = first.clone();
    simulated.clone().advance(HOUR);
    assert_eq!(first.now(), second.now());
    assert_eq!(first.now(), simulated.clock().now());
}

/// Says that it is done when it goes, also when that is because of a panic.
struct Done<'a>(&'a AtomicBool);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// The steps are counted and the readers go on until the last one is made. So a reader that the
/// machine holds up makes the test see less and never fail, and neither a clock that does not move
/// nor a step that panics can hang it.
#[test]
fn a_reader_never_sees_half_a_step() {
    const STEPS: u32 = 50_000;
    let (simulated, clock) = simulated();
    let start = clock.now();
    let together = Barrier::new(4);
    let is_done = AtomicBool::new(false);
    let read = || {
        together.wait();
        let mut last = start;
        loop {
            // Looked at before the reading, so that every reader reads once after the last step.
            let is_last = is_done.load(Ordering::Acquire);
            let now = clock.now();
            let (monotonic, civil) = moved(start, now);
            assert_eq!(monotonic, civil);
            assert!(now.monotonic() >= last.monotonic());
            last = now;
            if is_last {
                return last;
            }
        }
    };
    let last = thread::scope(|scope| {
        let readers = [scope.spawn(read), scope.spawn(read), scope.spawn(read)];
        let done = Done(&is_done);
        together.wait();
        for _ in 0..STEPS {
            simulated.advance(Duration::from_secs(1));
        }
        drop(done);
        readers.map(|reader| reader.join().unwrap())
    });
    let all = Duration::from_secs(STEPS.into());
    assert_eq!(last.map(|last| moved(start, last).0), [all; 3]);
}

#[test]
fn a_step_past_the_end_of_civil_time_moves_neither_time() {
    let (simulated, clock) = simulated();
    let start = clock.now();
    let stepping = simulated.clone();
    let panicked = thread::spawn(move || stepping.advance(Duration::MAX)).join();
    assert!(panicked.is_err());
    assert_eq!(clock.now(), start);

    simulated.advance(HOUR);
    assert_eq!(moved(start, clock.now()), (HOUR, HOUR));
}

#[test]
fn a_moment_before_another_lies_as_far_back_on_both_times_and_never_before_the_origin() {
    let (simulated, clock) = simulated();
    simulated.advance(HOUR);
    let now = clock.now();
    assert_eq!(now.before(Duration::ZERO), now);
    assert_eq!(moved(now.before(HOUR / 4), now), (HOUR / 4, HOUR / 4));
    let long_ago = now.before(2 * HOUR);
    assert_eq!(long_ago.monotonic().since_origin(), Duration::ZERO);
    assert_eq!(long_ago.civil(), now.civil() - 2 * HOUR);
    // No civil time is so old.
    let first = now.before(Duration::MAX);
    assert_eq!(first.monotonic().since_origin(), Duration::ZERO);
    assert_eq!(first.civil(), now.civil());
}

// The system clock.

/// The reading is handed around a ring of threads, so each one is taken after the one it is
/// compared with, on whatever core its thread runs.
#[test]
fn the_system_clock_never_goes_back_from_one_thread_to_the_next() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 2_000;
    let clock = Clock::system();
    let read_after = |earlier: MonotonicTime| {
        let now = clock.now().monotonic();
        assert!(now >= earlier, "{now:?} was read after {earlier:?}");
        now
    };
    thread::scope(|scope| {
        let (first, mut last) = mpsc::channel();
        for _ in 0..THREADS {
            let (send, receive) = mpsc::channel();
            let readings = std::mem::replace(&mut last, receive);
            scope.spawn(move || {
                for earlier in readings {
                    send.send(read_after(earlier)).unwrap();
                }
            });
        }
        let mut reading = clock.now().monotonic();
        for _ in 0..ROUNDS {
            first.send(reading).unwrap();
            reading = read_after(last.recv().unwrap());
        }
        drop(first);
    });
}

#[test]
fn the_system_clock_tells_the_present_and_runs_at_the_rate_of_real_time() {
    let clock = Clock::system();

    let before = SystemTime::now();
    let start = clock.now();
    assert!((before..=SystemTime::now()).contains(&start.civil()));

    let outer = Instant::now();
    let from = clock.now().monotonic();
    let inner = Instant::now();
    while inner.elapsed() < Duration::from_millis(2) {}
    let least = inner.elapsed();
    let passed = clock
        .now()
        .monotonic()
        .checked_duration_since(from)
        .unwrap();
    let most = outer.elapsed();
    assert!(
        (least..=most).contains(&passed),
        "{passed:?} passed, not {least:?} to {most:?}"
    );
}

// Monotonic arithmetic.

#[test]
fn an_age_with_its_operands_swapped_is_unknown_not_zero() {
    let (simulated, clock) = simulated();
    let received = clock.now().monotonic();
    simulated.advance(WEEK);
    let now = clock.now().monotonic();
    assert_eq!(now.checked_duration_since(received), Some(WEEK));
    assert_eq!(received.checked_duration_since(now), None);
}

#[test]
fn a_deadline_past_the_end_of_time_never_comes() {
    let now = Clock::system().now().monotonic();
    let never = now.saturating_add(Duration::MAX);
    assert!(never > now.saturating_add(WEEK * 52 * 1000));
    assert_eq!(never.saturating_add(Duration::MAX), never);
    assert!(never.checked_duration_since(now).is_some());
}

/// Steps from a nanosecond to a month, and settings of civil time from before 1970 on.
#[derive(Clone, Debug)]
enum Change {
    Advance(Duration),
    SetCivil(SystemTime),
}

fn any_change() -> impl Strategy<Value = Change> {
    prop_oneof![
        (0..2_600_000_u64, 0..1_000_000_000_u32)
            .prop_map(|(secs, nanos)| Change::Advance(Duration::new(secs, nanos))),
        (0..4_000_000_000_u64)
            .prop_map(|secs| Change::SetCivil(UNIX_EPOCH - WEEK + Duration::from_secs(secs))),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn only_steps_move_monotonic_time_and_civil_time_follows_them_from_where_it_was_set(
        changes in vec(any_change(), 0..50)
    ) {
        let (simulated, clock) = simulated();
        let start = clock.now();
        let (mut passed, mut civil) = (Duration::ZERO, start.civil());
        for change in changes {
            match change {
                Change::Advance(step) => {
                    simulated.advance(step);
                    passed += step;
                    civil += step;
                }
                Change::SetCivil(to) => {
                    simulated.set_civil(to);
                    civil = to;
                }
            }
            let now = clock.now();
            prop_assert_eq!(
                now.monotonic().checked_duration_since(start.monotonic()),
                Some(passed)
            );
            prop_assert_eq!(now.civil(), civil);
        }
    }

    #[test]
    fn a_duration_is_defined_from_the_earlier_instant_to_the_later_one_only(
        a in any::<Duration>(),
        b in any::<Duration>(),
    ) {
        let origin = MonotonicTime(Duration::ZERO);
        let (at_a, at_b) = (origin.saturating_add(a), origin.saturating_add(b));
        prop_assert_eq!(at_a.cmp(&at_b), a.cmp(&b));
        prop_assert_eq!(at_a.checked_duration_since(at_b), a.checked_sub(b));
        prop_assert_eq!(at_b.checked_duration_since(at_a), b.checked_sub(a));
    }

    #[test]
    fn an_instant_that_was_stored_is_the_same_one_in_the_same_run_of_the_clock(a in any::<Duration>()) {
        let at = MonotonicTime(Duration::ZERO).saturating_add(a);
        prop_assert_eq!(at.since_origin(), a);
        prop_assert_eq!(MonotonicTime::from_origin(at.since_origin()), at);
    }
}
