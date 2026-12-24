//! A recorder whose generation the store does not take yet, whose change is ended, or that another one has taken the
//! place of.

use kelva_base::store::SERVICE_LIMIT;

use super::*;

/// From here on the change of an event never ends by itself.
const NEVER_ENDS: &str = "\
    CREATE VIEW forever AS WITH RECURSIVE number (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM number) \
        SELECT count(*) AS all_of_them FROM number; \
    CREATE TRIGGER stored AFTER INSERT ON base_journal BEGIN SELECT all_of_them FROM forever; END";

#[test]
fn an_event_whose_change_holds_the_store_for_too_long_waits_and_is_stored_at_a_later_try() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let trips = recorder.trips();
    let (mut queue, mut worker, _stop) = worker(recorder, ROOM, fan.clock());
    other(&folder).execute_batch(NEVER_ENDS).unwrap();
    deliver(&mut queue, fan.frames(1, false, false));
    assert!(worker.goes_on());
    let status = worker.monitor().status();
    let ended = StoreError::HeldTooLong(SERVICE_LIMIT);
    assert_eq!(status.last_error.unwrap().error, ended);
    // On a busy machine its thread may get less than half of the time, so nothing here says whose doing it was.
    let trips = trips.own() + trips.of_the_disk();
    assert_eq!((status.events_waiting, trips), (1, 1));
    other(&folder).execute_batch("DROP TRIGGER stored").unwrap();
    catch_up(&mut worker);
    assert_eq!(stored(&folder).len(), 1);
}

/// The frames of a session before, whose last answer was a while ago when it ended.
fn an_earlier_session(folder: &Folder, frames: &[Frame]) {
    let mut recorder = recorder(folder);
    for frame in frames {
        recorder.held().take(frame.clone());
        while recorder.store_next().is_some() {}
    }
}

/// A recorder whose generation the store did not take when it opened, and has tried nothing since. The next try gets one.
pub(super) fn is_refused_at_open(folder: &Folder) -> Recorder {
    let other = other(folder);
    // Nobody can raise the highest number there is, and the refusal comes at once. While the store is held, the first try
    // would wait for five seconds.
    let highest = "UPDATE base_writer SET generation = 9223372036854775807";
    other.execute_batch(highest).unwrap();
    let recorder = recorder(folder);
    let first = "UPDATE base_writer SET generation = 1";
    other.execute_batch(first).unwrap();
    recorder
}

/// A recorder that has met a store which is held, and the connection that holds it. The table is there already. The writer
/// has failed so often that it leaves the store alone for half a minute.
pub(super) fn meets_a_held_store(folder: &Folder) -> (Connection, Recorder) {
    let mut waits = is_refused_at_open(folder);
    let lock = other(folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let busy = StoreError::NoGeneration(Box::new(StoreError::Busy));
    for _ in 0..5 {
        waits.writer.pass_over_the_pause();
        assert_eq!(waits.store_next(), Some(Err(busy.clone())));
    }
    (lock, waits)
}

/// The store is held for longer than the recorder waits at its start.
#[test]
fn the_events_of_the_time_without_a_session_are_stored_as_if_it_had_been_known() {
    // How many frames come after the first while it waits. The rest comes after that.
    for while_it_waits in [2, usize::MAX] {
        let mut fan = Fan::new();
        let mut before = fan.until_clear();
        fan.clock.advance(PERIOD * 3);
        before.extend([fan.frame_as_is(), fan.frame_as_is()]);
        let [knows, waits] = [Folder::new(), Folder::new()];
        for folder in [&knows, &waits] {
            an_earlier_session(folder, &before);
        }
        fan.clock.advance(PERIOD * 100);
        let first = vec![fan.frame_as_is()];
        let then = fan.trip_and_clear();

        let (lock, recorder_that_waits) = meets_a_held_store(&waits);
        let (mut queue, mut worker, _stop) = worker(recorder_that_waits, ROOM, fan.clock());
        assert_eq!(worker.recorder.cannot_store(), Some(StoreError::Busy));
        let monitor = worker.monitor();
        deliver(&mut queue, first.clone());
        assert!(worker.goes_on());
        let status = monitor.status();
        assert_eq!((status.session, status.events_waiting), (None, 1));
        assert_eq!(status.evaluated.last, None);
        let busy = StoreError::NoGeneration(Box::new(StoreError::Busy));
        assert_eq!(status.last_error.unwrap().error, busy);
        let (some, rest) = then.split_at(while_it_waits.min(then.len()));
        deliver(&mut queue, some.to_vec());
        assert!(worker.goes_on());
        assert!(monitor.status().events_waiting > 1);
        lock.execute_batch("ROLLBACK").unwrap();
        worker.recorder.writer.pass_over_the_pause();
        catch_up(&mut worker);
        assert_eq!(monitor.status().session, Some(2));
        assert_eq!(worker.recorder.cannot_store(), None);
        deliver(&mut queue, rest.to_vec());
        catch_up(&mut worker);

        let (mut queue, mut worker, _stop) = self::worker(recorder(&knows), ROOM, fan.clock());
        deliver(&mut queue, [first, then].concat());
        catch_up(&mut worker);
        let expected = stored(&knows);
        let in_its_session = |stored: &&StoredEvent| stored.event.session == 2;
        // One knows of the last answer before it, and a later one has an answer of its own.
        let evaluated = expected.iter().filter(in_its_session);
        let evaluated: Vec<_> = evaluated.map(|stored| stored.event.evaluated).collect();
        assert!(evaluated[0].last.is_some() && evaluated[0].not_since.is_some());
        assert_ne!(evaluated[0].last, evaluated.last().unwrap().last);
        assert_eq!(stored(&waits), expected);
    }
}

/// The writer leaves the store alone for longer and longer, and nobody waits for that at a stop.
#[test]
fn a_stop_stores_what_waits_when_the_store_is_free_again_and_says_what_is_lost_when_it_is_not() {
    for (is_free, unstored) in [(true, 0), (false, 20)] {
        let folder = Folder::new();
        let mut fan = Fan::new();
        drop(recorder(&folder));
        let (lock, waits) = meets_a_held_store(&folder);
        let (mut queue, recording) = start(waits, ROOM, fan.clock());
        deliver(&mut queue, each_an_event(&mut fan, 20));
        let monitor = recording.monitor();
        wait_until(|| monitor.status().events_waiting == 20);
        if is_free {
            lock.execute_batch("ROLLBACK").unwrap();
        }
        drop(queue);
        let lost = Stopped {
            unstored,
            frames_lost: 0,
        };
        assert_eq!(recording.stop(), Ok(lost));
        drop(lock);
        assert_eq!(stored(&folder).len() as u64, 20 - unstored);
    }
}

/// The scan thread ends just before the recorder is told to stop. In between the recorder has time.
#[test]
fn the_end_of_the_frames_leaves_the_last_try_for_the_stop() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    drop(recorder(&folder));
    let (lock, waits) = meets_a_held_store(&folder);
    let (mut queue, mut worker, stop) = worker(waits, ROOM, fan.clock());
    deliver(&mut queue, each_an_event(&mut fan, 20));
    drop(queue);
    assert!(worker.goes_on());
    lock.execute_batch("ROLLBACK").unwrap();
    assert!(worker.goes_on());
    // It still leaves the store alone.
    assert_eq!(worker.recorder.cannot_store(), Some(StoreError::Busy));
    assert_eq!(worker.recorder.held().waiting.len(), 20);
    drop(stop);
    assert_eq!(ends(worker).unstored, 0);
    assert_eq!(stored(&folder).len(), 20);
}

/// A store that is held would add its five seconds to the stop for nothing.
#[test]
fn a_stop_with_no_event_to_store_does_not_ask_the_store() {
    let folder = Folder::new();
    drop(recorder(&folder));
    let (lock, waits) = meets_a_held_store(&folder);
    let (queue, mut worker, stop) = worker(waits, ROOM, Fan::new().clock());
    // Whoever asks now gets a session.
    lock.execute_batch("ROLLBACK").unwrap();
    drop((queue, stop));
    assert!(!worker.goes_on());
    assert_eq!(worker.recorder.cannot_store(), Some(StoreError::Busy));
    assert_eq!(ends(worker), Stopped::default());
}

/// It would wait for the store once more to get a session. A recorder that has one does try again, and the node ends the
/// step of the stop at its limit.
#[test]
fn a_store_that_refuses_the_last_try_is_not_asked_again_for_what_is_left_in_the_queue() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    drop(recorder(&folder));
    let (lock, waits) = meets_a_held_store(&folder);
    let (mut queue, mut worker, stop) = worker(waits, ROOM, fan.clock());
    let count = MOST_WAITING + 10;
    deliver(&mut queue, each_an_event(&mut fan, count));
    drop((queue, stop));
    assert!(worker.goes_on());
    lock.execute_batch("ROLLBACK").unwrap();
    assert!(!worker.goes_on());
    assert_eq!(ends(worker).unstored, count as u64);
}

#[test]
fn a_recorder_without_a_session_ends_when_it_is_told_to_and_nothing_waits() {
    let folder = Folder::new();
    let waits = recorder(&folder);
    // As if it had not read the events before yet, which nobody can read now.
    let stamps = stamps(Fan::new().clock());
    let subject = subject(&waits);
    waits.held().changes = Changes::new(subject, PERIOD, stamps);
    let alters = "ALTER TABLE faults_newest_event RENAME COLUMN session TO meeting";
    other(&folder).execute_batch(alters).unwrap();
    let (queue, worker, stop) = worker(waits, ROOM, Fan::new().clock());
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());
}

/// The first one has its generation already, or it has none yet. Nothing that it could do would ever be stored.
#[test]
fn a_recorder_whose_place_another_writer_has_taken_ends_and_leaves_its_event_waiting() {
    for has_a_generation in [true, false] {
        let folder = Folder::new();
        let mut fan = Fan::new();
        drop(recorder(&folder));
        let mut first = match has_a_generation {
            true => recorder(&folder),
            false => is_refused_at_open(&folder),
        };
        let mut second = recorder(&folder);
        first.writer.pass_over_the_pause();
        let (mut queue, mut worker, _stop) = worker(first, ROOM, fan.clock());
        deliver(&mut queue, fan.frames(1, false, false));
        assert!(!worker.goes_on());
        let status = worker.monitor().status();
        assert_eq!(status.events_waiting, 1);
        let why = match status.last_error.unwrap().error {
            StoreError::NoGeneration(why) => *why,
            other => other,
        };
        assert_eq!(why, StoreError::Replaced);
        assert_eq!(stored(&folder), []);
        assert_eq!(ends(worker).unstored, 1);

        second.held().take(fan.frame(false, false));
        assert_eq!(second.store_next(), Some(Ok(())));
        assert_eq!(stored(&folder).len(), 1);
    }
}
