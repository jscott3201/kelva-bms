//! What a monitor shows of a frame, and that it shows all of it at the same moment.
//!
//! Most of these take a frame into a recorder without its thread, so nothing runs between the frame and the look at the
//! monitor.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::event::Evaluated;

/// When the frame was read that the monitor shows, however long ago that is.
fn read_at(status: &Status) -> Option<SystemTime> {
    match status.now {
        Now::Says { read_at, .. } | Now::Unknown(Unknown::Silent { since: read_at }) => {
            Some(read_at)
        }
        Now::Unknown(_) => None,
    }
}

#[test]
fn a_frame_is_shown_together_with_its_event_and_with_when_the_rule_last_answered() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    // Which frame it was, from its time.
    let which =
        |time: SystemTime| time.duration_since(fan::start()).unwrap().as_secs() / PERIOD.as_secs();
    let shown = |frame: Frame| {
        worker.held().take(frame);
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

/// A frame that is told in two steps is found nearly always and not every time: the look has to fall between the two. A
/// recorder that tells it in one is never found.
#[test]
fn whoever_looks_all_the_time_sees_no_frame_without_its_event() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    let frames = each_an_event(&mut fan, 3000);
    let times: Vec<_> = frames.iter().map(|frame| frame.read_at.civil()).collect();
    thread::scope(|scope| {
        scope.spawn(|| {
            let began = Instant::now();
            loop {
                assert!(began.elapsed() < Duration::from_secs(30));
                let status = monitor.status();
                let Some(at) = read_at(&status) else { continue };
                // Nothing is stored, so each event up to this frame waits or is given up.
                let events = times.partition_point(|time| *time <= at) as u64;
                assert_eq!(status.events_waiting as u64 + status.events_lost, events);
                if events == 3000 {
                    return;
                }
            }
        });
        for frame in frames {
            worker.held().take(frame);
        }
    });
}

#[test]
fn a_frame_for_whose_event_the_oldest_is_given_up_is_shown_with_that_loss() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    for frame in each_an_event(&mut fan, MOST_WAITING + 1) {
        worker.held().take(frame);
    }
    let status = worker.monitor().status();
    let counts = (status.events_waiting, status.events_lost);
    assert_eq!(counts, (MOST_WAITING, 1));
}

#[test]
fn while_the_store_fails_each_frame_is_shown_and_its_event_is_counted() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, mut worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    for waiting in 1..=3 {
        let frame = each_an_event(&mut fan, 1).pop().unwrap();
        let expected = (Some(frame.read_at.civil()), waiting);
        worker.held().take(frame);
        let taken = monitor.status();
        assert!(worker.goes_on());
        let tried = monitor.status();
        assert_eq!(tried.last_error.as_ref().unwrap().error, StoreError::Busy);
        assert_eq!(
            (taken.storage_fails, tried.storage_fails),
            (waiting > 1, true)
        );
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
fn while_the_store_hangs_the_end_of_the_frames_is_shown() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = patient(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (mut queue, worker, stop) = worker(recorder, ROOM, fan.clock());
    let monitor = worker.monitor();
    queue.deliver(fan.frame_as_is());
    // The scan thread is gone.
    drop(queue);
    let began = Instant::now();
    let thread = thread::spawn(move || ends(worker));
    wait_until(|| monitor.status().now == Now::Unknown(Unknown::Ended));
    // The first try at the store is not over yet.
    assert!(began.elapsed() < BUSY_TIMEOUT);
    assert_eq!(monitor.status().events_waiting, 1);

    lock.execute_batch("ROLLBACK").unwrap();
    drop(stop);
    assert_eq!(thread.join().unwrap(), Stopped::default());
}

#[test]
fn nothing_is_shown_of_a_frame_that_the_thread_dies_of() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (_queue, worker, _stop) = worker(recorder(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    // The defect: without a period nobody can work out what is missing before the second frame.
    let subject = subject(&worker.recorder);
    worker.recorder.held().changes = Changes::new(subject, Duration::ZERO, stamps(fan.clock()));
    worker.held().take(fan.frame_as_is());
    let second = fan.frame_as_is();
    let before = monitor.status();
    assert!(read_at(&before).is_some());
    let died = catch_unwind(AssertUnwindSafe(|| worker.held().take(second)));
    assert!(died.is_err());
    assert_eq!(monitor.status(), before);
    drop(worker);
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
}
