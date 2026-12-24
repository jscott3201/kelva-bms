//! What a stop captures of the instances, and that no thread waits for whoever stores it.

use kelva_base::clock::MonotonicTime;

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

/// Stops the pool on another thread.
fn stop_and_capture(pool: ScanPool, captures: &Captures) -> JoinHandle<Result<(), ScanThreadDied>> {
    let captures = captures.clone();
    thread::spawn(move || pool.stop_and_capture(&captures))
}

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
    assert_eq!(pool.stop_and_capture(&captures), Err(ScanThreadDied));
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
