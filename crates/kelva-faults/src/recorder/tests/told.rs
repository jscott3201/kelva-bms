//! What a monitor shows of a frame, and that it shows all of it at the same moment.
//!
//! Most of these take a frame into a recorder without its thread, so nothing runs between the frame and the look at the
//! monitor.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::tests::fan;

/// When the frame was read that the monitor shows.
fn read_at(status: &Status) -> Option<SystemTime> {
    match status.now {
        Now::Says { read_at, .. } => Some(read_at),
        Now::Unknown(_) => None,
    }
}

#[test]
fn a_frame_is_shown_together_with_its_event_and_with_when_the_rule_last_answered() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.live.monitor();
    // Which frame it was, from its time.
    let which =
        |time: SystemTime| time.duration_since(fan::start()).unwrap().as_secs() / PERIOD.as_secs();
    let mut shown = |frame: Frame| {
        worker.take(frame);
        let status = monitor.status();
        let Evaluated { last, not_since } = status.evaluated;
        let times = [read_at(&status), last, not_since].map(|time| time.map(which));
        (times, status.events_waiting, status.frames_refused)
    };
    let no = NotEvaluated::EngineRefused("no".to_owned());
    let shown = [
        shown(fan.frame_as_is()),
        shown(fan.frame(false, false)),
        shown(fan.frame(false, false)),
        shown(fan.frame(false, false)),
        shown(fan.frame(false, false)),
        shown(fan.frame(false, false)),
        shown(refused(&fan.frame(false, false), 9, no)),
    ];
    let expected = [
        // Not evaluated, and an event: it waits for its inputs, and then it says "restarted".
        ([Some(0), None, Some(0)], 1, 0),
        ([Some(1), None, Some(0)], 2, 0),
        // The same again is no event.
        ([Some(2), None, Some(0)], 2, 0),
        ([Some(3), None, Some(0)], 2, 0),
        // Evaluated, and an event. Then the same again.
        ([Some(4), Some(4), None], 3, 0),
        ([Some(5), Some(5), None], 3, 0),
        // One that the engine refuses is an event and is counted.
        ([Some(6), Some(5), Some(6)], 4, 1),
    ];
    assert_eq!(shown, expected);
}

#[test]
fn a_frame_for_whose_event_the_oldest_is_given_up_is_shown_with_that_loss() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    for frame in each_an_event(&mut fan, MOST_WAITING + 1) {
        worker.take(frame);
    }
    let status = worker.live.monitor().status();
    let counts = (status.events_waiting, status.events_lost);
    assert_eq!(counts, (MOST_WAITING, 1));
}

#[test]
fn while_the_store_fails_each_frame_is_shown_and_its_event_is_counted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.live.monitor();
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    for waiting in 1..=3 {
        let frame = each_an_event(&mut fan, 1).pop().unwrap();
        let expected = (Some(frame.read_at.civil()), waiting);
        worker.take(frame);
        let taken = monitor.status();
        assert!(worker.goes_on());
        let tried = monitor.status();
        assert_eq!(tried.last_error.as_ref().unwrap().error, StoreError::Busy);
        let shown = [taken, tried].map(|status| (read_at(&status), status.events_waiting));
        assert_eq!(shown, [expected; 2]);
    }
}

#[test]
fn while_the_store_hangs_a_frame_is_shown_and_its_event_is_counted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = patient(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (mut queue, recording) = start(recorder, ROOM, fan.clock());
    let monitor = recording.monitor();
    let frame = fan.frame_as_is();
    let expected = Some(frame.read_at.civil());
    let began = Instant::now();
    queue.deliver(frame);
    wait_until(|| read_at(&monitor.status()) == expected);
    let status = monitor.status();
    // The first try at the store is not over yet.
    assert!(began.elapsed() < BUSY_TIMEOUT);
    assert_eq!((status.events_waiting, status.last_error), (1, None));

    lock.execute_batch("ROLLBACK").unwrap();
    drop(queue);
    assert_eq!(recording.stop(), Ok(Stopped::default()));
    assert_eq!(
        (stored(&folder).len(), monitor.status().events_waiting),
        (1, 0)
    );
}

#[test]
fn nothing_is_shown_of_a_frame_that_the_thread_dies_of() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.live.monitor();
    // The defect: without a period nobody can work out what is missing before the second frame.
    let subject = worker.recorder.changes.subject().clone();
    worker.recorder.changes = Changes::new(subject, Duration::ZERO);
    worker.take(fan.frame_as_is());
    let second = fan.frame_as_is();
    let before = monitor.status();
    assert!(read_at(&before).is_some());
    let died = catch_unwind(AssertUnwindSafe(|| worker.take(second)));
    assert!(died.is_err());
    assert_eq!(monitor.status(), before);
    drop(worker);
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
}
