//! Scan threads and a loader beside them: neither waits for the other, whatever the other does.

use super::*;
use crate::frame::{NotRunning, Parked};
use crate::loader::{Loader, OrderBook};
use crate::tests::faults::{Faults, Place};
use crate::tests::made_up_rule::{another_revision, binding};

/// Adds an instance that starts now and has ordered its engine in `book`. Gives what makes its program fail too.
fn add_without_engine(
    pool: &mut ScanPool,
    table: &Table,
    book: &OrderBook,
    number: u8,
) -> (InstanceHandle, FrameReceiver, Arc<Faults>) {
    let (queue, frames) = frame_queue(some(16));
    let rule = table.bound();
    let faults = Arc::clone(&rule.program.faults);
    let instance = Instance::start_due_in(book, rule, table.now());
    let handle = pool.add(equipment(number), instance, queue).unwrap();
    (handle, frames, faults)
}

fn next(frames: &FrameReceiver) -> Frame {
    frames.recv_timeout(PATIENCE).unwrap()
}

/// The loader hangs in the first program. The rule with its engine runs on, and the others say that they are loading.
#[test]
fn a_scan_thread_waits_for_no_loader_and_a_stop_of_it_neither() {
    let table = table();
    let mut pool = threads(1, &table);
    let book = OrderBook::default();
    let (runs, frames) = add(&mut pool, &table, 1);
    let rule = table.bound();
    let hangs = rule.program.faults.hang();
    let instance = Instance::start_due_in(&book, rule, table.now());
    let (queue, hanging) = frame_queue(some(16));
    let hanging_handle = pool.add(equipment(1), instance, queue).unwrap();
    let loader = Loader::start(&book, Heartbeat::default()).unwrap();
    hangs.until_it_hangs();
    let (waits_handle, waits, _) = add_without_engine(&mut pool, &table, &book, 1);
    for number in 0..5 {
        assert_eq!(next(&frames).number, number);
        for frames in [&hanging, &waits] {
            assert_eq!(
                InstanceState::after(&next(frames).answer),
                InstanceState::Loading
            );
        }
        pass(&pool, &table, &[0]);
    }
    assert_eq!(runs.state(), InstanceState::Running);
    assert_eq!(hanging_handle.state(), InstanceState::Loading);

    // The loader makes an engine, one order waits, and the stop is done all the same.
    assert_eq!(pool.stop(), Ok(()));
    for handle in [runs, hanging_handle, waits_handle] {
        assert_eq!(handle.state(), InstanceState::Retired);
    }
    drop(hangs);
    assert_eq!(loader.stop(), Ok(()));
}

/// The thread has stopped before the instance could look for its engine. Its drop panics, and nobody dies of it.
#[test]
fn an_engine_that_is_on_its_way_to_a_thread_that_stops_is_dropped_with_its_instance() {
    let table = table();
    let mut pool = threads(1, &table);
    let book = OrderBook::default();
    let (handle, frames, faults) = add_without_engine(&mut pool, &table, &book, 1);
    assert_eq!(next(&frames).number, 0);
    book.work_off();
    faults.panic_at(&[Place::Drop]);
    assert_eq!(pool.stop(), Ok(()));
    assert_eq!(
        (faults.panics_left(), handle.state()),
        (0, InstanceState::Retired)
    );

    // An order that was still open is not done for it.
    let mut pool = threads(1, &table);
    let (_, frames, faults) = add_without_engine(&mut pool, &table, &book, 1);
    assert_eq!(next(&frames).number, 0);
    assert_eq!(pool.stop(), Ok(()));
    faults.panic_at(&[Place::Make]);
    book.work_off();
    assert_eq!(faults.panics_left(), 1);
}

#[test]
fn an_instance_that_is_parked_stays_so_when_it_is_taken_back_and_added_again() {
    let table = table();
    let mut pool = threads(1, &table);
    let book = OrderBook::default();
    let (handle, frames, faults) = add_without_engine(&mut pool, &table, &book, 1);
    assert_eq!(next(&frames).number, 0);
    faults.refuse_engines(1);
    book.work_off();
    pass(&pool, &table, &[0]);
    let parked = next(&frames).answer;
    assert_eq!(InstanceState::after(&parked), InstanceState::Parked);

    let instance = handle.take_back().unwrap().wait().unwrap();
    assert_eq!(instance.state(), InstanceState::Parked);
    let (queue, frames) = frame_queue(some(16));
    let handle = pool.add(equipment(2), instance, queue).unwrap();
    book.work_off();
    for _ in 0..2 {
        pass(&pool, &table, &[0]);
        assert_eq!(next(&frames).answer, parked);
    }
    assert_eq!(handle.state(), InstanceState::Parked);
    assert_eq!(pool.stop(), Ok(()));
}

#[test]
fn an_instance_that_is_taken_back_keeps_its_order_and_finds_the_engine_when_it_is_added_again() {
    // Whether the engine is made while the instance is away, or once it is back.
    for is_made_away in [true, false] {
        let table = table();
        let mut pool = threads(2, &table);
        let book = OrderBook::default();
        let (handle, frames, _) = add_without_engine(&mut pool, &table, &book, 1);
        assert_eq!(next(&frames).number, 0);
        let instance = handle.take_back().unwrap().wait().unwrap();
        // It is away, and not gone.
        assert_eq!(instance.state(), InstanceState::Loading);
        if is_made_away {
            book.work_off();
        }
        let (queue, frames) = frame_queue(some(16));
        let handle = pool.add(equipment(2), instance, queue).unwrap();
        if !is_made_away {
            pass(&pool, &table, &[0, 1]);
            assert_eq!(
                InstanceState::after(&next(&frames).answer),
                InstanceState::Loading
            );
            book.work_off();
        }
        pass(&pool, &table, &[0, 1]);
        let first = next(&frames);
        assert_eq!(
            (first.number, first.outputs.len()),
            (0, 3),
            "{is_made_away}"
        );
        assert_eq!(handle.state(), InstanceState::Running);
        drop(handle.take_back().unwrap().wait().unwrap());
        assert_eq!(pool.stop(), Ok(()));
    }
}

/// Three rules of one bundle, each on a piece of equipment of its own, and one of another bundle share the thread. The
/// loader is given up in an engine of the first bundle, and no other one starts. One of the three has missed a frame then,
/// one panics later, and one goes on until it misses a frame as well.
#[test]
fn one_mark_keeps_a_program_that_hung_the_loader_off_the_thread_and_another_rule_there_loses_no_frame()
 {
    const PARKED: Answer = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(
        Parked::EngineBuildStalled,
    )));
    let table = table();
    let book = OrderBook::default();
    let mut missed = Instance::start_due_in(&book, table.bound(), table.now());
    book.work_off();
    let first = missed.step(|| table.reads(), &table.latest).unwrap();
    assert_eq!(first.outputs.len(), 3);
    table.clock.advance(PERIOD * 2);
    table.take(HIGH, None);

    let mut pool = threads(1, &table);
    let other = another_revision().bind([binding()], &table.latest).unwrap();
    let made_for_the_other = Arc::clone(&other.program.faults);
    let [of_panics, of_runs, of_other] = [table.bound(), table.bound(), other].map(|rule| {
        let faults = Arc::clone(&rule.program.faults);
        let instance = Instance::start_due_in(&book, rule, table.now());
        book.work_off();
        let (queue, frames) = frame_queue(some(16));
        pool.add(equipment(2), instance, queue).unwrap();
        assert_eq!(next(&frames).outputs.len(), 3);
        (frames, faults)
    });
    let at = table.bound();
    let hangs = at.program.faults.hang();
    let _waits = Instance::start_due_in(&book, at, table.now());
    let loader = Loader::start(&book, Heartbeat::default()).unwrap();
    hangs.until_it_hangs();
    book.end_turn();

    let (queue, frames) = frame_queue(some(16));
    pool.add(equipment(1), missed, queue).unwrap();
    let parked = next(&frames);
    assert_eq!((parked.answer, parked.skipped), (PARKED, 1));
    for number in 1..=5 {
        if number == 3 {
            of_panics.1.panic_at(&[Place::Frame]);
        }
        pass(&pool, &table, &[0]);
        let of_panics = next(&of_panics.0);
        assert_eq!(of_panics.answer == PARKED, number >= 3, "{number}");
        for (frames, _) in [&of_runs, &of_other] {
            let frame = next(frames);
            assert_eq!((frame.number, frame.outputs.len()), (number, 3));
        }
        assert_eq!(next(&frames).answer, PARKED);
    }

    // The thread makes the engine for the other one here, so the test would have seen one of the first bundle.
    table.clock.advance(PERIOD);
    pass(&pool, &table, &[0]);
    assert_eq!(next(&of_runs.0).answer, PARKED);
    assert_eq!(next(&of_other.0).outputs.len(), 3);
    let this = thread::current().name().unwrap().to_owned();
    for (_, faults) in [&of_panics, &of_runs] {
        assert_eq!(faults.makers(), [&*this]);
    }
    assert_eq!(made_for_the_other.makers(), [&*this, "kelva-scan-0"]);
    assert_eq!(pool.stop(), Ok(()));
    drop(hangs);
    assert_eq!(loader.stop(), Ok(()));
}
