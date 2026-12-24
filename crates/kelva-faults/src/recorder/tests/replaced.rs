//! One recorder after the other at the same backlog, in one start of the node.
//!
//! Everything here runs on the thread of the test. A recorder that is given up while it is at the disk has its turn ended
//! by what the test puts into its change, so each place is met every time.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use kelva_base::store::StoreError as InStore;
use kelva_base::store::faults::At;

use super::log::Log;
use super::*;

/// A node as its recorders see it.
pub(super) struct Site {
    pub(super) folder: Folder,
    pub(super) store: Store,
    pub(super) fan: Fan,
    pub(super) queue: FrameQueue,
    pub(super) backlog: Backlog,
    /// When each frame was read that is an event, in their order.
    pub(super) found: Vec<SystemTime>,
}

impl Site {
    pub(super) fn new(room: NonZeroUsize) -> Self {
        let (folder, fan) = (Folder::new(), Fan::new());
        let (queue, frames) = frame_queue(room);
        let (stamps, clock) = (stamps(fan.clock()), fan.clock());
        let backlog = Backlog::of(&rule(), equipment(1), stamps, recorder_id(), frames, clock);
        Self {
            store: folder.store(),
            folder,
            fan,
            queue,
            backlog,
            found: Vec::new(),
        }
    }

    /// The next recorder. It ends when the sender is dropped.
    pub(super) fn next(&self) -> (Worker, Sender<()>) {
        let mut recorder = self.backlog.next_turn().open(&self.store).unwrap();
        recorder
            .writer
            .at_the_store(|store| store.wait_at_most(SHORT));
        its_worker(recorder)
    }

    pub(super) fn held(&self) -> MutexGuard<'_, Held> {
        self.backlog.0.turns.lock()
    }

    /// The scan thread delivers this many frames that are an event each.
    pub(super) fn finds(&mut self, count: usize) {
        let frames = each_an_event(&mut self.fan, count);
        let read_at = frames.iter().map(|frame| frame.read_at.civil());
        self.found.extend(read_at);
        deliver(&mut self.queue, frames);
    }

    /// Every event that was found is in the file once and in its order, and this is the session of each.
    pub(super) fn has_stored_all_in(&self, sessions: &[u64]) {
        let events = stored(&self.folder);
        let when: Vec<_> = events.iter().map(|it| it.event.read_at).collect();
        assert_eq!(when, self.found);
        let which: Vec<_> = events.iter().map(|it| it.event.session).collect();
        assert_eq!(which, sessions);
    }

    /// Has the next change of a recorder do this when it comes to `at`, and no change after that.
    pub(super) fn once(&self, at: At, does: impl Fn() + Send + Sync + 'static) {
        let is_done = AtomicBool::new(false);
        self.store.put_in(at, move || {
            if !is_done.swap(true, Ordering::Relaxed) {
                does();
            }
        });
    }
}

/// What becomes of the change that a recorder has under way when it is given up.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lands {
    /// It is stored before the next recorder begins.
    Before,
    /// It is stored after the next one has begun, and has found the store busy.
    After,
    /// The thread dies in its commit.
    Never,
    /// It comes to the store only after the next one has its generation.
    TooLate,
}

#[test]
fn each_event_that_waited_is_stored_once_and_in_its_own_session_however_the_change_under_way_ends()
{
    for lands in [Lands::Before, Lands::After, Lands::Never, Lands::TooLate] {
        let (log, _guard) = Log::new();
        let mut site = Site::new(ROOM);
        let (mut first, _tells) = site.next();
        site.finds(1);
        assert!(first.goes_on());
        site.finds(3);
        let (backlog, store) = (site.backlog.clone(), site.store.clone());
        let next = Arc::new(Mutex::new(None));
        let mut late = None;
        match lands {
            Lands::Before => site.once(At::TheCommit, move || backlog.end_turn()),
            Lands::After => {
                let next = Arc::clone(&next);
                site.once(At::TheCommit, move || {
                    backlog.end_turn();
                    let recorder = backlog.next_turn().open(&store).unwrap();
                    assert_eq!(recorder.cannot_store(), Some(StoreError::Busy));
                    let (mut worker, tells) = its_worker(recorder);
                    // It has begun, and this is no reason to end.
                    assert!(worker.goes_on());
                    *next.lock().unwrap() = Some((worker, tells));
                });
            }
            Lands::Never => site.once(At::TheCommit, || panic!("a defect")),
            Lands::TooLate => {
                while first.take_next() == Some(Look::Took) {}
                late = Some(change_of_the_oldest(&first.recorder));
                backlog.end_turn();
            }
        }
        let goes_on = catch_unwind(AssertUnwindSafe(|| first.goes_on())).ok();
        assert_eq!(goes_on, (lands != Lands::Never).then_some(false));
        // A thread that dies lets go of its turn.
        let mut first = goes_on.is_some().then_some(first);
        // Nothing of what the first one has heard counts, and it takes no more.
        site.finds(2);
        assert!(first.iter().all(|first| first.take_next().is_none()));
        assert_eq!(site.held().waiting.len(), 3, "{lands:?}");

        let next = next.lock().unwrap().take();
        let (mut next, _tells) = next.unwrap_or_else(|| site.next());
        if let (Some(late), Some(first)) = (late, &mut first) {
            let refused = Err(ChangeError::NotStored(InStore::Replaced.into()));
            let writer = &mut first.recorder.writer;
            assert_eq!(writer.at_the_store(|store| store.change(&late)), refused);
        }
        next.recorder.writer.pass_over_the_pause();
        catch_up(&mut next);
        site.has_stored_all_in(&[1, 1, 1, 1, 2, 2]);
        assert!(
            stored(&site.folder)
                .iter()
                .all(|it| it.event.lost == Lost::default())
        );
        // Whoever has the event taken off the list tells of it, and nobody else.
        assert_eq!(log.lines().len(), 6, "{:?}", log.lines());
        assert_eq!(site.backlog.left(), Stopped::default());
        site.store.put_in(At::TheCommit, || ());
    }
}

/// A recorder stores one event in a change today. This holds for one that stores several.
#[test]
fn a_late_commit_that_had_two_events_in_it_leaves_each_of_them_stored_once() {
    let mut site = Site::new(ROOM);
    let (mut first, _tells) = site.next();
    site.finds(3);
    while first.take_next() == Some(Look::Took) {}
    for place in [0, 1] {
        let change = change_of(&first.recorder, place);
        let writer = &mut first.recorder.writer;
        let stored = writer.at_the_store(|store| store.change(&change));
        assert!(stored.is_ok());
    }
    drop(first);
    let (mut next, _tells) = site.next();
    site.finds(1);
    catch_up(&mut next);
    site.has_stored_all_in(&[1, 1, 1, 2]);
}

/// Nothing of the first session is in the file yet, so the file alone would give the next one the same number.
#[test]
fn the_next_session_has_a_number_above_every_event_that_waits() {
    let mut site = Site::new(ROOM);
    let (mut first, _tells) = site.next();
    let monitor = site.backlog.monitor();
    let lock = other(&site.folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    site.finds(2);
    assert!(first.goes_on());
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(stored(&site.folder), []);
    assert!(matches!(monitor.status().now, Now::Says { .. }));
    drop(first);
    let (mut next, _tells) = site.next();
    let status = monitor.status();
    assert_eq!((status.session, status.events_waiting), (Some(2), 2));
    // What the last frame of the one before said is no answer of this one.
    assert_eq!(status.now, Now::Unknown(Unknown::NoFrameYet));
    site.finds(1);
    catch_up(&mut next);
    assert!(matches!(monitor.status().now, Now::Says { .. }));
    site.has_stored_all_in(&[1, 1, 2]);
    // The first two were refused once, and the third was found while they still waited.
    let late = late::entries(&site.folder)
        .into_iter()
        .map(|(_, is_late)| is_late);
    assert!(late.eq([true; 3]));
}

/// It says the same as the last event of the recorder before, and its run is the same one.
#[test]
fn the_first_frame_of_the_next_recorder_is_an_event_and_its_session_counts_from_the_run_that_goes_on()
 {
    let mut site = Site::new(ROOM);
    let (mut first, _tells) = site.next();
    let mut frames = site.fan.until_clear();
    // Another run begins, so that the one that goes on is not the first of the session.
    site.fan.clock.advance(PERIOD);
    frames.extend(site.fan.until_clear());
    deliver(&mut site.queue, frames);
    catch_up(&mut first);
    let before = stored(&site.folder);
    let last = &before.last().unwrap().event;
    assert_eq!((last.session, &last.answer), (1, &Answer::Clear));
    assert!(last.run.origin > Duration::ZERO);

    let (mut next, _tells) = site.next();
    let frames = site.fan.frames(2, false, false);
    deliver(&mut site.queue, frames);
    catch_up(&mut next);
    let events = stored(&site.folder);
    let new: Vec<_> = events[before.len()..].iter().map(|it| &it.event).collect();
    assert_eq!(new.len(), 1);
    assert_eq!((new[0].session, &new[0].answer), (2, &Answer::Clear));
    assert_eq!(new[0].run.number, last.run.number);
    assert_eq!(new[0].run.origin, Duration::ZERO);
}

/// The node logs an error once the storage fails, and a look can come before the first try.
#[test]
fn a_recorder_that_has_only_taken_over_says_of_the_storage_what_the_one_before_it_found() {
    let site = Site::new(ROOM);
    let stands = || {
        let status = site.backlog.monitor().status();
        (status.session, status.storage_fails)
    };
    let takes_over = || site.backlog.next_turn().takes_over();
    drop(site.next());
    takes_over();
    assert_eq!(stands(), (None, false));
    let raise = other(&site.folder);
    let sets = |generation: i64| {
        let sets = "UPDATE base_writer SET generation = ?";
        raise.execute(sets, [generation]).unwrap();
    };
    sets(i64::MAX);
    drop(site.next());
    assert_eq!(stands(), (None, true));
    takes_over();
    assert_eq!(stands(), (None, true));
    sets(9);
    drop(site.next());
    // The first one had learnt its number.
    assert_eq!(stands(), (Some(2), false));
}

/// The next one reads the store well, and only then comes to the event that waits.
#[test]
fn the_storage_fails_until_an_event_that_waited_is_stored_and_not_only_until_the_next_recorder_reads_it()
 {
    let mut site = Site::new(ROOM);
    let (mut first, _tells) = site.next();
    let fails = || site.backlog.monitor().status().storage_fails;
    let lock = other(&site.folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let frames = each_an_event(&mut site.fan, 2);
    deliver(&mut site.queue, frames);
    while first.take_next() == Some(Look::Took) {}
    assert!(!fails());
    assert!(first.recorder.store_next().unwrap().is_err());
    assert!(fails());
    lock.execute_batch("ROLLBACK").unwrap();
    let (mut next, _tells) = site.next();
    let status = site.backlog.monitor().status();
    assert_eq!((status.session, status.events_waiting), (Some(2), 2));
    assert!(fails());
    assert_eq!(next.recorder.store_next(), Some(Ok(())));
    assert!(!fails());
    assert_eq!(site.backlog.monitor().status().events_waiting, 1);
}

/// It was on its way to the store with a copy. What it hears there is about its own writer, and the next recorder has tried
/// the same event by then.
#[test]
fn a_recorder_that_comes_back_from_the_store_after_its_turn_says_nothing_of_how_it_went() {
    let mut site = Site::new(ROOM);
    let (mut late, _tells) = site.next();
    site.finds(1);
    let tries = |worker: &Worker| {
        while worker.take_next() == Some(Look::Took) {}
        match worker.recorder.turn.act(|held| held.next()).flatten() {
            Some(Next::Event(change)) => change,
            other => panic!("{other:?}"),
        }
    };
    let change = tries(&late);
    site.backlog.end_turn();
    let (next, _tells) = site.next();
    tries(&next);
    let stands = || {
        let held = site.held();
        let waiting = held.waiting.iter().map(|it| (it.may_be_stored, it.is_late));
        (
            held.has_failed,
            held.changes.session(),
            waiting.collect::<Vec<_>>(),
        )
    };
    let before = (site.backlog.monitor().status(), stands());
    assert_eq!(before.1, (false, Some(2), vec![(true, true)]));
    let insertion = late.recorder.insertion(&change).unwrap();
    let done = late.recorder.store(&change, &insertion);
    assert!(done.is_err());
    late.recorder.has_tried(Some(&done));
    assert_eq!((site.backlog.monitor().status(), stands()), before);
}

/// The store takes no generation, and the recorder is replaced twice in that time.
#[test]
fn an_event_that_was_found_without_a_session_gets_the_next_one_also_after_another_recorder() {
    let mut site = Site::new(ROOM);
    let (mut first, _tells) = site.next();
    site.finds(1);
    catch_up(&mut first);
    drop(first);
    let raise = other(&site.folder);
    let highest = "UPDATE base_writer SET generation = 9223372036854775807";
    raise.execute_batch(highest).unwrap();
    for _ in 0..2 {
        let (mut without, _tells) = site.next();
        assert!(without.recorder.cannot_store().is_some());
        site.finds(1);
        assert!(without.goes_on());
        assert_eq!(site.backlog.monitor().status().session, None);
    }
    raise
        .execute_batch("UPDATE base_writer SET generation = 9")
        .unwrap();
    let (mut last, _tells) = site.next();
    site.finds(1);
    catch_up(&mut last);
    site.has_stored_all_in(&[1, 2, 2, 2]);
    // The time of a session goes on, and no two events of it were due together.
    let events = stored(&site.folder);
    let due = events[1..].iter().map(|it| it.event.due);
    assert!(due.is_sorted_by(|one, next| one < next));
}

/// One event waits, and the recorder dies with another one in hand. Gives when the frame of that one was read.
fn dies_with_one_in_hand(site: &mut Site) -> SystemTime {
    let (mut dies, _tells) = site.next();
    site.finds(1);
    while dies.take_next() == Some(Look::Took) {}
    site.held().changes.has_a_period(Duration::ZERO);
    site.finds(1);
    assert!(catch_unwind(AssertUnwindSafe(|| dies.goes_on())).is_err());
    site.held().changes.has_a_period(PERIOD);
    site.found.pop().unwrap()
}

/// The frames go on after the panic, and the node stops, so somebody asks what is lost before another recorder comes.
#[test]
fn an_event_that_a_panic_had_in_hand_is_counted_with_a_frame_behind_it_and_the_next_event_still_tells_of_it()
 {
    let mut site = Site::new(ROOM);
    dies_with_one_in_hand(&mut site);
    site.finds(1);
    let lost = site.backlog.left();
    assert_eq!(lost.unstored, 3);
    assert_eq!(site.backlog.left(), lost);
    assert_eq!(site.backlog.monitor().status().events_lost, 1);
    let (mut next, _tells) = site.next();
    site.finds(1);
    catch_up(&mut next);
    site.has_stored_all_in(&[1, 1, 2]);
    let events = stored(&site.folder);
    let told = events.iter().map(|it| it.event.lost.events);
    assert!(told.eq([0, 1, 0]));
    assert_eq!(site.backlog.left(), Stopped::default());
}

#[test]
fn a_panic_loses_the_one_event_that_it_had_in_hand_and_the_next_one_says_so() {
    for another_comes in [true, false] {
        let mut site = Site::new(ROOM);
        let lost = dies_with_one_in_hand(&mut site);
        // The one that waited is not lost.
        let gone = site.backlog.left();
        assert_eq!(gone.unstored, 2);
        let (mut next, _tells) = site.next();
        if another_comes {
            site.finds(1);
        }
        catch_up(&mut next);
        let status = site.backlog.monitor().status();
        assert_eq!((status.events_waiting, status.events_lost), (0, 1));
        let events = stored(&site.folder);
        assert!(events.iter().all(|it| it.event.read_at != lost));
        let told: Vec<_> = events.iter().map(|it| it.event.lost.events).collect();
        // No try to store the one that waited had failed. It is late because another recorder has found it.
        let late = late::entries(&site.folder)
            .into_iter()
            .map(|(_, is_late)| is_late);
        assert!(late.eq([true, false].into_iter().take(events.len())));
        if another_comes {
            site.has_stored_all_in(&[1, 2]);
            assert_eq!(told, [0, 1]);
            // Its frame reached no event, and neither did the one that the scan thread had missed before it.
            assert_eq!(events[1].event.lost.frames, 2);
            assert_eq!(site.backlog.left(), Stopped::default());
        } else {
            assert_eq!(told, [0]);
            assert_eq!(site.backlog.left().unstored, 1);
        }
    }
}

#[test]
fn without_a_recorder_the_queue_fills_and_each_frame_and_event_is_counted() {
    let mut site = Site::new(NonZeroUsize::new(3).unwrap());
    let (mut last, _tells) = site.next();
    let monitor = site.backlog.monitor();
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::NoFrameYet));
    let lock = other(&site.folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    site.finds(2);
    assert!(last.goes_on());
    assert!(matches!(monitor.status().now, Now::Says { .. }));
    // It is parked: nobody begins another turn.
    site.backlog.end_turn();
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
    lock.execute_batch("ROLLBACK").unwrap();
    assert!(!last.goes_on());
    site.finds(7);
    let status = monitor.status();
    assert_eq!((status.events_waiting, status.frames_dropped), (2, 4));
    assert_eq!(status.events_lost, 0);
    let lost = Stopped {
        // What waits, and what the queue had room for.
        unstored: 2 + 3,
        frames_lost: 4,
    };
    assert_eq!([site.backlog.left(), site.backlog.left()], [lost; 2]);
    assert_eq!(stored(&site.folder), []);
}

/// The supervisor of the node does this, and a recorder that hangs may hold any lock.
#[test]
fn a_turn_ends_and_the_next_one_begins_while_somebody_holds_the_backlog() {
    let site = Site::new(ROOM);
    let (first, _tells) = site.next();
    let held = site.held();
    site.backlog.end_turn();
    let next = site.backlog.next_turn();
    assert!(first.recorder.turn.is_over() && !next.is_over());
    drop(held);
}

/// The supervisor asks all of this once a second, and it tells a recorder to begin.
#[test]
fn a_recording_answers_the_supervisor_while_somebody_holds_the_backlog() {
    let site = Site::new(ROOM);
    let (worker, tells) = site.next();
    let recording = recording_of(worker, tells);
    let (says, said) = channel();
    let held = site.held();
    let asks = thread::spawn(move || {
        recording.begin();
        let answers = (
            recording.has_ended(),
            recording.own_trips(),
            recording.is_at_the_store(),
        );
        says.send(answers).unwrap();
        recording
    });
    let answers = said.recv_timeout(Duration::from_secs(10));
    drop(held);
    assert_eq!(answers, Ok((false, 0, false)));
    assert_eq!(asks.join().unwrap().stop(), Ok(Stopped::default()));
}

/// It would take the place of the writer that works now.
#[test]
fn a_start_that_comes_to_the_store_after_its_turn_is_refused_and_disturbs_nobody() {
    let mut site = Site::new(ROOM);
    let late = site.backlog.next_turn();
    let (mut works, _tells) = site.next();
    assert_eq!(late.open(&site.store).err(), Some(StoreError::Replaced));
    site.finds(2);
    catch_up(&mut works);
    site.has_stored_all_in(&[1, 1]);
}

#[test]
fn a_start_that_hangs_while_it_opens_the_store_does_not_take_the_place_of_the_next_one() {
    let mut site = Site::new(ROOM);
    let next = Arc::new(Mutex::new(None));
    let (is_there, backlog, store) = (Arc::clone(&next), site.backlog.clone(), site.store.clone());
    site.once(At::TheOpening, move || {
        let recorder = backlog.next_turn().open(&store).unwrap();
        *is_there.lock().unwrap() = Some(its_worker(recorder));
    });
    let (late, _tells) = site.next();
    assert!(late.recorder.turn.is_over());
    let (mut works, _tells) = next.lock().unwrap().take().unwrap();
    site.finds(2);
    catch_up(&mut works);
    site.has_stored_all_in(&[1, 1]);
}

#[test]
fn a_recorder_does_nothing_before_it_is_told_to_begin_and_nothing_at_all_when_it_is_dropped_before()
{
    let mut site = Site::new(ROOM);
    site.finds(1);
    let monitor = site.backlog.monitor();
    let start = || {
        let recorder = site.backlog.next_turn().open(&site.store).unwrap();
        recorder.start(Heartbeat::default()).unwrap()
    };
    let recording = start();
    thread::sleep(LOOK * 3);
    assert_eq!(monitor.status().events_waiting, 0);
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::NoFrameYet));
    assert!(!recording.has_ended());
    drop(recording);
    wait_until(|| monitor.status().now == Now::Unknown(Unknown::Ended));
    assert_eq!(stored(&site.folder), []);
    let recording = start();
    recording.begin();
    assert_eq!(recording.stop(), Ok(Stopped::default()));
    site.has_stored_all_in(&[2]);
}

/// Else a recorder with nothing to do would look a thousand times a second.
#[test]
fn each_wait_for_a_frame_is_twice_as_long_as_the_one_before_up_to_a_tenth_of_a_second() {
    let millis = |waits: &[u64]| -> Vec<_> {
        let waits = waits.iter().copied();
        waits.map(Duration::from_millis).collect()
    };
    let of = |all| waits(Duration::from_millis(all)).collect::<Vec<_>>();
    assert_eq!(of(350), millis(&[1, 2, 4, 8, 16, 32, 64, 100, 100, 23]));
    assert_eq!(of(5), millis(&[1, 2, 2]));
    assert_eq!(of(0), []);
    assert_eq!(waits(LONGEST_WAIT).sum::<Duration>(), LONGEST_WAIT);
}

/// Nobody wakes it for a frame. Without the sleep between two looks it would keep a processor busy.
#[test]
fn a_recorder_sleeps_for_its_whole_wait_and_ends_it_early_only_for_a_frame_or_a_stop() {
    let mut site = Site::new(ROOM);
    let (mut worker, tells) = site.next();
    worker.longest_wait = LOOK * 2;
    let began = Instant::now();
    worker.wait_for_a_frame();
    assert!(began.elapsed() >= LOOK * 2);
    // The test would not end in this time.
    worker.longest_wait = Duration::from_secs(3_600);
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(SHORT);
            site.finds(1);
        });
        worker.wait_for_a_frame();
    });
    assert_eq!(site.held().waiting.len(), 1);
    drop(tells);
    worker.wait_for_a_frame();
}
