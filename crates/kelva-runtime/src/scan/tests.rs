//! The threads themselves. Those that only have to run are on the system clock. In the others the clock is
//! simulated and stands still until every frame of its time has run, so nothing depends on how fast this
//! machine is.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Sender, TrySendError, channel};
use std::time::{Instant, UNIX_EPOCH};

use super::*;
use crate::frame::{Answer, Frame, NotEvaluated};
use crate::sink::{FrameQueue, FrameReceiver, frame_queue};
use crate::tests::made_up_rule::Table;

/// Long enough for a thread that does its work, however busy the machine is.
const PATIENCE: Duration = Duration::from_secs(30);

const PERIOD: Duration = Duration::from_secs(5);

const HIGH: f64 = 2.0;

fn some(count: usize) -> NonZeroUsize {
    NonZeroUsize::new(count).unwrap()
}

fn equipment(number: u8) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// A table with a value from now, for which the rule sees what it looks for.
fn table() -> Table {
    let table = Table::new();
    table.take(HIGH, None);
    table
}

/// Starts one thread with one instance on the system clock, on a point that was never read.
fn one_thread(sink: impl FrameSink + 'static) -> ScanPool {
    let table = Table::new();
    let clock = Clock::system();
    let mut pool = ScanPool::start(some(1), &table.latest, &clock).unwrap();
    let instance = Instance::start(table.bound(), clock.now());
    pool.add(equipment(1), instance, sink).unwrap();
    pool
}

/// Starts this many threads on the clock of `table`.
fn threads(count: usize, table: &Table) -> ScanPool {
    ScanPool::start(some(count), &table.latest, &table.clock.clock()).unwrap()
}

/// Adds an instance that starts now, and gives its frames too.
fn add(pool: &mut ScanPool, table: &Table, number: u8) -> (InstanceHandle, FrameReceiver) {
    let (queue, frames) = frame_queue(some(16));
    let instance = Instance::start(table.bound(), table.now());
    let handle = pool.add(equipment(number), instance, queue).unwrap();
    (handle, frames)
}

/// Lets a period pass for these threads. The test has every frame of theirs that was due, or one could still
/// run while the time passes, and would count as an overrun. They look at the clock at once then, and not at
/// the end of a wait of up to a second.
fn pass(pool: &ScanPool, table: &Table, threads: &[usize]) {
    // A thread reads the clock once more when it has delivered a frame, so the time stands until it has.
    answer(pool, threads);
    table.clock.advance(PERIOD);
    table.take(HIGH, None);
    answer(pool, threads);
}

/// Waits until each of these threads has looked at its requests.
fn answer(pool: &ScanPool, threads: &[usize]) {
    for thread in threads {
        let (to, answer) = sync_channel(1);
        let nothing = Request::GiveBack {
            number: u64::MAX,
            to,
        };
        pool.threads[*thread].requests.send(nothing).unwrap();
        assert!(answer.recv().is_err());
    }
}

/// What a sink says of a frame: the instance, the thread that it is on, and the frame.
type Told = (usize, String, Frame);

/// Tells of each frame where it ran.
struct Tells(usize, Sender<Told>);

impl FrameSink for Tells {
    fn deliver(&mut self, frame: Frame) {
        let name = thread::current().name().unwrap().to_owned();
        let _ = self.1.send((self.0, name, frame));
    }
}

/// Holds its thread up in each frame until the test lets go of it.
struct Holds {
    began: Sender<()>,
    until: Receiver<()>,
    /// Whether the thread dies then.
    dies: bool,
    /// Closed when this sink is gone.
    _queue: FrameQueue,
}

/// The test's end of a sink that holds its thread up.
struct Held {
    began: Receiver<()>,
    let_go: Sender<()>,
    queue: FrameReceiver,
}

fn holds(dies: bool) -> (Holds, Held) {
    let (has_begun, began) = channel();
    let (let_go, until) = channel();
    let (sending, queue) = frame_queue(some(1));
    let sink = Holds {
        began: has_begun,
        until,
        dies,
        _queue: sending,
    };
    let held = Held {
        began,
        let_go,
        queue,
    };
    (sink, held)
}

impl FrameSink for Holds {
    fn deliver(&mut self, _: Frame) {
        let _ = self.began.send(());
        let _ = self.until.recv();
        assert!(!self.dies, "this test lets the scan thread die");
    }
}

/// Adds an instance that starts now, and holds its thread up from its first frame on. The thread is in that
/// frame when this is back.
fn add_held(pool: &mut ScanPool, table: &Table, number: u8, dies: bool) -> (InstanceHandle, Held) {
    let (sink, held) = holds(dies);
    let instance = Instance::start(table.bound(), table.now());
    let handle = pool.add(equipment(number), instance, sink).unwrap();
    held.began.recv_timeout(PATIENCE).unwrap();
    (handle, held)
}

#[test]
fn a_thread_gives_its_first_frame_at_once_and_stops_without_waiting_for_the_next() {
    let (queue, frames) = frame_queue(some(4));
    let pool = one_thread(queue);
    let first = frames.recv_timeout(PATIENCE).unwrap();
    assert_eq!(first.number, 0);
    assert!(!pool.has_ended());
    assert_eq!(pool.stop(), Ok(()));
    assert_eq!(
        frames.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn whoever_keeps_the_threads_sees_that_the_records_of_an_instance_reach_nobody() {
    let (queue, frames) = frame_queue(some(4));
    let status = queue.status();
    let pool = one_thread(queue);
    frames.recv_timeout(PATIENCE).unwrap();
    assert!(!status.receiver_is_gone());
    drop(frames);
    assert!(status.receiver_is_gone());
    // The rule runs on all the same.
    assert!(!pool.has_ended());
    assert_eq!(pool.stop(), Ok(()));
    assert!(status.receiver_is_gone());
}

#[test]
fn the_threads_of_a_pool_that_is_dropped_end() {
    let (queue, frames) = frame_queue(some(4));
    drop(one_thread(queue));
    // The queue closes when the thread is gone, after the frame it may have run.
    while let Ok(frame) = frames.recv_timeout(PATIENCE) {
        assert_eq!(frame.run.number, 1);
    }
    assert_eq!(
        frames.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_thread_that_dies_closes_the_queue_of_each_of_its_instances_and_each_call_says_so() {
    let table = table();
    let mut pool = threads(2, &table);
    let (asked_for, frames) = add(&mut pool, &table, 1);
    let (elsewhere, others) = add(&mut pool, &table, 2);
    let (still_there, more_frames) = add(&mut pool, &table, 1);
    let (dying, held) = add_held(&mut pool, &table, 1, true);
    let on = [&asked_for, &elsewhere, &still_there, &dying].map(InstanceHandle::thread);
    assert_eq!(on, [0, 1, 0, 0]);

    // The thread is in the frame in which it dies, so it never sees this request.
    let returning = asked_for.take_back().unwrap();
    drop(held.let_go);
    for queue in [frames, more_frames] {
        assert_eq!(queue.recv_timeout(PATIENCE).unwrap().number, 0);
        let closed = queue.recv_timeout(PATIENCE);
        assert_eq!(closed, Err(RecvTimeoutError::Disconnected));
    }
    let closed = held.queue.recv_timeout(PATIENCE);
    assert_eq!(closed, Err(RecvTimeoutError::Disconnected));
    assert_eq!(returning.wait().err(), Some(NotReturned));
    // The queues close a moment before the thread is gone.
    let end = Instant::now() + PATIENCE;
    while !pool.has_ended() {
        assert!(Instant::now() < end, "nobody can see that a thread died");
        thread::yield_now();
    }
    assert_eq!(still_there.take_back().err(), Some(NotReturned));
    let (queue, frames) = frame_queue(some(1));
    let instance = Instance::start(table.bound(), table.now());
    let added = pool.add(equipment(1), instance, queue);
    // Nothing of the equipment runs any more, and the dead thread has the fewest frames.
    assert_eq!(added.err(), Some(ScanThreadDied));
    assert_eq!(frames.try_recv(), Err(TryRecvError::Disconnected));

    // The other thread knows nothing of it.
    assert_eq!(others.recv_timeout(PATIENCE).unwrap().number, 0);
    pass(&pool, &table, &[1]);
    assert_eq!(others.recv_timeout(PATIENCE).unwrap().number, 1);
    assert_eq!(pool.stop(), Err(ScanThreadDied));
}

#[test]
fn a_stop_finishes_the_frame_that_runs_and_gives_back_what_was_asked_for() {
    let table = table();
    let mut pool = threads(1, &table);
    let (first, _frames) = add(&mut pool, &table, 1);
    let (second, _more_frames) = add(&mut pool, &table, 1);
    let (_, held) = add_held(&mut pool, &table, 1, false);
    let returning = first.take_back().unwrap();
    let stopping = thread::spawn(move || pool.stop());
    drop(held.let_go);
    assert_eq!(stopping.join().unwrap(), Ok(()));
    assert_eq!(returning.wait().unwrap().next_due(), {
        let started = table.now().monotonic();
        started.saturating_add(PERIOD)
    });
    assert_eq!(second.take_back().err(), Some(NotReturned));
}

#[test]
fn as_many_requests_wait_for_a_thread_as_there_is_room_for_and_no_more() {
    let table = table();
    let mut pool = threads(1, &table);
    let (_, held) = add_held(&mut pool, &table, 1, false);
    let waiting: Vec<_> = (0..REQUESTS).map(|_| add(&mut pool, &table, 1).1).collect();
    let (to, _) = sync_channel(1);
    let one_more = pool.threads[0]
        .requests
        .try_send(Request::GiveBack { number: 0, to });
    assert!(matches!(one_more, Err(TrySendError::Full(_))));
    drop(held.let_go);
    for frames in waiting {
        assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, 0);
    }
    assert_eq!(pool.stop(), Ok(()));
}

#[test]
fn two_hundred_instances_run_on_four_threads_and_each_equipment_on_one_of_them() {
    let table = table();
    let mut pool = threads(4, &table);
    let (told, frames) = channel();
    let periods = [1, 5, 10, 60, 300];
    let rules = periods.map(|seconds| table.bound_at(seconds));
    // Rule by rule, so the instances of one equipment are not added one after another.
    let mut placed = Vec::new();
    for rule in &rules {
        for number in 0..40 {
            let instance = Instance::start(rule.clone(), table.now());
            let sink = Tells(placed.len(), told.clone());
            let handle = pool.add(equipment(number), instance, sink).unwrap();
            placed.push((number, handle.thread()));
        }
    }

    // The clock stands still, so each has the one frame that is due.
    let mut ran = BTreeMap::new();
    for _ in 0..200 {
        let (instance, thread, frame) = frames.recv_timeout(PATIENCE).unwrap();
        assert_eq!((frame.number, frame.late_by()), (0, Duration::ZERO));
        assert_eq!(ran.insert(instance, thread), None);
    }
    let mut threads_of = BTreeMap::<u8, BTreeSet<&String>>::new();
    for (instance, thread) in &ran {
        let (number, expected) = placed[*instance];
        assert_eq!(*thread, format!("kelva-scan-{expected}"));
        threads_of.entry(number).or_default().insert(thread);
    }
    assert!(threads_of.values().all(|threads| threads.len() == 1));

    // Frames in five minutes. No thread has more than another by as much as one equipment.
    let mut loads = [0; 4];
    for (instance, (_, thread)) in placed.iter().enumerate() {
        loads[*thread] += 300 / periods[instance / 40];
    }
    let of_one_equipment = periods.iter().map(|seconds| 300 / seconds).sum::<u64>();
    let most = loads.iter().max().unwrap();
    let fewest = loads.iter().min().unwrap();
    assert!(most - fewest <= of_one_equipment, "{loads:?}");
    assert_eq!(pool.stop(), Ok(()));
}

#[test]
fn an_instance_that_hangs_changes_no_frame_on_the_other_threads() {
    let table = table();
    let mut pool = threads(4, &table);
    let (_, held) = add_held(&mut pool, &table, 0, false);
    let (told, frames) = channel();
    let mut on = Vec::new();
    for number in 1..8 {
        let instance = Instance::start(table.bound(), table.now());
        let sink = Tells(on.len(), told.clone());
        let handle = pool.add(equipment(number), instance, sink).unwrap();
        on.push(handle.thread());
    }
    assert_eq!(on, [1, 2, 3, 0, 1, 2, 3]);

    for number in 0..4 {
        for _ in 0..6 {
            let (instance, _, frame) = frames.recv_timeout(PATIENCE).unwrap();
            assert_ne!(on[instance], 0);
            assert_eq!((frame.number, frame.skipped), (number, 0));
            assert!(frame.late_by().is_zero());
        }
        if number < 3 {
            pass(&pool, &table, &[1, 2, 3]);
        }
    }
    assert!(frames.try_recv().is_err());

    // The neighbour of the one that hung was started 15 s ago, and gets its first frame now.
    drop(held.let_go);
    let (instance, _, frame) = frames.recv_timeout(PATIENCE).unwrap();
    assert_eq!((on[instance], frame.skipped), (0, 3));
    let meters: Vec<_> = pool.meters().cloned().collect();
    assert_eq!(pool.stop(), Ok(()));
    // Its own frame and the one of the neighbour.
    let overruns: Vec<_> = meters.iter().map(ThreadMeter::overruns).collect();
    assert_eq!(overruns, [2, 0, 0, 0]);
}

/// The rule finds what it looks for from the start, and says so after 15 s. An instance that began anew
/// would say so later.
#[test]
fn an_instance_that_is_taken_back_goes_on_elsewhere_with_its_state_and_its_grid() {
    let table = table();
    let mut pool = threads(2, &table);
    let next = |frames: &FrameReceiver| {
        let frame = frames.recv_timeout(PATIENCE).unwrap();
        (
            (frame.run.number, frame.number, frame.skipped),
            frame.answer,
        )
    };
    let restarted = Answer::NotEvaluated(NotEvaluated::Restarted);
    let (handle, frames) = add(&mut pool, &table, 1);
    let (stays, others) = add(&mut pool, &table, 2);
    assert_eq!((handle.thread(), stays.thread()), (0, 1));
    for number in 0..2 {
        assert_eq!(next(&frames), ((1, number, 0), restarted.clone()));
        assert_eq!(next(&others), ((1, number, 0), restarted.clone()));
        if number == 0 {
            pass(&pool, &table, &[0, 1]);
        }
    }

    let returning = handle.take_back().unwrap();
    // Nobody fetches it yet, and its thread goes on with what it gets now.
    let (heavy, more_frames) = add(&mut pool, &table, 3);
    assert_eq!((heavy.thread(), next(&more_frames).0), (0, (1, 0, 0)));
    let instance = returning.wait().unwrap();
    // Every frame of it is delivered, and its place is free: another one goes there first.
    assert_eq!(frames.try_recv(), Err(TryRecvError::Disconnected));
    let (_, even_more) = add(&mut pool, &table, 3);
    assert_eq!(next(&even_more).0, (1, 0, 0));
    let (queue, frames) = frame_queue(some(16));
    let handle = pool.add(equipment(1), instance, queue).unwrap();
    assert_eq!(handle.thread(), 1);
    for (number, answer) in [(2, restarted), (3, Answer::Fault)] {
        pass(&pool, &table, &[0, 1]);
        assert_eq!(next(&frames), ((1, number, 0), answer.clone()));
        assert_eq!(next(&others), ((1, number, 0), answer));
        for frames in [&more_frames, &even_more] {
            assert_eq!(next(frames).0, (1, number - 1, 0));
        }
    }
    answer(&pool, &[0, 1]);
    let overruns: u64 = pool.meters().map(ThreadMeter::overruns).sum();
    assert_eq!((overruns, pool.stop()), (0, Ok(())));
}
