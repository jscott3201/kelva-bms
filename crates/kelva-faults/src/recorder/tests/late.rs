//! Which entries say that they were recorded late, and that each has the time at which its event was found.

use super::generation::{is_refused_at_open, meets_a_held_store};
use super::*;

/// A recorder whose stamps are of the clock of `fan`.
fn of(folder: &Folder, fan: &Fan) -> Recorder {
    let store = folder.store();
    let mut recorder = super::open(&store).unwrap();
    recorder.held().changes.has_stamps(stamps(fan.clock()));
    recorder
        .writer
        .at_the_store(|store| store.wait_at_most(SHORT));
    recorder
}

/// Finds an event, as long after the last one as a frame that is an event takes. Gives the time at which it does.
fn find(recorder: &mut Recorder, fan: &mut Fan) -> SystemTime {
    let frame = each_an_event(fan, 1).pop().unwrap();
    let change = recorder.held().changes.take(frame).unwrap();
    recorder.held().keep(change);
    fan.clock().now().civil()
}

/// Of each entry: when it was found, and whether it says that it was recorded late.
pub(super) fn entries(folder: &Folder) -> Vec<(SystemTime, bool)> {
    let file = other(folder);
    let find = "SELECT at_utc_us, recorded_late FROM base_journal ORDER BY sequence";
    let mut find = file.prepare(find).unwrap();
    let rows = find.query_map([], |row| {
        let at = crate::journal::time_from_micros(row.get(0)?);
        Ok((at.unwrap(), row.get(1)?))
    });
    rows.unwrap().map(Result::unwrap).collect()
}

#[test]
fn an_event_that_is_stored_at_its_first_try_is_not_late_also_after_a_moment_in_the_queue() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = of(&folder, &fan);
    let found = [(); 3].map(|()| find(&mut recorder, &mut fan));
    fan.clock.advance(PERIOD);
    while recorder.store_next().is_some() {}
    assert_eq!(entries(&folder), found.map(|at| (at, false)));
}

#[test]
fn an_event_that_was_refused_first_and_the_ones_that_waited_behind_it_are_late_with_the_time_they_were_found()
 {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = of(&folder, &fan);
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    // The second one is there already when the first is refused, and the third comes after that.
    let first = find(&mut recorder, &mut fan);
    let second = find(&mut recorder, &mut fan);
    assert_eq!(recorder.store_next(), Some(Err(StoreError::Busy)));
    let third = find(&mut recorder, &mut fan);
    fan.clock.advance(PERIOD * 100);
    assert_eq!(recorder.store_next(), Some(Err(StoreError::Busy)));
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(recorder.store_next(), Some(Ok(())));
    // The one that was refused is stored now, so this one waits for nothing but its turn.
    let fourth = find(&mut recorder, &mut fan);
    while recorder.store_next().is_some() {}
    let fifth = find(&mut recorder, &mut fan);
    assert_eq!(recorder.store_next(), Some(Ok(())));
    let expected = [
        (first, true),
        (second, true),
        (third, true),
        (fourth, false),
        (fifth, false),
    ];
    assert_eq!(entries(&folder), expected);
}

#[test]
fn an_event_that_waits_for_the_generation_or_the_session_of_its_recorder_is_late() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    drop(recorder(&folder));
    let (lock, mut waits) = meets_a_held_store(&folder);
    let subject = subject(&waits);
    waits.held().changes = Changes::new(subject, PERIOD, stamps(fan.clock()));
    let late = find(&mut waits, &mut fan);
    lock.execute_batch("ROLLBACK").unwrap();
    waits.writer.pass_over_the_pause();
    // The session is learnt, and the event is stored after that.
    assert_eq!(waits.store_next(), Some(Ok(())));
    assert_eq!(waits.held().waiting.len(), 1);
    while waits.store_next().is_some() {}
    let next = find(&mut waits, &mut fan);
    while waits.store_next().is_some() {}
    assert_eq!(entries(&folder), [(late, true), (next, false)]);
}

/// The try that failed is that of the opening itself.
#[test]
fn an_event_that_is_found_before_the_first_try_after_a_failed_opening_is_late() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    drop(recorder(&folder));
    let mut waits = is_refused_at_open(&folder);
    let _found = find(&mut waits, &mut fan);
    assert!(waits.held().waiting[0].is_late);
}

#[test]
fn an_event_of_a_recorder_that_was_replaced_is_late_from_its_first_try_on() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut first = of(&folder, &fan);
    let _second = of(&folder, &fan);
    find(&mut first, &mut fan);
    assert_eq!(first.store_next(), Some(Err(StoreError::Replaced)));
    find(&mut first, &mut fan);
    assert!(first.held().waiting.iter().all(|change| change.is_late));
}

/// The first try had stored it, and nobody was told.
#[test]
fn an_event_that_a_second_try_finds_stored_keeps_the_mark_and_the_time_of_the_first() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = of(&folder, &fan);
    let found = find(&mut recorder, &mut fan);
    let first_try = change_of_the_oldest(&recorder);
    assert_eq!(
        recorder
            .writer
            .at_the_store(|store| store.change(&first_try)),
        Ok(Done::Stored(Some(1)))
    );
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(recorder.store_next(), Some(Err(StoreError::Busy)));
    lock.execute_batch("ROLLBACK").unwrap();
    assert!(recorder.held().waiting[0].is_late);
    assert_eq!(recorder.store_next(), Some(Ok(())));
    assert_eq!(entries(&folder), [(found, false)]);
}

#[test]
fn an_event_that_tells_of_the_gap_before_it_as_well_has_its_own_time() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut recorder = of(&folder, &fan);
    let mut take_after = |recorder: &mut Recorder, dropped| {
        let _dropped = fan.frames(dropped, false, false);
        let change = recorder
            .held()
            .changes
            .take(fan.frame(false, false))
            .unwrap();
        recorder.held().keep(change);
        fan.clock().now().civil()
    };
    let first = take_after(&mut recorder, 4);
    assert_eq!(recorder.store_next(), Some(Ok(())));
    let gap = take_after(&mut recorder, 5);
    let next = take_after(&mut recorder, 6);
    assert_ne!(gap, next);
    while recorder.store_next().is_some() {}
    assert_eq!(entries(&folder), [(first, false), (next, false)]);
}

#[test]
fn a_rule_that_the_engine_refuses_for_an_hour_has_one_entry_and_the_next_one_has_the_count() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let (mut queue, mut worker, stop) = worker(of(&folder, &fan), ROOM, fan.clock());
    let mut frames = fan.until_clear();
    let clear = frames.last().unwrap().clone();
    let infinity = || NotEvaluated::EngineRefused("infinity".to_owned());
    for run in 0..720 {
        // The engine refuses it when it is due, a run of its own each time.
        let mut frame = refused(&fan.frame(false, false), 10 + run, infinity());
        frame.skipped = 0;
        frames.push(frame);
    }
    frames.push(fan.frame(false, false));
    deliver(&mut queue, frames);
    catch_up(&mut worker);
    drop((queue, stop));
    assert_eq!(ends(worker), Stopped::default());
    let events = stored(&folder);
    let told: Vec<_> = { events.iter() }
        .map(|stored| (stored.event.answer.clone(), stored.event.refused))
        .collect();
    assert_eq!(told.len(), 5);
    let expected = [
        (clear.answer, 0),
        (Answer::NotEvaluated(infinity()), 1),
        (Answer::Clear, 719),
    ];
    assert_eq!(told[2..], expected);
    assert_eq!(entries(&folder).len(), 5);
}
