//! A restart of the node, and what is known after it.

use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::supervision::Heartbeat;
use kelva_faults::event::{Evaluated, StoredEvent};
use kelva_faults::reader::EventReader;
use kelva_faults::recorder::{Now, Unknown};
use kelva_runtime::frame::{Answer, HoldCause, NotEvaluated};
use kelva_runtime::scan::ScanPool;
use kelva_runtime::sink::FrameSink;
use rusqlite::Connection;

use crate::fan::{Fan, Folder, PERIOD, RESTARTED, STATUS, equipment, start, warming};
use crate::support::{record, start as start_recording, stored, wait_until};

#[test]
fn the_events_survive_a_restart_and_the_numbers_go_on() {
    let folder = Folder::new();
    let file = folder.file();
    let mut fan = Fan::new();
    record(&file, &fan.trip_and_clear(), fan.clock());
    let before = stored(&file);
    let mut fan = Fan::new();
    record(&file, &fan.until_clear(), fan.clock());

    let after = stored(&file);
    assert_eq!(after[..5], before);
    let numbers: Vec<_> = after
        .iter()
        .map(|stored| (stored.sequence, stored.event.session))
        .collect();
    assert_eq!(
        numbers,
        [
            (1, 1),
            (2, 1),
            (3, 1),
            (4, 1),
            (5, 1),
            // The stop has one between them.
            (7, 2),
            (8, 2),
            (9, 2)
        ]
    );
}

#[test]
fn the_first_frame_after_a_restart_is_an_event_also_when_it_says_the_same() {
    // Each of them on both sides of a restart of the recorder: the very same answer, reason and run.
    let mut fan = Fan::new();
    let frames = fan.trip_and_clear();
    for number in [0, 1, 4, 8, 12] {
        let folder = Folder::new();
        let frame = frames[number].clone();
        let one = [frame.clone()];
        record(&folder.file(), &one, fan.clock());
        record(&folder.file(), &one, fan.clock());
        let events = stored(&folder.file());
        let [before, after] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!((before.event.session, after.event.session), (1, 2));
        assert_eq!(before.event.answer, frame.answer);
        assert_eq!(after.event.answer, frame.answer);
    }
}

/// What the disk holds when the power goes, with the recorder still running.
fn as_after_a_power_cut(file: &Path, copy: &Path) {
    for end in ["", "-wal"] {
        let name = |file: &Path| format!("{}{end}", file.display());
        fs::copy(name(file), name(copy)).unwrap();
    }
}

#[test]
fn events_are_on_the_disk_without_any_orderly_stop() {
    let (folder, left) = (Folder::new(), Folder::new());
    let mut fan = Fan::new();
    let (mut queue, recording) = start_recording(&folder.file(), equipment(1), fan.clock());
    for frame in fan.trip_and_clear() {
        queue.deliver(frame);
    }
    let monitor = recording.monitor();
    wait_until(|| {
        let status = monitor.status();
        matches!(
            status.now,
            Now::Says {
                answer: Answer::Clear,
                ..
            }
        ) && status.events_waiting == 0
            && stored(&folder.file()).len() == 5
    });
    as_after_a_power_cut(&folder.file(), &left.file());
    let expected = stored(&folder.file());
    drop((queue, recording));

    assert_eq!(stored(&left.file()), expected);
    let mut fan = Fan::new();
    record(&left.file(), &[fan.frame_as_is()], fan.clock());
    let next = stored(&left.file()).pop().unwrap();
    assert_eq!((next.sequence, next.event.session), (6, 2));
    assert_eq!(next.event.answer, warming(STATUS, HoldCause::NeverRead));
}

#[test]
fn after_a_restart_the_last_event_is_not_what_the_rule_says_now() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    record(&folder.file(), &fan.until_clear(), fan.clock());
    assert_eq!(
        stored(&folder.file()).pop().unwrap().event.answer,
        Answer::Clear
    );

    let (mut queue, recording) = start_recording(&folder.file(), equipment(1), fan.clock());
    let monitor = recording.monitor();
    let status = monitor.status();
    assert_eq!(status.now, Now::Unknown(Unknown::NoFrameYet));
    assert_eq!(status.session, Some(2));

    let mut fan = Fan::new();
    queue.deliver(fan.frame_as_is());
    drop(queue);
    let _ = recording.stop().unwrap();
    // The recording is over. Its monitor is still there and knows nothing.
    assert_eq!(monitor.status().now, Now::Unknown(Unknown::Ended));
}

/// The recorder has stopped in order, or the power has gone. The rule is clear for a long time after its last event, and
/// says nothing new meanwhile.
#[test]
fn when_a_rule_last_gave_an_answer_is_known_exactly_after_a_stop_and_never_newer_than_it_was_after_a_kill()
 {
    for is_killed in [false, true] {
        let (folder, left) = (Folder::new(), Folder::new());
        let mut fan = Fan::new();
        let mut frames = fan.until_clear();
        frames.extend(fan.frames(1000, false, false));
        let (mut queue, recording) = start_recording(&folder.file(), equipment(1), fan.clock());
        let last_frame = frames.last().unwrap().read_at.civil();
        for frame in frames {
            queue.deliver(frame);
        }
        let monitor = recording.monitor();
        wait_until(|| monitor.status().evaluated.last == Some(last_frame));
        wait_until(|| stored(&folder.file()).len() == 3);
        if is_killed {
            as_after_a_power_cut(&folder.file(), &left.file());
        }
        drop(queue);
        let _ = recording.stop().unwrap();
        let file = if is_killed {
            left.file()
        } else {
            folder.file()
        };

        let became_clear = start() + PERIOD * 4;
        let last = stored(&file).pop().unwrap().event;
        assert_eq!(
            (last.read_at, last.evaluated.last),
            (became_clear, Some(became_clear))
        );
        let known = if is_killed { became_clear } else { last_frame };

        // An hour later the node is back and the rule warms up. Twice.
        for restart in 1..=2 {
            fan.clock.advance(PERIOD * 720);
            let mut again = Fan::new();
            again.clock.set_civil(fan.clock().now().civil());
            let first = again.frame_as_is();
            // One more start, and it stops before a frame comes.
            let (queue, recording) = start_recording(&file, equipment(1), again.clock());
            let before_any_frame = recording.monitor().status().evaluated;
            assert_eq!(before_any_frame.last, Some(known));
            drop(queue);
            let _ = recording.stop().unwrap();

            record(&file, std::slice::from_ref(&first), again.clock());
            let event = stored(&file).pop().unwrap().event;
            assert!(matches!(
                event.answer,
                Answer::NotEvaluated(NotEvaluated::NotRunning(_))
            ));
            assert_eq!(event.evaluated.last, Some(known));
            // The second restart finds a rule that had no answer, and that goes on.
            let not_since = event.evaluated.not_since.unwrap();
            let since_first = first
                .read_at
                .civil()
                .duration_since(not_since)
                .unwrap()
                .as_secs();
            assert_eq!(since_first, (restart - 1) * 3600);
        }
    }
}

#[test]
fn when_a_rule_last_gave_an_answer_goes_on_with_every_frame_and_into_the_event_that_ends_it() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, recording) = start_recording(&folder.file(), equipment(1), fan.clock());
    let monitor = recording.monitor();
    assert_eq!(monitor.status().evaluated, Evaluated::default());
    for frame in fan.until_clear() {
        queue.deliver(frame);
    }
    let clear = fan.frames(100, false, false);
    let last_clear = clear.last().unwrap().read_at.civil();
    for frame in clear {
        queue.deliver(frame);
    }
    let answering = Evaluated {
        last: Some(last_clear),
        not_since: None,
    };
    wait_until(|| monitor.status().evaluated == answering);

    fan.clock.advance(PERIOD);
    let fresh = fan.frames(2, false, false);
    let stopped_at = fresh[0].read_at.civil();
    for frame in fresh {
        queue.deliver(frame);
    }
    drop(queue);
    let _ = recording.stop().unwrap();
    let event = stored(&folder.file()).pop().unwrap().event;
    assert_eq!(event.answer, RESTARTED);
    let expected = Evaluated {
        last: Some(last_clear),
        not_since: Some(stopped_at),
    };
    assert_eq!(event.evaluated, expected);
    assert_eq!(monitor.status().evaluated, expected);
}

/// Both threads, as the node has them.
#[test]
fn a_node_that_stops_in_order_stores_the_last_frame_and_shows_no_answer_after_it() {
    let folder = Folder::new();
    let fan = Fan::new();
    let clock = fan.clock();
    let (queue, recording) = start_recording(&folder.file(), equipment(1), clock.clone());
    let monitor = recording.monitor();
    let (one, trust) = (NonZeroUsize::MIN, SimulatedTrust::untrusted().trust());
    let scan = ScanPool::start(one, &fan.latest, &clock, &trust, Heartbeat::default);
    let mut scan = scan.unwrap();
    scan.add(equipment(1), fan.instance, queue).unwrap();
    wait_until(|| matches!(monitor.status().now, Now::Says { .. }));

    scan.stop().unwrap();
    wait_until(|| monitor.status().now == Now::Unknown(Unknown::Ended));
    assert_eq!(recording.stop().unwrap().unstored, 0);
    let events = stored(&folder.file());
    assert_eq!(events.len(), 1);
    let expected = warming(STATUS, HoldCause::NeverRead);
    assert_eq!(events[0].event.answer, expected);
}

/// Somebody took the row of state away by hand, so the next session has the number of the first one again.
#[test]
fn sessions_that_begin_at_1_again_lose_no_event_and_whoever_reads_gets_each_of_them_in_order() {
    let folder = Folder::new();
    let file = folder.file();
    for _ in 0..2 {
        let mut fan = Fan::new();
        record(&file, &fan.trip_and_clear(), fan.clock());
    }
    let before = stored(&file);
    let reader = EventReader::open(&file).unwrap();
    let last = before.last().unwrap().sequence;
    let other = Connection::open(&file).unwrap();
    other
        .execute_batch("DELETE FROM faults_newest_event")
        .unwrap();

    // The same frames once more, with the same due times as those of the first session.
    let mut fan = Fan::new();
    record(&file, &fan.trip_and_clear(), fan.clock());
    let after = stored(&file);
    assert_eq!(after[..before.len()], before);
    let session = |stored: &StoredEvent| stored.event.session;
    let new = &after[before.len()..];
    let first = &before[..before.len() / 2];
    assert_eq!((new.len(), session(&new[0])), (first.len(), 1));
    assert_eq!(session(before.last().unwrap()), 2);
    for (new, first) in new.iter().zip(first) {
        let place = |stored: &StoredEvent| (session(stored), stored.event.due);
        assert_eq!(place(new), place(first));
        // The stop before it has one more.
        assert_eq!(new.sequence, first.sequence + last + 1);
    }
    // Nobody knows any more when the rule was evaluated before.
    assert_eq!(new[0].event.evaluated.last, None);
    // Whoever was at the end gets the new ones and nothing else, and the newest of all is the last of them.
    let page = reader.after(last, NonZeroUsize::MAX).unwrap();
    assert_eq!(page.events, new);
    assert_eq!(reader.latest().unwrap(), new[new.len() - 1..]);
}
