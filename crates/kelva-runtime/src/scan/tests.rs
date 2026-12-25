//! The threads themselves. Those that only have to run are on the system clock. In the others the clock is
//! simulated and stands still until every frame of its time has run, so nothing depends on how fast this
//! machine is.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod capturing;
mod loading;
mod losses;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::panic_any;
use std::sync::mpsc::{Sender, TrySendError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Instant, UNIX_EPOCH};

use kelva_base::supervision::Pulse;

use super::*;
use crate::frame::{Answer, Frame, NotEvaluated};
use crate::rule::Footprint;
use crate::sink::{FrameQueue, FrameReceiver, frame_queue};
use crate::tests::faults::DiesAgain;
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
    let trust = table.trust.trust();
    let pool = ScanPool::start(some(1), &table.latest, &clock, &trust, Heartbeat::default);
    let mut pool = pool.unwrap();
    let instance = Instance::start_due(table.bound(), clock.now());
    pool.add(equipment(1), instance, sink).unwrap();
    pool
}

/// Starts this many threads on the clock of `table`.
fn threads(count: usize, table: &Table) -> ScanPool {
    watched_threads(count, table).0
}

/// Adds an instance that starts now, and gives its frames too.
fn add(pool: &mut ScanPool, table: &Table, number: u8) -> (InstanceHandle, FrameReceiver) {
    let (queue, frames) = frame_queue(some(16));
    let instance = Instance::start_due(table.bound(), table.now());
    let handle = pool.add(equipment(number), instance, queue).unwrap();
    (handle, frames)
}

/// Lets a period pass for these threads. The test has every frame of theirs that was due, or one could be lost.
/// They look at the clock at once then, and not at the end of a wait of up to a second.
fn pass(pool: &ScanPool, table: &Table, threads: &[usize]) {
    table.clock.advance(PERIOD);
    table.take(HIGH, None);
    answer(pool, threads);
}

/// Waits until `it_is_so`, however busy the machine is.
fn wait_until(it_is_so: impl Fn() -> bool) {
    let end = Instant::now() + PATIENCE;
    while !it_is_so() {
        assert!(Instant::now() < end, "it never came to that");
        thread::yield_now();
    }
}

/// Stops the pool on another thread and looks at something as soon as that is done. A thread of the pool is held
/// in a frame meanwhile. This is back when each of them has been told, and sees that the stop still waits.
fn stop_elsewhere<Seen: Send + 'static>(
    pool: ScanPool,
    look: impl FnOnce() -> Seen + Send + 'static,
) -> JoinHandle<(Result<(), ScanThreadDied>, Seen)> {
    let threads = pool.threads.iter();
    let told: Vec<_> = threads.map(|it| Arc::clone(&it.requests.stops)).collect();
    let stopping = thread::spawn(move || (pool.stop(), look()));
    wait_until(|| told.iter().all(|it| it.load(Ordering::Acquire)));
    // One that does not wait would be done after a few of these. One that does never is.
    for _ in 0..1000 {
        assert!(!stopping.is_finished(), "the stop waits for no frame");
        thread::yield_now();
    }
    stopping
}

/// Waits until each of these threads has looked at its requests.
fn answer(pool: &ScanPool, threads: &[usize]) {
    for thread in threads {
        let (to, answer) = sync_channel(1);
        let nothing = Request::GiveBack {
            number: u64::MAX,
            to,
        };
        let requests = &pool.threads[*thread].requests.queue;
        requests.send(nothing).unwrap();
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

thread_local! {
    /// The standard library drops these when it is done with everything else of the thread, what a panic carried too.
    static LAST: RefCell<Vec<Sender<()>>> = const { RefCell::new(Vec::new()) };
}

/// Holds its thread up in each frame until the test lets go of it.
struct Holds {
    began: Sender<()>,
    until: Receiver<()>,
    /// Whether the thread dies then.
    dies: bool,
    /// The thread has it from its first frame on, until it is gone.
    last: Option<Sender<()>>,
    /// Closed when this sink is gone.
    _queue: FrameQueue,
}

/// The test's end of a sink that holds its thread up.
struct Held {
    began: Receiver<()>,
    let_go: Sender<()>,
    queue: FrameReceiver,
    /// Closed when nothing of the thread is left.
    is_gone: Receiver<()>,
}

fn holds(dies: bool) -> (Holds, Held) {
    let (has_begun, began) = channel();
    let (let_go, until) = channel();
    let (last, is_gone) = channel();
    let (sending, queue) = frame_queue(some(1));
    let sink = Holds {
        began: has_begun,
        until,
        dies,
        last: Some(last),
        _queue: sending,
    };
    let held = Held {
        began,
        let_go,
        queue,
        is_gone,
    };
    (sink, held)
}

impl FrameSink for Holds {
    fn deliver(&mut self, _: Frame) {
        LAST.with_borrow_mut(|last| last.extend(self.last.take()));
        let _ = self.began.send(());
        let _ = self.until.recv();
        if self.dies {
            panic_any(DiesAgain);
        }
    }
}

/// Adds an instance that starts now, and holds its thread up from its first frame on. The thread is in that
/// frame when this is back.
fn add_held(pool: &mut ScanPool, table: &Table, number: u8, dies: bool) -> (InstanceHandle, Held) {
    let (sink, held) = holds(dies);
    let instance = Instance::start_due(table.bound(), table.now());
    let handle = pool.add(equipment(number), instance, sink).unwrap();
    held.began.recv_timeout(PATIENCE).unwrap();
    (handle, held)
}

/// Waits until nothing is left of a thread that was [held](Held::is_gone).
fn until_it_is_gone(is_gone: &Receiver<()>) {
    let end = is_gone.recv_timeout(PATIENCE);
    assert_eq!(end, Err(RecvTimeoutError::Disconnected));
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

/// Starts this many threads on the clock of `table`, and gives what a supervisor sees of each.
fn watched_threads(count: usize, table: &Table) -> (ScanPool, Vec<Pulse>) {
    let mut pulses = Vec::new();
    let heartbeat = || {
        let heartbeat = Heartbeat::default();
        pulses.push(heartbeat.pulse());
        heartbeat
    };
    let (clock, trust) = (table.clock.clock(), table.trust.trust());
    let pool = ScanPool::start(some(count), &table.latest, &clock, &trust, heartbeat);
    (pool.unwrap(), pulses)
}

/// The clock stands, so the next frame of the one never comes due, as if its rule had a period of an hour. The other
/// has no instance.
#[test]
fn a_thread_without_a_frame_to_run_shows_each_second_that_it_goes_on() {
    let table = table();
    let (mut pool, mut pulses) = watched_threads(2, &table);
    let (handle, frames) = add(&mut pool, &table, 1);
    assert_eq!(handle.thread(), 0);
    assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, 0);
    let mut marks = [0, 0];
    let began = Instant::now();
    // The first of them may belong to the frame.
    while marks.iter().any(|marks| *marks < 3) {
        assert!(began.elapsed() < PATIENCE, "{marks:?}");
        thread::sleep(Duration::from_millis(5));
        for (marks, pulse) in marks.iter_mut().zip(&mut pulses) {
            *marks += u8::from(pulse.look(PERIOD).is_zero());
        }
    }
    assert_eq!(frames.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(pool.stop(), Ok(()));
}

/// As a node starts them: at one moment, one rule on two pieces of equipment.
#[test]
fn two_instances_of_a_period_on_one_thread_run_at_instants_of_their_own() {
    let table = table();
    let mut pool = threads(1, &table);
    let now = table.now();
    let mut added = [1, 2].map(|number| {
        let (queue, frames) = frame_queue(some(16));
        let instance = Instance::start_made(table.bound(), equipment(number), now);
        let due = instance.next_due();
        let handle = pool.add(equipment(number), instance, queue).unwrap();
        (due, frames, handle)
    });
    added.sort_by_key(|(due, ..)| *due);
    let [(first_due, first, _), (second_due, second, _)] = &added;
    assert!(now.monotonic() < *first_due && first_due < second_due);
    for number in 0..3 {
        for (due, runs, waits) in [(first_due, first, second), (second_due, second, first)] {
            let due = due.saturating_add(PERIOD * number);
            assert_eq!(runs.try_recv(), Err(TryRecvError::Empty));
            let wait = due.checked_duration_since(table.now().monotonic());
            table.clock.advance(wait.unwrap());
            table.take(HIGH, None);
            let frame = runs.recv_timeout(PATIENCE).unwrap();
            assert_eq!((frame.due, frame.number), (due, u64::from(number)));
            answer(&pool, &[0]);
            assert_eq!(waits.try_recv(), Err(TryRecvError::Empty));
        }
    }
    assert_eq!(pool.stop(), Ok(()));
}

#[test]
fn a_thread_that_hangs_in_a_frame_shows_while_the_other_one_works() {
    let table = table();
    let (mut pool, mut pulses) = watched_threads(2, &table);
    let (hanging, held) = add_held(&mut pool, &table, 1, false);
    let (working, frames) = add(&mut pool, &table, 2);
    assert_eq!([hanging.thread(), working.thread()], [0, 1]);
    assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, 0);
    for pulse in &mut pulses {
        pulse.look(PERIOD);
    }
    for number in 1..=3 {
        pass(&pool, &table, &[1]);
        assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, number);
        let silences = [0, 1].map(|thread: usize| pulses[thread].look(PERIOD));
        assert!(silences[0] >= PERIOD, "{silences:?}");
        assert_eq!(silences[1], Duration::ZERO);
    }
    drop(held.let_go);
    assert_eq!(pool.stop(), Ok(()));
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
    wait_until(|| pool.has_ended());
    assert_eq!(still_there.take_back().err(), Some(NotReturned));
    let (queue, frames) = frame_queue(some(1));
    let instance = Instance::start_due(table.bound(), table.now());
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

/// The thread goes on after a while, or dies of it.
#[test]
fn an_engine_counts_for_as_long_as_a_thread_that_was_given_up_in_its_frame_has_it() {
    for dies in [false, true] {
        let table = table();
        let mut pool = threads(1, &table);
        let bound = table.bound();
        let takes = Footprint::of(&bound.program, 0);
        let (sink, held) = holds(dies);
        let instance = Instance::start_due(bound, table.now());
        pool.add(equipment(1), instance, sink).unwrap();
        held.began.recv_timeout(PATIENCE).unwrap();
        // Whoever gives it up waits for nothing.
        drop(pool);
        assert_eq!(takes.held(), (1, 1));
        drop(held.let_go);
        until_it_is_gone(&held.is_gone);
        assert_eq!(takes.held(), (0, 0));
    }
}

/// Nobody joins a thread of a pool that is dropped. What it dies of panics once more when it is dropped, and whoever has
/// that then ends the process, unless the thread itself has let go of it.
#[test]
fn a_thread_that_dies_ends_no_process_whether_its_pool_is_dropped_before_or_after_that() {
    for is_dropped_before in [true, false] {
        let table = table();
        let mut pool = threads(1, &table);
        let (_, held) = add_held(&mut pool, &table, 1, true);
        if is_dropped_before {
            drop(pool);
            drop(held.let_go);
            until_it_is_gone(&held.is_gone);
        } else {
            drop(held.let_go);
            until_it_is_gone(&held.is_gone);
            drop(pool);
        }
    }
}

#[test]
fn a_stop_finishes_the_frame_that_runs_and_gives_back_what_was_asked_for() {
    let table = table();
    let mut pool = threads(1, &table);
    let (first, _frames) = add(&mut pool, &table, 1);
    let (second, _more_frames) = add(&mut pool, &table, 1);
    let (_, held) = add_held(&mut pool, &table, 1, false);
    let returning = first.take_back().unwrap();
    let stopping = stop_elsewhere(pool, || ());
    drop(held.let_go);
    assert_eq!(stopping.join().unwrap().0, Ok(()));
    assert_eq!(returning.wait().unwrap().next_due(), {
        let started = table.now().monotonic();
        started.saturating_add(PERIOD)
    });
    assert_eq!(second.take_back().err(), Some(NotReturned));
}

/// Those who wait for room hold the requests open. A frame that ran because of them would use up some of the
/// three seconds that the node gives its threads to stop.
#[test]
fn a_stop_gives_back_all_that_is_asked_for_and_begins_no_frame_however_many_wait_for_room() {
    let table = table();
    let mut pool = threads(1, &table);
    let added = (0..40).map(|_| add(&mut pool, &table, 1));
    let (mut handles, frames): (Vec<_>, Vec<_>) = added.unzip();
    for frames in &frames {
        assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, 0);
    }
    let (_, held) = add_held(&mut pool, &table, 1, false);
    // Each of them has a frame due when the thread goes on.
    table.clock.advance(PERIOD);

    let without_room = handles.split_off(REQUESTS);
    let asked = handles.into_iter().map(|it| it.take_back().unwrap());
    let asked: Vec<_> = asked.collect();
    let queue = Arc::downgrade(&pool.threads[0].requests.queue);
    let take_back = |it: InstanceHandle| thread::spawn(move || it.take_back().unwrap().wait());
    let waiting: Vec<_> = without_room.into_iter().map(take_back).collect();
    // The pool has the queue too.
    wait_until(|| queue.strong_count() == 1 + waiting.len());

    let stopping = stop_elsewhere(pool, || ());
    drop(held.let_go);
    assert_eq!(stopping.join().unwrap().0, Ok(()));
    assert!(asked.into_iter().all(|it| it.wait().is_ok()));
    assert!(waiting.into_iter().all(|it| it.join().unwrap().is_ok()));
    for frames in frames {
        assert_eq!(frames.try_recv(), Err(TryRecvError::Disconnected));
    }
    assert!(held.began.try_recv().is_err());
}

/// Each may be in a frame then. One after another they would take the time of all those frames together.
#[test]
fn a_stop_tells_every_thread_before_it_waits_for_the_first() {
    let table = table();
    let mut pool = threads(2, &table);
    let held = [1, 2].map(|number| add_held(&mut pool, &table, number, false).1);
    let stopping = stop_elsewhere(pool, || ());
    drop(held);
    assert_eq!(stopping.join().unwrap().0, Ok(()));
}

#[test]
fn a_stop_waits_for_the_threads_that_still_run_when_one_has_died() {
    let table = table();
    let mut pool = threads(2, &table);
    let (_, dying) = add_held(&mut pool, &table, 1, true);
    let (_, held) = add_held(&mut pool, &table, 2, false);
    drop(dying.let_go);
    wait_until(|| pool.has_ended());
    // The sink of the other one is gone with its thread.
    let queue = held.queue;
    let stopping = stop_elsewhere(pool, move || queue.try_recv());
    drop(held.let_go);
    let closed = Err(TryRecvError::Disconnected);
    assert_eq!(stopping.join().unwrap(), (Err(ScanThreadDied), closed));
}

#[test]
fn each_error_says_what_became_of_the_thread() {
    let errors: [(&dyn Error, &str); 2] = [
        (&ScanThreadDied, "the scan thread died of a panic"),
        (
            &NotReturned,
            "the instance does not come back, because its scan thread is gone",
        ),
    ];
    for (error, expected) in errors {
        assert_eq!(error.to_string(), expected);
    }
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
        .queue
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
            let instance = Instance::start_due(rule.clone(), table.now());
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
        let instance = Instance::start_due(table.bound(), table.now());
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
    // It lost the instants at 5 s and 10 s itself, and has them counted when its second frame begins.
    held.began.recv_timeout(PATIENCE).unwrap();
    let meters = pool.meters().map(|(_, meter)| meter.clone());
    let meters: Vec<_> = meters.collect();
    assert_eq!(pool.stop(), Ok(()));
    let overruns: Vec<_> = meters.iter().map(ThreadMeter::overruns).collect();
    assert_eq!(overruns, [3 + 2, 0, 0, 0]);
}

#[test]
fn what_an_instance_lost_before_it_was_added_does_not_count_on_a_thread_at_work() {
    let table = table();
    let mut pool = threads(1, &table);
    let lying = Instance::start_due(table.bound(), table.now());
    let (_, held) = add_held(&mut pool, &table, 1, false);
    table.clock.advance(Duration::from_secs(26));
    let (queue, frames) = frame_queue(some(4));
    pool.add(equipment(1), lying, queue).unwrap();
    drop(held.let_go);
    assert_eq!(frames.recv_timeout(PATIENCE).unwrap().skipped, 5);
    // The one that hung lost the instants at 5, 10, 15 and 20 s, and has them counted when its next frame begins.
    held.began.recv_timeout(PATIENCE).unwrap();
    let meter = pool.meters().next().unwrap().1.clone();
    assert_eq!((meter.overruns(), pool.stop()), (4, Ok(())));
}

/// Whoever gives the thread up then has the count of them and nothing else.
#[test]
fn what_a_thread_lost_before_the_frame_in_which_it_hangs_is_counted_and_not_told_of() {
    let table = table();
    let mut pool = threads(1, &table);
    let (_, held) = add_held(&mut pool, &table, 1, false);
    table.clock.advance(Duration::from_secs(15));
    held.let_go.send(()).unwrap();
    held.began.recv_timeout(PATIENCE).unwrap();
    let meter = pool.meters().next().unwrap().1.clone();
    assert_eq!((meter.take_overran(), meter.overruns()), (None, 2));
    drop(held.let_go);
    assert_eq!(pool.stop(), Ok(()));
    assert_eq!(meter.take_overran().unwrap().frames, 2);
}

/// The one that is taken back has the next frame of the thread, and was added last.
#[test]
fn a_handle_gives_back_its_own_instance_and_the_other_one_of_its_thread_runs_on() {
    let table = table();
    let mut pool = threads(1, &table);
    let (_stays, frames) = add(&mut pool, &table, 1);
    let each_second = Instance::start_due(table.bound_at(1), table.now());
    let (queue, others) = frame_queue(some(4));
    let handle = pool.add(equipment(1), each_second, queue).unwrap();
    for frames in [&frames, &others] {
        assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, 0);
    }
    let instance = handle.take_back().unwrap().wait().unwrap();
    assert_eq!(instance.period().seconds(), 1);
    assert_eq!(others.try_recv(), Err(TryRecvError::Disconnected));
    pass(&pool, &table, &[0]);
    assert_eq!(frames.recv_timeout(PATIENCE).unwrap().number, 1);
    assert_eq!(pool.stop(), Ok(()));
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
    let overruns: u64 = pool.meters().map(|(_, meter)| meter.overruns()).sum();
    assert_eq!((overruns, pool.stop()), (0, Ok(())));
}
