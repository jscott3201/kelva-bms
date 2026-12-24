//! A recorder whose storage fails, whose queue overflows or whose thread dies.
//!
//! A full disk is a limit on the pages of the file, and the room that comes back is another table that is
//! dropped. A locked file is another connection that writes. SQLite gives the same errors for both as it
//! does for the real thing.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod file;
mod gaps;
mod generation;
mod late;
mod log;
mod longest;
mod random_failures;
mod replaced;
mod thread_orders;
mod told;
mod too_long;
mod trips;

use std::num::NonZeroUsize;
use std::sync::MutexGuard;
use std::thread;
use std::time::{Instant, SystemTime};

use kelva_base::clock::{Clock, SimulatedClock};
use kelva_base::store::{BUSY_TIMEOUT, Prepared};
use kelva_base::supervision::ChildSpec;
use kelva_base::supervision::faults::Fault;
use kelva_points::sample::DeviceFlags;
use kelva_runtime::frame::{Answer, Frame, NotEvaluated, NotRunning, Parked};
use kelva_runtime::sink::{FrameQueue, FrameSink, frame_queue};

use rusqlite::Connection;

use super::backlog::Held;
use super::changes::Changes;
use super::*;
use crate::event::{Lost, StoredEvent};
use crate::reader::EventReader;
use crate::tests::fan::{
    self, Fan, Folder, PERIOD, RESTARTED, ROOM, STATUS, equipment, recorder_id, rule, stamps,
};

const SHORT: Duration = Duration::from_millis(1);

fn recorder(folder: &Folder) -> Recorder {
    let mut recorder = patient(folder);
    recorder
        .writer
        .at_the_store(|store| store.wait_at_most(SHORT));
    recorder
}

/// One that waits as long as it does in the node when the file is locked.
fn patient(folder: &Folder) -> Recorder {
    open(&folder.store()).unwrap()
}

/// One whose stamps are of a clock that stands still. It has a queue once it has a [`worker`].
fn open(store: &Store) -> Result<Recorder, StoreError> {
    let clock = SimulatedClock::starting_at(fan::start()).clock();
    let (_, frames) = frame_queue(NonZeroUsize::MIN);
    let backlog = Backlog::of(
        &rule(),
        equipment(1),
        stamps(clock.clone()),
        recorder_id(),
        frames,
        clock,
    );
    backlog.next_turn().open(store)
}

impl Recorder {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.turn.backlog.0.turns.lock()
    }
}

impl Worker {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.recorder.held()
    }

    fn monitor(&self) -> Monitor {
        self.recorder.turn.backlog.monitor()
    }
}

fn subject(recorder: &Recorder) -> Subject {
    recorder.held().changes.subject().clone()
}

/// The change that stores the oldest event that waits, for a test that does it behind the recorder's back.
fn change_of_the_oldest(recorder: &Recorder) -> Prepared {
    change_of(recorder, 0)
}

fn change_of(recorder: &Recorder, place: usize) -> Prepared {
    let it = &recorder.held().waiting[place];
    store::insertion(&it.event, &it.found, recorder_id(), it.is_late).unwrap()
}

/// Changes a setting of the recorder's connection, which stays.
fn set_up(recorder: &mut Recorder, how: impl FnOnce(&Connection) -> rusqlite::Result<()>) {
    let done = recorder
        .writer
        .at_the_store(|store| store.read(|moment| how(moment).map_err(StoreError::from)));
    done.unwrap();
}

/// The same recorder with what it knows, at a queue with this `room`, and `clock` is the one that its frames are read at.
fn at_a_queue(recorder: Recorder, room: NonZeroUsize, clock: Clock) -> (FrameQueue, Recorder) {
    let (queue, frames) = frame_queue(room);
    let Recorder { turn, writer } = recorder;
    let mut held = turn.backlog.0.turns.lock();
    let subject = held.changes.subject().clone();
    let nothing = Changes::new(subject, PERIOD, stamps(clock.clone()));
    let changes = mem::replace(&mut held.changes, nothing);
    let mut its_own = Held::of(changes, frames);
    its_own.waiting = mem::take(&mut held.waiting);
    its_own.has_failed = held.has_failed;
    its_own.last_error = held.last_error.take();
    let backlog = Backlog::with(its_own, recorder_id(), clock);
    let turn_at_it = backlog.next_turn();
    backlog.0.turns.lock().by = Some(turn_at_it.number);
    drop(held);
    let recorder = Recorder {
        turn: turn_at_it,
        writer,
    };
    (queue, recorder)
}

/// The worker as [`Recorder::start`] makes it, but it tries again after a millisecond and not after a
/// second. It is told to stop when the sender is dropped.
fn worker(
    recorder: Recorder,
    room: NonZeroUsize,
    clock: Clock,
) -> (FrameQueue, Worker, Sender<()>) {
    let (queue, recorder) = at_a_queue(recorder, room, clock);
    let (worker, tells) = its_worker(recorder);
    (queue, worker, tells)
}

fn its_worker(recorder: Recorder) -> (Worker, Sender<()>) {
    let (tells, told) = channel();
    let worker = Worker {
        recorder,
        told,
        heartbeat: Heartbeat::default(),
        storage_fails: false,
        has_its_last_try: false,
        longest_wait: SHORT,
    };
    (worker, tells)
}

/// Lets it go on to its end, and gives what is lost then.
fn ends(worker: Worker) -> Stopped {
    let backlog = worker.recorder.turn.backlog.clone();
    worker.run();
    backlog.left()
}

fn start(recorder: Recorder, room: NonZeroUsize, clock: Clock) -> (FrameQueue, Recording) {
    let (queue, worker, tells) = worker(recorder, room, clock);
    (queue, recording_of(worker, tells))
}

/// From here on it goes on in a thread of its own.
fn recording_of(worker: Worker, tells: Sender<()>) -> Recording {
    Recording {
        tells,
        trips: worker.recorder.writer.trips(),
        place: worker.recorder.writer.place(),
        backlog: worker.recorder.turn.backlog.clone(),
        thread: Thread::spawn("recorder", move || worker.run()).unwrap(),
    }
}

/// Frames with one missed before each of them, so that each is an event.
fn each_an_event(fan: &mut Fan, count: usize) -> Vec<Frame> {
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        fan.clock.advance(PERIOD);
        frames.push(fan.frame(true, true));
    }
    frames
}

fn deliver(queue: &mut FrameQueue, frames: Vec<Frame>) {
    for frame in frames {
        queue.deliver(frame);
    }
}

/// Every event in the file, page by page.
fn stored(folder: &Folder) -> Vec<StoredEvent> {
    let reader = EventReader::open(&folder.file()).unwrap();
    let mut events: Vec<StoredEvent> = Vec::new();
    loop {
        let last = events.last().map_or(0, |stored| stored.sequence);
        let page = reader.after(last, NonZeroUsize::MAX).unwrap();
        if page.newest == last {
            return events;
        }
        let first = page.events.first().unwrap();
        assert!(first.sequence > last, "the reader does not get on");
        events.extend(page.events);
    }
}

/// Goes on until everything in the queue is recorded and stored.
fn catch_up(worker: &mut Worker) {
    let began = Instant::now();
    loop {
        assert!(worker.goes_on() && began.elapsed() < 6 * BUSY_TIMEOUT);
        if worker.recorder.held().waiting.is_empty() {
            return;
        }
    }
}

fn runs(events: &[StoredEvent]) -> Vec<u64> {
    events
        .iter()
        .map(|stored| stored.event.run.number)
        .collect()
}

fn wait_until(is_so: impl Fn() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "it did not happen"
        );
        thread::sleep(SHORT);
    }
}

/// A second connection, which can lock the file and make room in it.
fn other(folder: &Folder) -> Connection {
    let other = Connection::open(folder.file()).unwrap();
    other.busy_timeout(Duration::from_secs(30)).unwrap();
    other
}

/// Fills the disk, as far as `recorder` can see. Dropping the table `filler` makes room again.
fn fill_the_disk(folder: &Folder, recorder: &mut Recorder) {
    let other = other(folder);
    other
        .execute_batch("CREATE TABLE filler (x); INSERT INTO filler VALUES (zeroblob(4000000))")
        .unwrap();
    let pages: i64 = other
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    set_up(recorder, |connection| {
        connection.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))
    });
}

#[test]
fn a_full_disk_stops_nothing_and_recording_goes_on_by_itself_when_there_is_room() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    fill_the_disk(&folder, &mut recorder);
    let (mut queue, recording) = start(recorder, ROOM, fan.clock());
    let monitor = recording.monitor();

    let frames = each_an_event(&mut fan, 300);
    let expected: Vec<u64> = frames.iter().map(|frame| frame.run.number).collect();
    deliver(&mut queue, frames);
    wait_until(|| {
        let status = monitor.status();
        let on_disk = stored(&folder).len();
        status.last_error.is_some() && status.events_waiting + on_disk == 300
    });
    let status = monitor.status();
    assert_eq!(status.last_error.unwrap().error, StoreError::Full);
    assert!(status.events_waiting > 100);
    // What the rule says now is known all the same.
    assert!(matches!(status.now, Now::Says { answer, .. } if answer == RESTARTED));

    other(&folder).execute_batch("DROP TABLE filler").unwrap();
    wait_until(|| monitor.status().events_waiting == 0);
    // It is remembered that the storage failed.
    assert!(monitor.status().last_error.is_some());
    drop(queue);
    assert_eq!(recording.stop(), Ok(Stopped::default()));
    let events = stored(&folder);
    assert_eq!(runs(&events), expected);
    assert!(
        events
            .iter()
            .all(|stored| stored.event.lost == Lost::default())
    );
}

#[test]
fn while_the_file_is_locked_the_oldest_events_are_given_up_and_the_next_one_says_how_many() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (mut queue, recording) = start(recorder, ROOM, fan.clock());
    let monitor = recording.monitor();

    let most = MOST_WAITING as u64;
    let frames = each_an_event(&mut fan, MOST_WAITING + 250);
    let expected: Vec<u64> = frames.iter().map(|frame| frame.run.number).collect();
    deliver(&mut queue, frames);
    wait_until(|| monitor.status().events_lost == 250);
    let status = monitor.status();
    assert_eq!(status.events_waiting, MOST_WAITING);
    assert_eq!(status.last_error.unwrap().error, StoreError::Busy);
    assert_eq!(status.frames_dropped, 0);
    assert_eq!(stored(&folder), []);

    lock.execute_batch("ROLLBACK").unwrap();
    wait_until(|| monitor.status().events_waiting == 0);
    deliver(&mut queue, each_an_event(&mut fan, 1));
    drop(queue);
    assert_eq!(recording.stop(), Ok(Stopped::default()));

    let events = stored(&folder);
    assert_eq!(runs(&events)[..MOST_WAITING], expected[250..]);
    assert_eq!(events.len() as u64, most + 1);
    let lost: Vec<u64> = events
        .iter()
        .map(|stored| stored.event.lost.events)
        .collect();
    assert_eq!((lost[0], lost.iter().sum()), (250, 250_u64));
    // No hole in the numbers: they count what is stored.
    assert!(events.iter().map(|stored| stored.sequence).eq(1..=most + 1));
}

/// A turn is one try at the store and one wait, and it is what the supervisor sees of the thread.
#[test]
fn each_turn_shows_that_the_thread_goes_on_with_nothing_to_do_and_with_a_storage_that_fails() {
    let longest_turn = BUSY_TIMEOUT + LONGEST_WAIT;
    assert!(longest_turn < ChildSpec::core(SHORT).stall_limit);

    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let mut pulse = worker.heartbeat.pulse();
    let mut goes_on = |worker: &mut Worker| {
        assert!(worker.goes_on());
        assert_eq!(pulse.look(longest_turn), Duration::ZERO);
    };
    for _ in 0..100 {
        goes_on(&mut worker);
    }
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    deliver(&mut queue, each_an_event(&mut fan, 1));
    for _ in 0..100 {
        goes_on(&mut worker);
    }
    assert!(worker.storage_fails);
}

#[test]
fn a_queue_that_is_longer_than_what_may_wait_loses_nothing_while_the_storage_works() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let count = MOST_WAITING * 2 + 7;
    let (mut queue, recorder) = at_a_queue(recorder(&folder), ROOM, fan.clock());
    deliver(&mut queue, each_an_event(&mut fan, count));
    drop(queue);
    // All of them are there before it starts, and it is told to stop at once.
    let recording = recorder.start(Heartbeat::default()).unwrap();
    recording.begin();
    assert_eq!(recording.stop(), Ok(Stopped::default()));
    let events = stored(&folder);
    assert_eq!(events.len(), count);
    assert!(
        events
            .iter()
            .all(|stored| stored.event.lost == Lost::default())
    );
}

#[test]
fn a_stop_while_the_storage_fails_ends_and_says_how_many_events_are_lost() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (mut queue, recording) = start(recorder, ROOM, fan.clock());
    // More than may wait, so some are given up, and it is in no event that says so.
    let count = MOST_WAITING + 40;
    deliver(&mut queue, each_an_event(&mut fan, count));
    let monitor = recording.monitor();
    let lost = Stopped {
        unstored: count as u64,
        frames_lost: 0,
    };
    assert_eq!(recording.stop(), Ok(lost));
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(stored(&folder), []);
}

#[test]
fn events_that_wait_are_stored_although_no_frame_comes_any_more() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (mut queue, recording) = start(recorder, ROOM, fan.clock());
    deliver(&mut queue, each_an_event(&mut fan, 3));
    // The scan thread is gone.
    drop(queue);
    let monitor = recording.monitor();
    wait_until(|| monitor.status().now == Now::Unknown(Unknown::Ended));
    // It goes on trying: one more try could have been under way already, and two could not.
    for _ in 0..2 {
        fan.clock.advance(PERIOD);
        let now = fan.clock().now().civil();
        wait_until(|| {
            monitor
                .status()
                .last_error
                .is_some_and(|last| last.at == now)
        });
    }
    assert_eq!(monitor.status().events_waiting, 3);
    lock.execute_batch("ROLLBACK").unwrap();
    wait_until(|| stored(&folder).len() == 3);
    assert_eq!(recording.stop(), Ok(Stopped::default()));
}

#[test]
fn the_scan_thread_goes_on_while_the_storage_hangs_and_each_dropped_frame_is_counted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = patient(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let room = NonZeroUsize::new(2).unwrap();
    let (mut queue, recording) = start(recorder, room, fan.clock());
    let monitor = recording.monitor();
    let status = queue.status();
    // If this waited it would wait for ever: the lock is given back after it.
    let began = Instant::now();
    deliver(&mut queue, fan.until_clear());
    deliver(&mut queue, fan.frames(500, false, false));
    assert!(
        began.elapsed() < Duration::from_secs(4),
        "{:?}",
        began.elapsed()
    );
    assert!(status.dropped() > 400);
    assert_eq!(monitor.status().frames_dropped, status.dropped());

    lock.execute_batch("ROLLBACK").unwrap();
    // Frames that are an event each, until one gets into the queue. It tells of every one before it.
    let mut missed = 0;
    loop {
        let before = status.dropped();
        let frame = each_an_event(&mut fan, 1).pop().unwrap();
        let skipped = frame.skipped;
        queue.deliver(frame);
        if status.dropped() == before {
            break;
        }
        missed += skipped;
        thread::sleep(SHORT);
    }
    drop(queue);
    assert_eq!(recording.stop(), Ok(Stopped::default()));
    let events = stored(&folder);
    let told: u64 = events.iter().map(|stored| stored.event.lost.frames).sum();
    assert_eq!(told, status.dropped() + missed);
}

#[test]
fn a_run_that_began_behind_dropped_frames_is_an_event_although_the_answer_is_the_same() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    let events = |recorder: &mut Recorder, frames: Vec<Frame>| -> Vec<AnswerEvent> {
        let frames = frames.into_iter();
        frames
            .filter_map(|frame| recorder.held().changes.take(frame))
            .map(|change| change.event)
            .collect()
    };
    let first = events(&mut recorder, fan.until_clear());
    assert_eq!(first.last().unwrap().answer, Answer::Clear);
    // One frame is missed, and the records of the three that say "restarted" are dropped.
    fan.clock.advance(PERIOD);
    let mut fresh = fan.frames(4, false, false);
    let clear = fresh.split_off(3);
    assert!(fresh.iter().all(|frame| frame.answer == RESTARTED));
    let second = events(&mut recorder, clear);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].answer, Answer::Clear);
    assert_eq!(second[0].run.number, first.last().unwrap().run.number + 1);
    // With the one that was missed, which only a dropped record told of.
    assert_eq!(second[0].lost.frames, 4);

    // The same behind an input that is held before and after.
    let hold = |fan: &mut Fan| -> Vec<Frame> {
        fan.clock.advance(PERIOD * 3);
        vec![fan.frame_as_is()]
    };
    let held = events(&mut recorder, hold(&mut fan));
    assert!(matches!(
        held[0].answer,
        Answer::NotEvaluated(NotEvaluated::InputHeld(_))
    ));
    let _dropped = fan.frame(false, false);
    let again = events(&mut recorder, hold(&mut fan));
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].answer, held[0].answer);
    assert_eq!(again[0].run.number, held[0].run.number + 1);
}

/// The frame as the engine would leave it when it takes none, with the run that began for it.
fn refused(frame: &Frame, run: u64, reason: NotEvaluated) -> Frame {
    let mut frame = frame.clone();
    frame.run.number = run;
    frame.answer = Answer::NotEvaluated(reason);
    frame.outputs.clear();
    frame.continuous = false;
    frame
}

#[test]
fn a_rule_that_the_engine_refuses_for_a_day_is_one_event_and_every_frame_is_counted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = recorder(&folder);
    let mut frames = fan.until_clear();
    let clear = frames.pop().unwrap();
    let mut events = Vec::new();
    let mut take = |recorder: &mut Recorder, frame| {
        events.extend(
            recorder
                .held()
                .changes
                .take(frame)
                .map(|change| change.event),
        );
    };
    for frame in frames {
        take(&mut recorder, frame);
    }
    let error = |text: &str| NotEvaluated::EngineRefused(text.to_owned());
    for run in 0..17_280 {
        take(
            &mut recorder,
            refused(&clear, run, error("infinity in one")),
        );
    }
    for run in 0..5 {
        take(
            &mut recorder,
            refused(&clear, run, error("infinity in another")),
        );
    }
    take(&mut recorder, clear);

    let told: Vec<_> = events
        .iter()
        .map(|event| (event.answer.clone(), event.refused))
        .collect();
    let says = |text| Answer::NotEvaluated(error(text));
    assert_eq!(
        told[2..],
        [
            (says("infinity in one"), 1),
            (says("infinity in another"), 17_280),
            (Answer::Clear, 4),
        ]
    );
    assert_eq!(recorder.held().changes.all_refused(), 17_285);
    let (_queue, recording) = start(recorder, ROOM, fan.clock());
    wait_until(|| recording.monitor().status().frames_refused == 17_285);
}

#[test]
fn a_rule_that_is_loading_or_parked_is_one_event_until_its_reason_is_another() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let frame = fan.frame(false, false);
    let not_built = |text: &str| NotRunning::Parked(Parked::EngineNotBuilt(text.to_owned()));
    let mut run = 0;
    for reason in [
        NotRunning::Loading,
        NotRunning::Parked(Parked::Panicked),
        not_built("one"),
        not_built("two"),
        NotRunning::Loading,
    ] {
        let reason = NotEvaluated::NotRunning(reason);
        let events = [(); 100].map(|()| {
            run += 1;
            let frame = refused(&frame, run, reason.clone());
            recorder.held().changes.take(frame).is_some()
        });
        assert!(events[0] && !events[1..].contains(&true), "{reason:?}");
    }
    // No frame got as far as the engine.
    assert_eq!(recorder.held().changes.all_refused(), 0);
}

#[test]
fn what_an_event_that_is_given_up_tells_is_in_the_next_one() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    for (number, frame) in each_an_event(&mut fan, MOST_WAITING + 3)
        .into_iter()
        .enumerate()
    {
        let mut change = recorder.held().changes.take(frame).unwrap();
        change.event.lost.frames = number as u64;
        change.event.refused = 1;
        recorder.held().keep(change);
    }
    let held = recorder.held();
    let oldest = &held.waiting[0].event;
    let lost = Lost {
        // Its own and those of the three before it.
        frames: 1 + 2 + 3,
        events: 3,
    };
    assert_eq!((oldest.lost, oldest.refused), (lost, 4));
    assert_eq!(held.waiting[1].event.lost.events, 0);
    assert_eq!((held.waiting.len(), held.given_up), (MOST_WAITING, 3));
}

#[test]
fn text_from_outside_is_cut_before_it_is_kept() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let long = format!("\u{1b}[31m{}", "x".repeat(100_000));
    let parked = |why| NotEvaluated::NotRunning(NotRunning::Parked(why));
    for reason in [
        NotEvaluated::EngineRefused(long.clone()),
        parked(Parked::ClockOutOfRange(long.clone())),
        parked(Parked::EngineNotBuilt(long.clone())),
    ] {
        let mut frame = refused(&fan.frame(false, false), 1, reason);
        frame.inputs[0].name = long.as_str().into();
        let event = recorder.held().changes.take(frame).unwrap().event;
        let (Answer::NotEvaluated(NotEvaluated::EngineRefused(message))
        | Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(
            Parked::ClockOutOfRange(message) | Parked::EngineNotBuilt(message),
        )))) = &event.answer
        else {
            panic!("{:?}", event.answer);
        };
        for text in [message.as_str(), &*event.inputs[0].name] {
            assert!(text.len() <= 256, "{}", text.len());
            assert!(!text.contains('\u{1b}'));
        }
    }
}

#[test]
fn when_no_frame_comes_any_more_the_rule_says_nothing() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, recording) = start(recorder(&folder), ROOM, fan.clock());
    let monitor = recording.monitor();
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::NoFrameYet));
    let frames = fan.until_clear();
    let read_at = frames.last().unwrap().read_at.civil();
    deliver(&mut queue, frames);
    let clear = Now::Says {
        answer: Answer::Clear,
        out_of_service_input: false,
        read_at,
    };
    wait_until(|| monitor.status().now == clear);
    // Since that frame one period has gone by.
    fan.clock.advance(PERIOD * 2 - SHORT);
    assert_eq!(monitor.status().now, clear);
    fan.clock.advance(SHORT);
    let silent = Now::Unknown(Unknown::Silent { since: read_at });
    assert_eq!(monitor.status().now, silent);
    // The queue is still there, and the next frame is enough.
    deliver(&mut queue, vec![fan.frame(false, false)]);
    wait_until(|| matches!(monitor.status().now, Now::Says { .. }));
}

#[test]
fn a_thread_that_dies_leaves_no_answer_behind() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, recorder) = at_a_queue(recorder(&folder), ROOM, fan.clock());
    let heartbeat = Heartbeat::default();
    let pulse = heartbeat.pulse();
    let recording = recorder.start(heartbeat).unwrap();
    recording.begin();
    let monitor = recording.monitor();
    deliver(&mut queue, fan.until_clear());
    wait_until(|| matches!(monitor.status().now, Now::Says { .. }));
    let _panic = pulse.put_in(Fault::Panic);
    wait_until(|| recording.has_ended());
    assert_eq!(recording.stop(), Err(RecorderDied));
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
}
