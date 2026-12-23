//! A recorder whose generation the store does not take yet, whose change is ended, or that another one has taken the
//! place of.

use kelva_base::store::SERVICE_LIMIT;

use super::*;

/// From here on the change of an event never ends by itself.
const NEVER_ENDS: &str = "\
    CREATE VIEW forever AS WITH RECURSIVE number (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM number) \
        SELECT count(*) AS all_of_them FROM number; \
    CREATE TRIGGER stored AFTER INSERT ON faults_event BEGIN SELECT all_of_them FROM forever; END";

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
    let status = worker.live.monitor().status();
    let ended = StoreError::HeldTooLong(SERVICE_LIMIT);
    assert_eq!(status.last_error.unwrap().error, ended);
    assert_eq!((status.events_waiting, trips.so_far()), (1, 1));
    other(&folder).execute_batch("DROP TRIGGER stored").unwrap();
    catch_up(&mut worker);
    assert_eq!(stored(&folder).len(), 1);
}

/// The frames of a session before, whose last answer was a while ago when it ended.
fn an_earlier_session(folder: &Folder, frames: &[Frame]) {
    let mut recorder = recorder(folder);
    for frame in frames {
        if let Some(change) = recorder.changes.take(frame.clone()) {
            recorder.keep(change);
        }
        while recorder.store_next().is_some() {}
    }
}

/// The store is held for longer than the recorder waits at its start.
#[test]
fn the_events_of_the_time_without_a_session_are_stored_as_if_it_had_been_known() {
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
    let then = fan.until_clear();

    let lock = other(&waits);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let hasty = |folder| {
        let mut recorder = patient(folder);
        recorder.writer.wait_at_most(SHORT);
        recorder
    };
    let (mut queue, mut worker, _stop) = worker(hasty(&waits), ROOM, fan.clock());
    assert_eq!(worker.recorder.has_no_generation(), Some(StoreError::Busy));
    let monitor = worker.live.monitor();
    deliver(&mut queue, first.clone());
    assert!(worker.goes_on());
    let status = monitor.status();
    assert_eq!((status.session, status.events_waiting), (None, 1));
    assert_eq!(status.evaluated.last, None);
    let busy = StoreError::NoGeneration(Box::new(StoreError::Busy));
    assert_eq!(status.last_error.unwrap().error, busy);
    lock.execute_batch("ROLLBACK").unwrap();
    // Some of them come while it waits, and the rest after that.
    let mut then_all = then.clone();
    let rest = then_all.split_off(2);
    deliver(&mut queue, then_all);
    catch_up(&mut worker);
    assert_eq!(monitor.status().session, Some(2));
    assert_eq!(worker.recorder.has_no_generation(), None);
    deliver(&mut queue, rest);
    catch_up(&mut worker);

    let (mut queue, mut worker, _stop) = self::worker(recorder(&knows), ROOM, fan.clock());
    deliver(&mut queue, [first, then].concat());
    catch_up(&mut worker);
    let expected = stored(&knows);
    assert!(expected.iter().any(|stored| stored.event.session == 2
        && stored.event.evaluated.last.is_some()
        && stored.event.evaluated.not_since.is_some()));
    assert_eq!(stored(&waits), expected);
}

#[test]
fn a_recorder_without_a_session_ends_with_its_frames_when_nothing_waits() {
    let folder = Folder::new();
    let mut waits = recorder(&folder);
    // As if it had not read the events before yet, which nobody can read now.
    waits.changes = Changes::new(waits.changes.subject().clone(), PERIOD);
    let alters = "ALTER TABLE faults_event RENAME COLUMN session TO meeting";
    other(&folder).execute_batch(alters).unwrap();
    let (queue, worker, _stop) = worker(waits, ROOM, Fan::new().clock());
    drop(queue);
    assert_eq!(worker.run(), Stopped::default());
}

#[test]
fn a_recorder_that_was_replaced_stores_nothing_and_says_so() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let first = recorder(&folder);
    let mut second = recorder(&folder);
    let (mut queue, mut worker, stop) = worker(first, ROOM, fan.clock());
    deliver(&mut queue, fan.frames(1, false, false));
    for _ in 0..2 {
        let began = Instant::now();
        assert!(worker.goes_on());
        // It does not ask again and again.
        assert!(began.elapsed() >= worker.longest_wait);
        let status = worker.live.monitor().status();
        assert_eq!(status.events_waiting, 1);
        assert_eq!(status.last_error.unwrap().error, StoreError::Replaced);
    }
    assert_eq!(stored(&folder), []);
    drop((queue, stop));
    assert_eq!(worker.run().unstored, 1);

    let change = second.changes.take(fan.frame(false, false)).unwrap();
    second.keep(change);
    assert_eq!(second.store_next(), Some(Ok(())));
    assert_eq!(stored(&folder).len(), 1);
}
