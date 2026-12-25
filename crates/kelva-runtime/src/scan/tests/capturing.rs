//! What a stop captures of the instances, that no thread waits for whoever stores it, and the look at the clock before it.

use std::cell::Cell;
use std::sync::Mutex;

use kelva_base::clock::MonotonicTime;

use super::losses::{add_told, told_instance};
use super::*;
use crate::binding::BoundRule;
use crate::offset::Offset;
use crate::snapshot::InstanceName;
use crate::snapshot::tests::start;
use crate::tests::faults::Place;
use crate::tests::made_up_rule::other_point;

/// What a stop is to capture into.
fn captures() -> Captures {
    Captures::of(start(7))
}

/// The number and the engine time of the last frame, from the only snapshot that is there now. The instance was started at
/// `began` with this rule. Every instance of these tests has the same equipment, whatever the thread takes it for.
fn last_frame(captures: &Captures, bound: &BoundRule, began: MonotonicTime) -> (u64, Duration) {
    let [snapshot] = <[_; 1]>::try_from(captures.all()).unwrap();
    let offset = Offset::due_at(began, bound.grid.period());
    let name = InstanceName::with(bound, equipment(1), offset);
    let found = snapshot.passes(&name, &start(8)).unwrap();
    (found.frame_number(), found.engine_time())
}

/// Stops the pool on another thread, and has each of its threads call `look`.
fn stop_and_look(
    pool: ScanPool,
    captures: &Captures,
    look: impl Fn() -> bool + Send + Sync + 'static,
) -> JoinHandle<Result<(), ScanThreadDied>> {
    let captures = captures.clone();
    thread::spawn(move || pool.stop_and_capture(&captures, look))
}

/// The same with a look that finds nothing.
fn stop_and_capture(pool: ScanPool, captures: &Captures) -> JoinHandle<Result<(), ScanThreadDied>> {
    stop_and_look(pool, captures, || true)
}

/// Looks at the clock as the node does: it compares it with the look before, which was now, and tells the losses.
fn looks_from_now_on(table: &Table) -> impl Fn() -> bool + Send + Sync + 'static {
    let (clock, losses) = (table.clock.clock(), table.losses.clone());
    let last = Mutex::new(table.now());
    move || {
        let mut last = last.lock().unwrap();
        let before = std::mem::replace(&mut *last, clock.now());
        losses.clock_stepped(before, *last);
        true
    }
}

/// The time of day goes on by so many seconds, and the boot clock does not.
fn set_by(table: &Table, seconds: i64) {
    let now = table.now().civil();
    let by = Duration::from_secs(seconds.unsigned_abs());
    { &table.clock }.set_civil(if seconds < 0 { now - by } else { now + by });
}

/// How far the time of day went on alone, and whether a state from before that is of any use. Two seconds are no loss.
const STEPS: [(i64, bool); 3] = [(10, false), (2, true), (-3600, true)];

/// The stop is asked for in the middle of the second frame.
#[test]
fn an_instance_is_captured_once_after_the_frame_that_runs_when_the_stop_is_asked_for() {
    let table = table();
    let began = table.now().monotonic();
    let mut pool = threads(1, &table);
    let (_, held) = add_held(&mut pool, &table, 1, false);
    held.let_go.send(()).unwrap();
    pass(&pool, &table, &[]);
    held.began.recv_timeout(PATIENCE).unwrap();
    let captures = captures();
    let stops = stop_and_capture(pool, &captures);
    drop(held);
    assert_eq!(stops.join().unwrap(), Ok(()));
    let last = last_frame(&captures, &table.bound(), began);
    assert_eq!(last, (1, PERIOD));
}

/// A frame of the same instance is due when the stop is asked for.
#[test]
fn no_frame_comes_after_the_capture_although_one_is_due() {
    let table = table();
    let began = table.now().monotonic();
    let mut pool = threads(1, &table);
    let (_, held) = add_held(&mut pool, &table, 1, false);
    held.let_go.send(()).unwrap();
    pass(&pool, &table, &[]);
    held.began.recv_timeout(PATIENCE).unwrap();
    table.clock.advance(PERIOD);
    table.take(HIGH, None);
    let told = Arc::clone(&pool.threads[0].requests.stops);
    let captures = captures();
    let stops = stop_and_capture(pool, &captures);
    wait_until(|| told.load(Ordering::Acquire));
    drop(held.let_go);
    assert_eq!(stops.join().unwrap(), Ok(()));
    assert_eq!(last_frame(&captures, &table.bound(), began), (1, PERIOD));
    assert!(
        held.began.try_recv().is_err(),
        "a frame came after the capture"
    );
}

#[test]
fn a_thread_that_died_costs_only_its_own_instances_their_state() {
    let table = table();
    let began = table.now().monotonic();
    let mut pool = threads(2, &table);
    let (_, held) = add_held(&mut pool, &table, 1, true);
    let (handle, frames) = add(&mut pool, &table, 2);
    assert_eq!(handle.thread(), 1);
    frames.recv_timeout(PATIENCE).unwrap();
    drop(held);
    wait_until(|| pool.has_ended());
    let captures = captures();
    assert_eq!(
        pool.stop_and_capture(&captures, || true),
        Err(ScanThreadDied)
    );
    let last = last_frame(&captures, &table.bound(), began);
    assert_eq!(last, (0, Duration::ZERO));
}

/// The thread comes to the instance first whose turn is last. The capture of that one panics, and the one of the third takes
/// long. The node may give the thread up then.
#[test]
fn what_was_captured_is_there_while_the_thread_is_still_at_the_next_one() {
    let table = table();
    table.take_of(other_point(), HIGH, None);
    let began = table.now().monotonic();
    let mut pool = threads(1, &table);
    let [hangs, second, panics] = [
        table.bound(),
        table.bound_to_the_other_point(),
        table.bound(),
    ];
    for (number, bound) in [&hangs, &second, &panics].into_iter().enumerate() {
        let (queue, frames) = frame_queue(some(1));
        let instance = Instance::start_due(bound.clone(), table.now());
        let handle = pool.add(equipment(number as u8), instance, queue);
        frames.recv_timeout(PATIENCE).unwrap();
        drop(handle.unwrap());
    }
    panics.program.faults.panic_at(&[Place::Capture]);
    let held = hangs.program.faults.stop_at(Place::Capture);
    let captures = captures();
    let stops = stop_and_capture(pool, &captures);
    held.wait();
    let first_frame = (0, Duration::ZERO);
    assert_eq!(last_frame(&captures, &second, began), first_frame);
    assert_eq!(panics.program.faults.panics_left(), 0);
    assert!(!stops.is_finished());

    drop(held);
    assert_eq!(stops.join().unwrap(), Ok(()));
    assert_eq!(last_frame(&captures, &hangs, began), first_frame);
}

/// The machine is paused, and then comes a frame, which shows nothing of that. The stop comes before anybody looks.
#[test]
fn time_that_was_lost_before_the_last_frame_is_found_before_the_capture() {
    for (seconds, is_captured) in STEPS {
        let table = table();
        let mut pool = threads(1, &table);
        let look = looks_from_now_on(&table);
        let (_, frames) = add_told(&mut pool, &table, 1);
        for number in 0..2 {
            let frame = frames.recv_timeout(PATIENCE).unwrap();
            assert_eq!((frame.run.number, frame.number), (1, number), "{seconds}");
            if number == 0 {
                set_by(&table, seconds);
                pass(&pool, &table, &[0]);
            }
        }
        let captures = captures();
        assert_eq!(pool.stop_and_capture(&captures, look), Ok(()));
        assert_eq!(captures.all().len(), usize::from(is_captured), "{seconds}");
    }
}

/// Both threads are told to stop, and one of them is done. Then the machine is paused while the other is in its last frame.
#[test]
fn time_that_is_lost_after_the_stop_was_asked_for_costs_the_state_of_the_thread_that_still_runs() {
    for (seconds, is_captured) in STEPS {
        let table = table();
        let mut pool = threads(2, &table);
        let (sink, held) = holds(false);
        let is_held = pool.add(equipment(1), told_instance(&table), sink);
        let (is_done, frames) = add_told(&mut pool, &table, 2);
        assert_eq!([is_held.unwrap().thread(), is_done.thread()], [0, 1]);
        held.began.recv_timeout(PATIENCE).unwrap();
        frames.recv_timeout(PATIENCE).unwrap();
        let (captures, captured) = (captures(), Cell::new(0));
        let count = || captured.replace(captured.get() + captures.all().len());
        let stops = stop_and_look(pool, &captures, looks_from_now_on(&table));
        wait_until(|| count() == 1);
        set_by(&table, seconds);
        drop(held.let_go);
        assert_eq!(stops.join().unwrap(), Ok(()));
        count();
        assert_eq!(captured.get(), 1 + usize::from(is_captured), "{seconds}");
    }
}

/// Whether time was lost before their last frames, nobody knows.
#[test]
fn a_look_that_panics_or_cannot_be_made_costs_its_thread_the_captures_and_nobody_else() {
    let panics = || panic_any(DiesAgain);
    let ways: [fn() -> bool; 2] = [panics, || false];
    for goes_wrong in ways {
        let table = table();
        let began = table.now().monotonic();
        let mut pool = threads(2, &table);
        for number in [1, 2] {
            let (_, frames) = add(&mut pool, &table, number);
            frames.recv_timeout(PATIENCE).unwrap();
        }
        let captures = captures();
        let look = move || thread::current().name() != Some("kelva-scan-0") || goes_wrong();
        // Neither of them has died.
        assert_eq!(pool.stop_and_capture(&captures, look), Ok(()));
        let last = last_frame(&captures, &table.bound(), began);
        assert_eq!(last, (0, Duration::ZERO));
    }
}

/// The node gives such a thread up when its step is over.
#[test]
fn a_look_that_hangs_holds_up_its_own_thread_and_no_state_of_another() {
    let table = table();
    let began = table.now().monotonic();
    let mut pool = threads(2, &table);
    for number in [1, 2] {
        let (_, frames) = add(&mut pool, &table, number);
        frames.recv_timeout(PATIENCE).unwrap();
    }
    let (lets_go, held) = channel::<()>();
    let held = Mutex::new(held);
    let look = move || {
        if thread::current().name() == Some("kelva-scan-0") {
            let _ = held.lock().unwrap().recv();
        }
        true
    };
    let captures = captures();
    let captured = Mutex::new(Vec::new());
    let stops = stop_and_look(pool, &captures, look);
    wait_until(|| {
        let mut captured = captured.lock().unwrap();
        captured.extend(captures.all());
        !captured.is_empty()
    });
    // The other one would have its state there after a few of these.
    for _ in 0..1000 {
        assert!(!stops.is_finished() && captures.all().is_empty());
        thread::yield_now();
    }
    drop(lets_go);
    assert_eq!(stops.join().unwrap(), Ok(()));
    let last = last_frame(&captures, &table.bound(), began);
    assert_eq!(last, (0, Duration::ZERO));
}
