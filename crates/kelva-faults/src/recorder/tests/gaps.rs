//! Frames that never reach the recorder, because the queue was full while the disk was slow.
//!
//! The worker takes its steps on the thread of the test. A disk that is slow is a worker that takes none
//! while the scan thread goes on.

use proptest::prelude::*;

use super::stopped::{ends_in, stops};
use super::*;

const TWO: NonZeroUsize = NonZeroUsize::new(2).unwrap();

/// A rule that is clear and recorded, with room for two frames in its queue.
fn clear_with_room_for_two(folder: &Folder, fan: &mut Fan) -> (FrameQueue, Worker, Sender<Told>) {
    let (mut queue, mut worker, stop) = worker(recorder(folder), TWO, fan.clock());
    for frame in fan.until_clear() {
        queue.deliver(frame);
        catch_up(&mut worker);
    }
    assert_eq!(stored(folder).len(), 3);
    (queue, worker, stop)
}

/// Two frames for the queue, and nine that there is no room for: a fault comes and goes in them.
fn a_fault_that_nobody_sees(fan: &mut Fan) -> Vec<Frame> {
    let mut frames = fan.frames(2, false, false);
    frames.extend(fan.frames(6, true, false));
    frames.extend(fan.frames(3, true, true));
    let faults = frames.iter().filter(|frame| frame.answer == Answer::Fault);
    assert_eq!(faults.count(), 3);
    assert_eq!(frames.last().unwrap().answer, Answer::Clear);
    frames
}

#[test]
fn a_fault_that_comes_and_goes_in_dropped_frames_leaves_a_gap_in_the_file() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = clear_with_room_for_two(&folder, &mut fan);
    deliver(&mut queue, a_fault_that_nobody_sees(&mut fan));
    catch_up(&mut worker);
    for frame in fan.frames(4, true, true) {
        queue.deliver(frame);
        catch_up(&mut worker);
    }
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());

    let events = stored(&folder);
    let [.., before, after] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(events.len(), 4);
    // The rule says the same on both sides, and in the same run.
    for event in [&before.event, &after.event] {
        assert_eq!((&event.answer, event.run.number), (&Answer::Clear, 2));
    }
    assert_eq!(before.event.lost.frames, 0);
    assert_eq!(after.event.lost.frames, 9);
    // The event is the first frame after the gap.
    assert_eq!(after.event.due - before.event.due, PERIOD * 12);
}

#[test]
fn frames_that_are_dropped_at_the_very_end_are_reported_by_the_stop() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, worker, stop) = clear_with_room_for_two(&folder, &mut fan);
    deliver(&mut queue, a_fault_that_nobody_sees(&mut fan));
    drop(queue);
    let lost = Stopped {
        unstored: 0,
        frames_lost: 9,
    };
    assert_eq!(stops(worker, &stop), lost);
    let events = stored(&folder);
    assert!(events.iter().all(|stored| stored.event.lost.frames == 0));
    assert_eq!(ends_in(&folder)[0].1["frames_lost"], 9);
}

#[test]
fn a_gap_that_could_not_be_stored_is_reported_by_the_stop() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = clear_with_room_for_two(&folder, &mut fan);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    deliver(&mut queue, a_fault_that_nobody_sees(&mut fan));
    assert!(worker.goes_on());
    deliver(&mut queue, fan.frames(4, true, true));
    drop((queue, stop));
    let lost = Stopped {
        unstored: 1,
        frames_lost: 9 + 2,
    };
    assert_eq!(ends(worker), lost);
}

#[test]
fn a_disk_that_stalls_again_and_again_leaves_one_gap_for_each_time_that_it_recovers() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, _stop) = clear_with_room_for_two(&folder, &mut fan);
    let dropped = queue.status();
    let lock = other(&folder);
    for recovery in 1..=3 {
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        for _ in 0..50 {
            // Two get in and three do not.
            deliver(&mut queue, fan.frames(5, false, false));
            assert!(worker.goes_on());
            assert!(worker.recorder.held().waiting.len() <= 1);
        }
        lock.execute_batch("ROLLBACK").unwrap();
        queue.deliver(fan.frame(false, false));
        catch_up(&mut worker);
        let events = stored(&folder);
        assert_eq!(events.len(), 3 + recovery);
        assert_eq!(events.last().unwrap().event.lost.frames, 150);
    }
    assert_eq!(dropped.dropped(), 450);

    // When the rule says something else before the disk recovers, that event has the count.
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    deliver(&mut queue, fan.frames(5, false, false));
    assert!(worker.goes_on());
    for frame in fan.frames(4, true, false) {
        queue.deliver(frame);
        assert!(worker.goes_on());
    }
    lock.execute_batch("ROLLBACK").unwrap();
    catch_up(&mut worker);
    let events = stored(&folder);
    assert_eq!(events.len(), 7);
    let fault = &events[6].event;
    assert_eq!((&fault.answer, fault.lost.frames), (&Answer::Fault, 3));
}

#[test]
fn a_gap_between_two_refused_frames_is_an_event() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let reason = || NotEvaluated::EngineRefused("infinity".to_owned());
    let first = refused(&fan.frame(false, false), 1, reason());
    assert!(recorder.held().changes.take(first).is_some());
    let next = refused(&fan.frame(false, false), 2, reason());
    assert!(recorder.held().changes.take(next).is_none());
    // The rule may have had an answer in here.
    let _dropped = fan.frames(4, false, false);
    let after = refused(&fan.frame(false, false), 7, reason());
    let after = recorder.held().changes.take(after).unwrap();
    assert!(after.is_only_a_gap);
    assert_eq!((after.event.lost.frames, after.event.refused), (4, 2));
}

#[test]
fn once_the_storage_works_again_a_long_queue_loses_nothing() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    deliver(&mut queue, each_an_event(&mut fan, 1));
    assert!(worker.goes_on());
    assert!(worker.storage_fails);
    lock.execute_batch("ROLLBACK").unwrap();
    catch_up(&mut worker);

    let count = MOST_WAITING * 2 + 7;
    deliver(&mut queue, each_an_event(&mut fan, count));
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());
    assert_eq!(stored(&folder).len(), count + 1);
}

#[test]
fn a_stop_whose_first_try_fails_counts_what_is_still_in_the_queue() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, worker, stop) = worker(recorder(&folder), ROOM, fan.clock());
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    // More than it keeps, so that the first look at the queue leaves some in it.
    let count = MOST_WAITING + 40;
    deliver(&mut queue, each_an_event(&mut fan, count));
    drop((queue, stop));
    let lost = Stopped {
        unstored: count as u64,
        frames_lost: 0,
    };
    assert_eq!(ends(worker), lost);
}

/// What can happen to a recorder between two frames, and the frames.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// The scan thread runs a frame with this command and status, and this out of service flag.
    Frame(bool, bool, bool),
    /// The recorder gets to look at its queue.
    Look,
    /// Another connection begins or ends to keep the file locked.
    Lock(bool),
}

fn any_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        // Mostly a fan that is off, and often one that does not start.
        4 => Just(Step::Frame(false, false, false)),
        6 => Just(Step::Frame(true, false, false)),
        1 => any::<(bool, bool, bool)>().prop_map(|(on, runs, flag)| Step::Frame(on, runs, flag)),
        4 => Just(Step::Look),
        1 => any::<bool>().prop_map(Step::Lock),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Whatever the disk does, the file and the stop together tell what became of every frame.
    #[test]
    fn every_frame_is_told_of_or_is_counted_where_it_is_missing(
        steps in prop::collection::vec(any_step(), 1..120),
    ) {
        let folder = Folder::new();
        let mut fan = Fan::new();
        let (mut queue, mut worker, stop) = worker(recorder(&folder), TWO, fan.clock());
        let status = queue.status();
        let lock = other(&folder);
        let mut is_locked = false;
        let mut recorded = Vec::new();
        let mut dropped = Vec::new();
        let mut zero = None;
        for step in steps {
            match step {
                Step::Frame(command, runs, out_of_service) => {
                    let flags = out_of_service.then_some(DeviceFlags {
                        out_of_service: true,
                        ..DeviceFlags::default()
                    });
                    fan.take(STATUS, runs, flags);
                    let frame = fan.frame_with_status_as_is(command);
                    let zero = *zero.get_or_insert(frame.run.origin);
                    let due = frame.due.checked_duration_since(zero).unwrap();
                    let before = status.dropped();
                    queue.deliver(frame.clone());
                    if status.dropped() == before {
                        recorded.push((due, frame));
                    } else {
                        dropped.push(due);
                    }
                }
                Step::Look => {
                    worker.goes_on();
                }
                Step::Lock(lock_it) if lock_it != is_locked => {
                    let statement = if lock_it { "BEGIN IMMEDIATE" } else { "ROLLBACK" };
                    lock.execute_batch(statement).unwrap();
                    is_locked = lock_it;
                }
                Step::Lock(_) => {}
            }
        }
        if is_locked {
            lock.execute_batch("ROLLBACK").unwrap();
        }
        drop(queue);
        let stopped = stops(worker, &stop);
        prop_assert_eq!(stopped.unstored, 0);
        let events: Vec<_> = stored(&folder).into_iter().map(|stored| stored.event).collect();

        // Every event says exactly how many frames are missing between the one before and itself.
        let mut from = None;
        for event in &events {
            let missing = dropped.iter().filter(|&&due| Some(due) > from && due < event.due);
            prop_assert_eq!(event.lost.frames, missing.count() as u64);
            from = Some(event.due);
        }
        let at_the_end = dropped.iter().filter(|&&due| Some(due) > from).count() as u64;
        prop_assert_eq!(stopped.frames_lost, at_the_end);
        // Without a frame there is no event, and then no entry of the stop.
        let ends: Vec<_> = ends_in(&folder).into_iter().map(|(_, end)| end["frames_lost"].clone()).collect();
        let expected = (!events.is_empty()).then_some(at_the_end);
        prop_assert_eq!(ends, Vec::from_iter(expected));
        // Every frame that was recorded says what the last event up to it says.
        for (due, frame) in &recorded {
            let event = events.iter().rfind(|event| event.due <= *due).unwrap();
            prop_assert_eq!(&event.answer, &frame.answer);
            prop_assert_eq!(event.run.number, frame.run.number);
            prop_assert_eq!(event.out_of_service_input, frame.out_of_service_input);
        }
    }
}

/// What a rule does that waits for its stored state, when the clock is set right between two instants. The frame after that
/// can be dropped as well.
#[test]
fn an_instant_that_a_rule_left_out_is_no_lost_frame_and_one_that_was_dropped_beside_it_is() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let recorder = recorder(&folder);
    let lost = |frame| {
        let change = recorder.held().changes.take(frame).unwrap();
        change.event.lost.frames
    };
    assert_eq!(lost(fan.frame(false, false)), 0);
    for dropped in [0, 1] {
        fan.clock.advance(PERIOD * (1 + dropped));
        let mut frame = fan.frame(false, false);
        assert_eq!(frame.skipped, 1 + u64::from(dropped));
        (frame.left_out, frame.skipped) = (1, 0);
        assert_eq!(lost(frame), u64::from(dropped));
    }
}
