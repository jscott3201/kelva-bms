//! Events of a made-up rule with so many inputs that the journal has no room for one. No rule of the library is like that.

use std::time::UNIX_EPOCH;

use super::log::Log;
use super::stopped::{ends_in, stops};
use super::*;

const RULE: &str = "MADE-UP-0001";

/// A recorder of that rule, in its first session.
fn made_up(folder: &Folder) -> Recorder {
    let mut recorder = recorder(folder);
    let subject = Subject {
        rule: RULE.to_owned(),
        ..subject(&recorder)
    };
    let clock = SimulatedClock::starting_at(fan::start()).clock();
    recorder.held().changes = Changes::new(subject.clone(), PERIOD, stamps(clock));
    recorder.learn_the_session(&subject).unwrap();
    recorder
}

/// The frame with four hundred inputs, whose event has about forty kilobytes.
fn too_long(mut frame: Frame) -> Frame {
    let input = frame.inputs[0].clone();
    frame.inputs = vec![input; 400];
    frame
}

#[test]
fn an_event_that_is_too_long_is_in_the_log_with_its_rule_and_the_ones_behind_it_are_stored() {
    let (log, _guard) = Log::new();
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(made_up(&folder), ROOM, fan.clock());
    let monitor = worker.monitor();
    // Two that follow each other, and a record that is lost before them, with the frame that was missed before it.
    let mut frames = each_an_event(&mut fan, 5);
    for place in [2, 3] {
        frames[place] = too_long(frames[place].clone());
    }
    frames.remove(1);
    deliver(&mut queue, frames);
    catch_up(&mut worker);

    let events = stored(&folder);
    let lost: Vec<_> = events.iter().map(|stored| stored.event.lost).collect();
    let [none, both] = [(0, 0), (2, 2)].map(|(frames, events)| Lost { frames, events });
    assert_eq!(lost, [none, both]);
    assert!(
        events
            .iter()
            .all(|stored| stored.event.subject.rule == RULE)
    );
    assert!(
        super::late::entries(&folder)
            .iter()
            .all(|(_, is_late)| !is_late)
    );
    let status = monitor.status();
    assert_eq!((status.events_waiting, status.events_lost), (0, 2));
    // The storage works.
    assert_eq!(status.last_error, None);
    let expected = format!(
        "ERROR a fault event cannot be stored and is given up error={} rule=\"{RULE}\" equipment={} answer=\"not_evaluated\"",
        StoreError::TooMuch,
        equipment(1)
    );
    let lines = log.lines();
    let errors: Vec<_> = lines
        .iter()
        .filter(|line| line.starts_with("ERROR"))
        .collect();
    assert_eq!(errors, [&expected, &expected], "{lines:#?}");
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());
}

#[test]
fn an_event_that_is_too_long_with_none_behind_it_is_told_by_the_next_one_or_by_the_stop() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    for is_followed in [true, false] {
        let (mut queue, mut worker, stop) = worker(made_up(&folder), ROOM, fan.clock());
        let mut frames = each_an_event(&mut fan, 3);
        let no = NotEvaluated::EngineRefused("no".to_owned());
        frames[2] = too_long(refused(&frames[2], 1, no));
        // The record of this one is lost, with the frame that was missed before it.
        frames.remove(1);
        deliver(&mut queue, frames);
        catch_up(&mut worker);
        let before = stored(&folder).len();
        if is_followed {
            deliver(&mut queue, each_an_event(&mut fan, 1));
            catch_up(&mut worker);
        }
        drop(queue);
        let stopped = stops(worker, &stop);
        let events = stored(&folder);
        let (_, end) = ends_in(&folder).pop().unwrap();
        let of_the_end =
            ["events_lost", "frames_lost", "frames_refused"].map(|it| end[it].as_u64());
        if is_followed {
            assert_eq!((events.len(), stopped), (before + 1, Stopped::default()));
            assert_eq!(of_the_end, [Some(0); 3]);
            let event = &events[before].event;
            let lost = Lost {
                frames: 2,
                events: 1,
            };
            assert_eq!((event.lost, event.refused), (lost, 1));
        } else {
            assert_eq!(events.len(), before);
            let lost = Stopped {
                unstored: 1,
                frames_lost: 2,
            };
            assert_eq!(stopped, lost);
            assert_eq!(of_the_end, [Some(1), Some(2), Some(1)]);
        }
    }
}

/// It was the only one that waited, so there is nothing left that a try could store.
#[test]
fn the_storage_no_longer_fails_once_the_last_event_that_waited_is_given_up_as_too_long() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = made_up(&folder);
    let frame = too_long(each_an_event(&mut fan, 1).remove(0));
    let change = recorder.held().changes.take(frame).unwrap();
    recorder.held().keep(change);
    recorder
        .held()
        .has_tried(Some(&Err(StoreError::Busy)), false, UNIX_EPOCH);
    let monitor = recorder.turn.backlog.monitor();
    let stands = || {
        let status = monitor.status();
        (
            status.storage_fails,
            status.events_waiting,
            status.events_lost,
        )
    };
    assert_eq!(stands(), (true, 1, 0));
    assert_eq!(recorder.store_next(), None);
    assert_eq!(stands(), (false, 0, 1));
}

#[test]
fn an_event_that_is_too_long_does_not_hide_that_the_storage_fails() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = made_up(&folder);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut frames = each_an_event(&mut fan, 3);
    frames[1] = too_long(frames[1].clone());
    for frame in frames {
        let change = recorder.held().changes.take(frame).unwrap();
        recorder.held().keep(change);
    }
    assert_eq!(recorder.store_next(), Some(Err(StoreError::Busy)));
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert_eq!(recorder.store_next(), None);
    let is_late = super::late::entries(&folder).into_iter().map(|(_, it)| it);
    assert!(is_late.eq([true, true]));
}
