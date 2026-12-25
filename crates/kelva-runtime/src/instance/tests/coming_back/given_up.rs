//! A stored state that is of no use, and one whose engine fails before it has had an accepted frame.

use kelva_base::store::StoreError;
use kelva_base::supervision::Heartbeat;

use super::super::losses::held;
use super::super::parked::stays_parked;
use super::super::wrong_shape::{MISFITS, stand_in};
use super::*;
use crate::loader::Loader;
use crate::tests::made_up_rule::another_revision;

/// A fresh start because the engine could not go on from the state, in the next run of an instance.
const REFUSED: (&str, Option<Duration>) = ("refused_by_engine", None);

fn is_refused(frame: &Frame) -> bool {
    matches!(
        frame.answer,
        Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
    )
}

fn parked(frame: &Frame) -> bool {
    frame.answer
        == Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(
            Parked::Panicked,
        )))
}

/// Nothing has counted towards parking yet: the next panic costs one engine, and only the one after it parks the rule.
#[track_caller]
fn has_two_panics_left(back: &mut Back) {
    back.faults().panic_at(&[Place::Frame]);
    assert_eq!(back.next().unwrap().answer, LOADING);
    back.book.work_off();
    let fresh = back.next().unwrap();
    assert_eq!((fresh.run.cause, told(&fresh)), (RunStart::Panicked, 0.0));
    back.faults().panic_at(&[Place::Frame]);
    assert!(parked(&back.next().unwrap()));
}

/// An instance whose first instant is one that can have the state, and whose engine has it.
fn restored() -> Back {
    let back = Stopped::of_five_minutes().rebooted_after(SECOND * 300);
    back.loaded()
}

#[test]
fn a_start_that_finds_no_good_snapshot_says_why_and_begins_afresh() {
    let refusals = [
        (Refusal::NoSnapshot, "no_snapshot"),
        (Refusal::Unreadable(StoreError::Busy), "damaged"),
        (Refusal::TooLong(usize::MAX), "damaged"),
        (Refusal::Altered, "damaged"),
        (Refusal::NotTheLastStop(3), "not_the_last_stop"),
        (
            Refusal::OtherEngineVersion("0".to_owned()),
            "other_engine_version",
        ),
        (Refusal::OtherInstance, "other_instance"),
    ];
    for (why, code) in refusals {
        let found = Found {
            snapshot: Err(why),
            boot: BootId::new(BOOT).unwrap(),
        };
        let mut back = Back::start(Table::new(), Table::bound, found, None).loaded();
        assert_eq!(says(back.next()), (RunStart::Load, 0, 0.0, code, None));
    }
}

/// The same for the snapshot of a rule of this class, which would be good for another one, and when it has none.
#[test]
fn a_rule_that_counts_starts_fresh_however_short_the_stop_was() {
    let counts = |table: &Table| {
        let mut rule = table.bound();
        rule.restart_class = RestartClass::Counter;
        rule
    };
    let mut stopped = Stopped::after(3);
    stopped.binds = counts;
    let mut back = stopped.back_after(PERIOD).loaded();
    let fresh = (RunStart::Load, 0, 0.0, "class_starts_fresh", None);
    assert_eq!(says(back.next()), fresh);
    let nothing = Found {
        snapshot: Err(Refusal::NoSnapshot),
        boot: BootId::new(BOOT).unwrap(),
    };
    let mut back = Back::start(Table::new(), counts, nothing, None).loaded();
    assert_eq!(says(back.next()), fresh);
}

/// No node writes a frame at such a time.
#[test]
fn a_state_from_between_two_instants_of_its_program_is_damaged() {
    let stopped = Stopped::after(3);
    // Its last frame was at 10 seconds, and this rule would have none there.
    let stopped = Stopped {
        binds: |table| table.bound_at(60),
        ..stopped
    };
    let mut back = stopped.back_after(PERIOD).loaded();
    let fresh = (RunStart::Load, 0, 0.0, "damaged", None);
    assert_eq!(says(back.next()), fresh);
}

/// The order with a state that the engine does not take. The loader has done it.
fn refused_at_the_loader(first: Duration, panics: bool) -> Back {
    with_a_bad_state(Stopped::of_five_minutes(), first, panics).loaded()
}

/// The same while the loader still has to do it.
fn with_a_bad_state(stopped: Stopped, first: Duration, panics: bool) -> Back {
    let table = Table::new();
    table
        .clock
        .set_civil(stopped.table.now().civil() + first - SECOND);
    let mut found = stopped.found("boot-2");
    if !panics {
        found.snapshot.as_mut().unwrap().state = b"no state".to_vec();
    }
    let back = Back::start(table, stopped.binds, found, None);
    if panics {
        back.faults().panic_at(&[Place::Restore]);
    }
    back
}

#[test]
fn a_state_that_the_loader_gets_into_no_engine_costs_no_frame_and_counts_as_no_panic() {
    for panics in [false, true] {
        let log = Log::new();
        let mut back = refused_at_the_loader(SECOND * 300, panics);
        let (code, gap) = REFUSED;
        assert_eq!(says(back.next()), (RunStart::Load, 0, 0.0, code, gap));
        let lines = log.lines();
        let [line] = &lines[..] else {
            panic!("{lines:?}");
        };
        assert!(line.contains("ERROR a fault rule does not go on from its stored state"));
        assert!(line.contains("rule=\"MADE-UP\" why=the engine refuses the snapshot: "));
        has_two_panics_left(&mut back);
    }
}

#[test]
fn a_gap_that_is_in_the_way_as_well_is_said_before_the_refusal_of_the_engine() {
    // It is short enough when the engine is ordered, and not when the frame runs.
    let mut back = refused_at_the_loader(SECOND * 300, false);
    let (_, _, _, code, gap) = says(back.late_by(SECOND * 76, HIGH));
    assert_eq!((code, gap), ("gap_too_long", Some(SECOND * 376)));

    let mut back = refused_at_the_loader(SECOND * 300, false);
    back.table
        .trust
        .set(SimulatedTrust::untrusted().trust().now());
    let (_, _, _, code, gap) = says(back.next());
    assert_eq!((code, gap), ("gap_unknown", None));
}

/// One line for one state that is lost, and it says what happened first. A gap that is too long is no error.
#[test]
fn the_refusal_of_a_state_that_was_given_up_before_is_not_told() {
    for (late_by, told) in [(Duration::ZERO, 1), (SECOND * 76, 0)] {
        let log = Log::new();
        let mut back = with_a_bad_state(Stopped::of_five_minutes(), SECOND * 300, false);
        if told == 1 {
            back.faults().panic_at(&[Place::Gate]);
        }
        assert_eq!(back.late_by(late_by, HIGH).unwrap().answer, LOADING);
        back.book.work_off();
        back.next().unwrap();
        let mut lines = log.lines();
        lines.retain(|line| line.contains("does not go on from its stored state"));
        assert_eq!(lines.len(), told, "{lines:?}");
        let why = "why=no frame after the snapshot was accepted: the instance panicked";
        assert!(lines.iter().all(|line| line.contains(why)), "{lines:?}");
    }
}

/// Nobody waits for the instant that could have had the state once there is none.
#[test]
fn no_instant_is_left_out_for_a_state_that_is_gone() {
    let mut back = refused_at_the_loader(SECOND * 40, false);
    let (code, gap) = REFUSED;
    assert_eq!(says(back.next()), (RunStart::Load, 0, 0.0, code, gap));
}

/// The first instant comes too soon while the loader works. Then the engine refuses the state, or the next frame is too late
/// for it.
#[test]
fn a_fresh_start_after_an_instant_that_was_left_out_begins_at_its_own_first_instant() {
    let too_late = ("gap_too_long", Some(SECOND * 376));
    for (late_by, (code, gap)) in [(Duration::ZERO, REFUSED), (SECOND * 36, too_late)] {
        let mut back = with_a_bad_state(Stopped::of_five_minutes(), SECOND * 40, false);
        assert!(back.next().is_none());
        back.book.work_off();
        let due = back.instance.next_due();
        let first = back.late_by(late_by, HIGH).unwrap();
        assert_eq!((first.run.number, first.run.origin), (1, due));
        assert_eq!((first.due, first.skipped, first.continuous), (due, 0, true));
        assert_eq!(says(Some(first)), (RunStart::Load, 0, 0.0, code, gap));
        let next = back.next().unwrap();
        assert_eq!((next.run.number, next.number), (1, 1));
        assert!(next.continuous);
    }
}

/// The input may be silent for 15 seconds, and is for 15.5 from the reading of the first frame on.
#[test]
fn a_silence_ends_a_fresh_run_that_began_after_an_instant_that_was_left_out() {
    let millis = Duration::from_millis;
    let mut back = with_a_bad_state(Stopped::after(3), millis(1_100), false);
    assert!(back.next().is_none());
    back.book.work_off();
    // The time from the frame before to a new reading.
    let runs = [Some(4_000), None, None, Some(4_500)].map(|read_after| {
        if let Some(after) = read_after {
            back.table.clock.advance(millis(after));
            back.table.take(HIGH, None);
        }
        back.wait_for_the_next();
        let table = &back.table;
        let frame = back.instance.step(|| table.reads(), &table.latest).unwrap();
        (frame.run.cause, frame.number)
    });
    let load = RunStart::Load;
    let expected = [(load, 0), (load, 1), (load, 2), (RunStart::InputGap, 0)];
    assert_eq!(runs, expected);
}

/// The frame that failed has its record, in the restored run. The one after it begins a fresh run.
#[track_caller]
fn failed_and_began_afresh(back: &mut Back, failed: &Frame, cause: RunStart) {
    assert_eq!(
        (failed.run.cause, failed.run.number),
        (RunStart::Restored, 1)
    );
    assert_eq!((failed.number, failed.engine_time), (0, SECOND * 600));
    assert_eq!(failed.run.decided, None);
    assert_eq!(failed.inputs.len(), 1);
    let next = back.next();
    assert_eq!(next.as_ref().unwrap().run.number, 2);
    let (code, gap) = REFUSED;
    assert_eq!(says(next), (cause, 0, 0.0, code, gap));
}

#[test]
fn an_engine_that_refuses_its_first_frame_after_the_restore_has_no_second_one() {
    let log = Log::new();
    let mut back = restored();
    let failed = back.next_on(0.0).unwrap();
    assert!(is_refused(&failed));
    failed_and_began_afresh(&mut back, &failed, RunStart::FrameMissed);
    let lines = log.lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0]
            .contains("no frame after the snapshot was accepted: the engine refused the first: "),
        "{lines:?}"
    );
}

#[test]
fn an_answer_that_does_not_fit_the_rule_after_a_restore_ends_the_run_of_the_state() {
    for (outputs, text) in MISFITS {
        let log = Log::new();
        let mut back = restored();
        back.instance.answer_with(stand_in(outputs), HIGH);
        let failed = back.next().unwrap();
        assert!(is_refused(&failed));
        failed_and_began_afresh(&mut back, &failed, RunStart::FrameMissed);
        let lines = log.lines();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("does not fit: ") && lines[0].contains(text),
            "{lines:?}"
        );
    }
}

/// Everywhere in the instance while an engine has the state, before the run of it begins and after that.
#[test]
fn a_panic_with_the_state_gives_it_up_and_does_not_count_towards_parking() {
    for place in [
        Place::Gate,
        Place::Tracker,
        Place::Time,
        Place::Judge,
        Place::Frame,
    ] {
        let log = Log::new();
        let mut back = restored();
        back.faults().panic_at(&[place]);
        let failed = back.next().unwrap();
        assert_eq!(failed.answer, LOADING, "{place:?}");
        assert_eq!(back.instance.state(), InstanceState::Loading);
        assert_eq!((failed.run.decided, failed.inputs.len()), (None, 1));
        let lines = log.lines();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("the instance panicked"), "{lines:?}");
        assert!(
            lines[1].contains("has panicked, and starts fresh"),
            "{lines:?}"
        );

        back.book.work_off();
        let (code, gap) = REFUSED;
        let fresh = (RunStart::Panicked, 0, 0.0, code, gap);
        assert_eq!(says(back.next()), fresh, "{place:?}");
        has_two_panics_left(&mut back);
    }
}

/// At a look at the clocks that rules it out, where the frame goes on, and after it refused the first frame.
#[test]
fn a_panic_of_the_engine_with_the_state_while_it_is_dropped_does_not_count_towards_parking() {
    let mut back = restored();
    back.faults().panic_at(&[Place::Drop]);
    let (cause, _, _, code, _) = says(back.late_by(SECOND * 76, HIGH));
    assert_eq!(back.faults().panics_left(), 0);
    assert_eq!((cause, code), (RunStart::FrameLate, "gap_too_long"));
    back.next().unwrap();
    has_two_panics_left(&mut back);

    let mut back = restored();
    back.faults().panic_at(&[Place::Drop]);
    assert_eq!(back.next_on(0.0).unwrap().answer, LOADING);
    assert_eq!(back.faults().panics_left(), 0);
    back.book.work_off();
    let (code, gap) = REFUSED;
    assert_eq!(says(back.next()), (RunStart::Panicked, 0, 0.0, code, gap));
    has_two_panics_left(&mut back);
}

#[test]
fn a_panic_at_an_instant_that_comes_too_soon_gives_the_state_up_as_well() {
    for place in [Place::Gate, Place::Tracker] {
        let mut back = Stopped::of_five_minutes()
            .rebooted_after(SECOND * 40)
            .loaded();
        back.faults().panic_at(&[place]);
        assert_eq!(back.next().unwrap().answer, LOADING, "{place:?}");
        back.book.work_off();
        let (code, gap) = REFUSED;
        assert_eq!(says(back.next()), (RunStart::Panicked, 0, 0.0, code, gap));
        has_two_panics_left(&mut back);
    }
}

/// What is made new after such a panic can panic too. That has nothing to do with the state.
#[test]
fn a_panic_right_after_the_one_with_the_state_is_the_first_that_counts() {
    let mut back = restored();
    back.faults().panic_at(&[Place::Tracker; 2]);
    assert_eq!(back.next().unwrap().answer, LOADING);
    back.book.work_off();
    back.next().unwrap();
    back.faults().panic_at(&[Place::Frame]);
    assert!(parked(&back.next().unwrap()));

    let mut back = restored();
    back.faults().panic_at(&[Place::Tracker; 3]);
    assert!(parked(&back.next().unwrap()));
}

/// Each row: at which reading of the clock in the frame the loader is done, or that it is only after the frame, and whether
/// the panic counts. The gate comes between the two readings. The rule starts fresh all the same, and whenever the engine
/// with the state comes, it is not used.
#[test]
fn a_panic_in_the_gate_counts_unless_the_loader_was_done_with_the_state_before_the_frame() {
    for (done_at, counts) in [(1, false), (2, true), (3, true)] {
        let mut back = Stopped::of_five_minutes().rebooted_after(SECOND * 300);
        back.faults().panic_at(&[Place::Gate]);
        back.wait_for_the_next();
        back.table.take(HIGH, None);
        let (table, book, mut readings) = (&back.table, &back.book, 0);
        let now = || {
            readings += 1;
            if readings == done_at {
                book.work_off();
            }
            table.reads()
        };
        let failed = back.instance.step(now, &table.latest).unwrap();
        assert_eq!((failed.answer, readings), (LOADING, 2), "{done_at}");
        back.book.work_off();
        if counts {
            let (code, gap) = REFUSED;
            assert_eq!(says(back.next()), (RunStart::Panicked, 0, 0.0, code, gap));
            back.faults().panic_at(&[Place::Frame]);
            assert!(parked(&back.next().unwrap()), "{done_at}");
        } else {
            has_two_panics_left(&mut back);
        }
    }
}

/// The next loader takes neither the state nor the program again. Another program gets its engine.
#[test]
fn a_state_that_hangs_the_loader_parks_its_rule_until_the_node_starts_again() {
    let mut back = Stopped::after(3).back_after(PERIOD);
    let faults = Arc::clone(&back.instance.rule.program.faults);
    let hangs = faults.stop_at(Place::Restore);
    let first = Loader::start(&back.book, Heartbeat::default()).unwrap();
    hangs.wait();
    back.book.end_turn();
    let (stalled, run) = (Parked::EngineBuildStalled, back.instance.program.run);
    let why = NotEvaluated::NotRunning(NotRunning::Parked(stalled.clone()));
    assert_eq!(back.next().unwrap().answer, Answer::NotEvaluated(why));

    let table = &back.table;
    let other = another_revision().bind([binding()], &table.latest).unwrap();
    let mut other = Instance::start_due_in(&back.book, other, table.now());
    back.book.work_off();
    assert_eq!(frame(&mut other, table, HIGH).outputs.len(), 3);
    drop(hangs);
    assert_eq!(first.stop(), Ok(()));
    stays_parked(&mut back.instance, table, &stalled, run);
    assert_eq!(faults.makers().len(), 1);
}

#[test]
fn a_panic_of_the_engine_that_waits_with_the_state_does_not_come_out_when_its_instance_is_dropped()
{
    let mut back = Stopped::of_five_minutes().rebooted_after(SECOND * 40);
    back.book.work_off();
    assert!(back.next().is_none());
    let faults = Arc::clone(&back.instance.rule.program.faults);
    faults.panic_at(&[Place::Drop]);
    drop(back.instance);
    assert_eq!(faults.panics_left(), 0);
}

/// The state was ruled out before anything failed in that frame. So a panic in it is not of the state, and counts.
#[test]
fn a_frame_that_fails_when_the_gap_is_too_long_says_that_it_is() {
    let late = || {
        let back = restored();
        back.table.clock.advance(SECOND * 77);
        back
    };
    let mut back = late();
    back.faults().panic_at(&[Place::Gate]);
    let failed = frame(&mut back.instance, &back.table, HIGH);
    assert_eq!(failed.answer, LOADING);
    back.book.work_off();
    let (cause, _, _, code, gap) = says(back.next());
    assert_eq!((cause, code), (RunStart::Panicked, "gap_too_long"));
    assert_eq!(gap, Some(SECOND * 600));
    back.faults().panic_at(&[Place::Frame]);
    assert!(parked(&back.next().unwrap()));

    // The fresh engine refuses the frame, which is a late one.
    let mut back = late();
    let failed = frame(&mut back.instance, &back.table, 0.0);
    assert!(is_refused(&failed));
    assert_eq!(failed.run.cause, RunStart::FrameLate);
    let (cause, _, _, code, gap) = says(back.next());
    assert_eq!((cause, code), (RunStart::FrameMissed, "gap_too_long"));
    assert_eq!(gap, Some(SECOND * 600));
}

/// Time may have been lost since the last frame before the stop, and nobody knows how much.
#[test]
fn a_step_that_only_the_trackers_of_a_restored_run_find_leaves_the_gap_unknown() {
    for how in [WentBack::Reading, WentBack::Frame] {
        let mut back = Stopped::after(3).back_after(PERIOD).loaded();
        back.faults().go_back_at(Place::Judge, how);
        let found = back.next().unwrap();
        assert_eq!(found.run.cause, RunStart::Restored);
        assert_eq!(found.answer, held(HoldCause::Stale), "{how:?}");
        let next = says(back.next());
        assert_eq!(next, (RunStart::ClockStep, 0, 0.0, "gap_unknown", None));
    }
}
