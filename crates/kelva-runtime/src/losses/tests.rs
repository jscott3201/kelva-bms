//! What is told and what an instance hears of it. What it does then is tested with the instance and with the threads.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::hint::spin_loop;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;

use super::*;

const HOUR: Duration = Duration::from_secs(3600);

/// Every loss that an instance hears of at one time.
type Heard = Vec<(Break, Option<usize>)>;

fn simulated() -> (SimulatedClock, Losses) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + HOUR);
    let losses = Losses::new(clock.clock());
    (clock, losses)
}

fn point(number: u8) -> PointId {
    PointId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The listener of an instance whose inputs read these points.
fn listener<const COUNT: usize>(losses: &Losses, points: [u8; COUNT]) -> Listener {
    Listener::new(losses, points.into_iter().map(point))
}

fn hears(listener: &mut Listener) -> Heard {
    let mut heard = Vec::new();
    listener.listen(|cause, input| heard.push((cause, input)));
    heard
}

/// Tells of an hour that the boot clock did not count.
fn step(clock: &SimulatedClock, losses: &Losses) {
    let before = clock.clock().now();
    clock.set_civil(before.civil() + HOUR);
    losses.clock_stepped(before, clock.clock().now());
}

#[test]
fn only_a_time_of_day_that_went_ahead_of_the_boot_clock_by_more_than_two_seconds_is_a_loss() {
    let a_moment = Duration::from_nanos(1000);
    let two = Duration::from_secs(2);
    let ahead = |by: Duration| move |civil: SystemTime| civil + by;
    let behind = |by: Duration| move |civil: SystemTime| civil - by;
    type Row = (Box<dyn Fn(SystemTime) -> SystemTime>, bool);
    for passed in [Duration::ZERO, Duration::from_secs(60)] {
        let rows: [Row; 7] = [
            (Box::new(ahead(Duration::ZERO)), false),
            (Box::new(ahead(two)), false),
            (Box::new(ahead(two + a_moment)), true),
            (Box::new(ahead(HOUR)), true),
            (Box::new(behind(a_moment)), false),
            (Box::new(behind(two + a_moment)), false),
            (Box::new(behind(HOUR)), false),
        ];
        for (number, (set, is_loss)) in rows.into_iter().enumerate() {
            let (clock, losses) = simulated();
            let mut instance = listener(&losses, [1]);
            let before = clock.clock().now();
            clock.advance(passed);
            clock.set_civil(set(clock.clock().now().civil()));
            losses.clock_stepped(before, clock.clock().now());
            let expected: &[_] = if is_loss {
                &[(Break::ClockStep, None)]
            } else {
                &[]
            };
            assert_eq!(hears(&mut instance), expected, "{number}, {passed:?}");
        }
    }
}

#[test]
fn two_readings_in_the_wrong_order_count_as_a_loss() {
    let (clock, losses) = simulated();
    let mut instance = listener(&losses, [1]);
    let earlier = clock.clock().now();
    clock.advance(Duration::from_secs(1));
    losses.clock_stepped(clock.clock().now(), earlier);
    assert_eq!(hears(&mut instance), [(Break::ClockStep, None)]);
}

#[test]
fn a_loss_is_heard_once_by_each_instance_that_it_concerns_and_by_no_other() {
    let (clock, losses) = simulated();
    let mut instances = [[1, 2], [2, 3], [4, 5]].map(|points| listener(&losses, points));
    let mut all_hear = || instances.each_mut().map(hears);
    let lapse = |input| (Break::LapsedSubscription, Some(input));
    let nothing: [Heard; 3] = Default::default();

    assert_eq!(all_hear(), nothing);
    losses.lapsed([point(2), point(6)]);
    assert_eq!(all_hear(), [vec![lapse(1)], vec![lapse(0)], vec![]]);
    assert_eq!(all_hear(), nothing);
    step(&clock, &losses);
    assert_eq!(all_hear(), [(); 3].map(|()| vec![(Break::ClockStep, None)]));
    assert_eq!(all_hear(), nothing);
    // The old lapse is no news.
    losses.lapsed([point(4)]);
    assert_eq!(all_hear(), [vec![], vec![], vec![lapse(0)]]);
    losses.lapsed([]);
    assert_eq!(all_hear(), nothing);
}

#[test]
fn whoever_did_not_listen_for_a_while_hears_all_that_was_told_and_each_kind_once() {
    let (clock, losses) = simulated();
    let mut instance = listener(&losses, [1, 2]);
    for _ in 0..3 {
        losses.lapsed([point(2)]);
        step(&clock, &losses);
        losses.lapsed([point(3)]);
    }
    let lapse = (Break::LapsedSubscription, Some(1));
    assert_eq!(hears(&mut instance), [lapse, (Break::ClockStep, None)]);
}

#[test]
fn each_input_knows_when_the_last_loss_that_concerns_it_was_told() {
    let (clock, losses) = simulated();
    let mut instance = listener(&losses, [1, 2]);
    let at = |seconds| Some(MonotonicTime::from_origin(Duration::from_secs(seconds)));
    let knows = |instance: &Listener| instance.lost_at().collect::<Vec<_>>();
    assert_eq!(knows(&instance), [None, None]);
    clock.advance(Duration::from_secs(1));
    losses.lapsed([point(1)]);
    hears(&mut instance);
    assert_eq!(knows(&instance), [at(1), None]);
    clock.advance(Duration::from_secs(1));
    step(&clock, &losses);
    hears(&mut instance);
    assert_eq!(knows(&instance), [at(2), at(2)]);
    clock.advance(Duration::from_secs(1));
    losses.lapsed([point(2)]);
    // Not before it has listened.
    assert_eq!(knows(&instance), [at(2), at(2)]);
    hears(&mut instance);
    assert_eq!(knows(&instance), [at(2), at(3)]);
}

#[test]
fn an_instance_that_starts_after_a_loss_lost_nothing_and_knows_when_it_was() {
    let (clock, losses) = simulated();
    step(&clock, &losses);
    clock.advance(Duration::from_secs(1));
    let mut instance = listener(&losses, [1]);
    assert_eq!(hears(&mut instance), []);
    let lost_at: Vec<_> = instance.lost_at().collect();
    assert_eq!(lost_at, [Some(MonotonicTime::from_origin(Duration::ZERO))]);
    assert!(!instance.step_since_frame);
}

/// Of a stored state, all of this start counts: a step that was told before the instance began, and one that it has heard.
#[test]
fn whoever_goes_on_from_before_the_start_may_have_lost_the_time_of_each_step_of_this_start() {
    let possible = |instance: &Listener| {
        let LostTime {
            confirmed,
            possible,
        } = instance.lost_time();
        assert_eq!(confirmed, Duration::ZERO);
        possible
    };
    let (clock, losses) = simulated();
    let mut before = listener(&losses, [1]);
    losses.lapsed([point(1)]);
    assert_eq!(possible(&before), Duration::ZERO);
    step(&clock, &losses);
    let after = listener(&losses, [1]);
    for _ in 0..2 {
        assert_eq!([&before, &after].map(possible), [LARGEST_STEP; 2]);
        hears(&mut before);
    }

    // The same for a step that nobody told of but the instance that found it.
    let (_, losses) = simulated();
    let [mut finds, other] = [1, 2].map(|number| listener(&losses, [number]));
    finds.tell_of_the_step();
    assert_eq!([&finds, &other].map(possible), [LARGEST_STEP; 2]);
}

#[test]
fn a_loss_is_heard_again_after_a_panic_in_the_middle_of_it() {
    let (clock, losses) = simulated();
    let mut instance = listener(&losses, [1]);
    losses.lapsed([point(1)]);
    step(&clock, &losses);
    let panicked = catch_unwind(AssertUnwindSafe(|| {
        instance.listen(|cause, _| assert_ne!(cause, Break::ClockStep));
    }));
    assert!(panicked.is_err());
    let lapse = (Break::LapsedSubscription, Some(0));
    assert_eq!(hears(&mut instance), [lapse, (Break::ClockStep, None)]);
}

/// Each of them tells of its own point many times, while the instance listens.
#[test]
fn of_the_losses_that_many_threads_tell_at_once_none_is_missed() {
    const EACH: usize = 200;
    let losses = Losses::new(Clock::system());
    let points = [1, 2, 3, 4];
    let mut instance = listener(&losses, points);
    thread::scope(|scope| {
        let tells = points.map(|number| {
            let losses = losses.clone();
            scope.spawn(move || (0..EACH).for_each(|_| losses.lapsed([point(number)])))
        });
        while !tells.iter().all(|it| it.is_finished()) {
            hears(&mut instance);
        }
        // Each tells once more, when nobody else does it for the same point.
        for number in points {
            let losses = losses.clone();
            scope.spawn(move || losses.lapsed([point(number)]));
        }
    });
    let lapse = |input| (Break::LapsedSubscription, Some(input));
    assert_eq!(hears(&mut instance), [0, 1, 2, 3].map(lapse));
    let told = lock(&losses.0.told).newest;
    assert_eq!(told, (points.len() * (EACH + 1)) as u64);
    assert_eq!(hears(&mut instance), []);
}

/// The one that comes to a round first goes on when it has seen the other one, and that takes a moment. So the other one
/// waits as well, for a little longer in each of a hundred rounds. In some of them the two come to the same place at once.
#[test]
fn of_two_instances_that_find_a_step_at_the_same_moment_only_one_tells_of_it() {
    let rounds: Vec<_> = (0..20_000)
        .map(|_| (simulated().1, AtomicUsize::new(0)))
        .collect();
    let finds = || {
        let numbers = (0..).zip(&rounds).map(|(round, (losses, here))| {
            if here.fetch_add(1, Ordering::Relaxed) == 0 {
                while here.load(Ordering::Relaxed) < 2 {
                    thread::yield_now();
                }
            } else {
                (0..round % 100).for_each(|_| spin_loop());
            }
            losses.found_by_an_instance()
        });
        numbers.collect::<Vec<_>>()
    };
    let (one, other) = thread::scope(|scope| {
        let one = scope.spawn(finds);
        (finds(), one.join().unwrap())
    });
    for told in one.into_iter().zip(other) {
        assert!(
            matches!(told, (Some(1), None) | (None, Some(1))),
            "{told:?}"
        );
    }
}

/// How long a test waits for what must not happen. In a test that fails it happens at once.
const A_WHILE: Duration = Duration::from_millis(100);

/// The first of them stands where it has its list and nobody could have heard of it yet. If the second started from the
/// same list, it would be done, and the first would then put a list without it in its place.
#[test]
fn of_two_who_tell_at_the_same_time_the_second_waits_for_the_first_and_both_are_heard() {
    for place in [Place::Write, Place::Clock, Place::Swap] {
        let losses = simulated().1;
        let mut instance = listener(&losses, [1, 2]);
        thread::scope(|scope| {
            let stopped = losses.faults().stop_at(place);
            scope.spawn(|| losses.lapsed([point(1)]));
            stopped.wait();
            let (is_done, done) = channel();
            let losses = &losses;
            scope.spawn(move || {
                losses.lapsed([point(2)]);
                let _ = is_done.send(());
            });
            assert!(done.recv_timeout(A_WHILE).is_err(), "{place:?}");
            drop(stopped);
            assert_eq!(done.recv(), Ok(()));
        });
        let lapse = |input| (Break::LapsedSubscription, Some(input));
        assert_eq!(hears(&mut instance), [0, 1].map(lapse), "{place:?}");
    }
}

/// However much was told, it is written down before the lock is taken, and read after it was given back.
#[test]
fn a_frame_can_look_for_losses_while_one_is_written_down_and_while_another_frame_hears_of_one() {
    let losses = simulated().1;
    let mut instance = listener(&losses, [1]);
    thread::scope(|scope| {
        let stopped = losses.faults().stop_at(Place::Write);
        scope.spawn(|| losses.lapsed([point(1)]));
        stopped.wait();
        assert!(losses.0.told.try_lock().is_ok());
        assert_eq!(hears(&mut instance), []);
        drop(stopped);
    });
    let mut others = Vec::new();
    instance.listen(|_, _| others.push(losses.0.told.try_lock().is_ok()));
    assert_eq!(others, [true]);
}

/// A subscription that lapses each minute for a year does not fill the memory.
#[test]
fn what_is_written_down_is_one_step_and_one_lapse_for_each_point() {
    let (clock, losses) = simulated();
    for number in 0..1000 {
        losses.lapsed([point(number as u8 % 3)]);
        step(&clock, &losses);
    }
    let told = Arc::clone(&lock(&losses.0.told));
    assert_eq!((told.lapses.len(), told.newest), (3, 2000));
}

#[test]
fn whoever_can_tell_of_a_loss_keeps_no_instance_and_can_go_to_any_thread() {
    fn goes_anywhere<T: Clone + Send + Sync + 'static>(_: &T) {}
    let (clock, losses) = simulated();
    goes_anywhere(&losses);
    let instance = listener(&losses, [1]);
    drop(instance);
    assert_eq!(Arc::strong_count(&losses.0), 1);
    // There is nobody to tell.
    step(&clock, &losses);
    losses.lapsed([point(1)]);
}

/// A lapse is told after the instance has listened, and before it finds the step.
#[test]
fn what_is_told_around_the_step_that_an_instance_found_is_heard_and_lets_no_older_reading_through()
{
    let (clock, losses) = simulated();
    let mut instance = listener(&losses, [1]);
    losses.lapsed([point(1)]);
    clock.advance(Duration::from_secs(1));
    let found = clock.clock().now().monotonic();
    instance.found_a_step(found);
    assert_eq!(hears(&mut instance), [(Break::LapsedSubscription, Some(0))]);
    assert_eq!(instance.lost_at().next(), Some(Some(found)));
    instance.tell_of_the_step();
    assert!(hears(&mut instance).is_empty() && !instance.step_since_frame);
    step(&clock, &losses);
    assert_eq!(hears(&mut instance), [(Break::ClockStep, None)]);
    assert!(instance.step_since_frame);
}
