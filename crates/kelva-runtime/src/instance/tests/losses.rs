//! A loss that is told while the instance is in one state or another. That a rule judges on no reading from before it is
//! tested with a rule of the library, in `tests/fault_rule`.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;

use super::*;
use crate::binding::InputBinding;
use crate::frame::HoldCause;
use crate::tests::faults::Place;
use crate::tests::made_up_rule::{
    CARD, TEMPERATURE, VECTORS, binding, in_units, load, other_point, point, program_on,
};

pub fn held(cause: HoldCause) -> Answer {
    let input = HeldInput {
        input: "x".into(),
        cause,
    };
    Answer::NotEvaluated(NotEvaluated::InputHeld(input))
}

/// The number of the run, the place of the frame in it, and why it began.
pub fn began(frame: &Frame) -> (u64, u64, RunStart) {
    (frame.run.number, frame.number, frame.run.cause)
}

/// A frame that is due now, on what the table has.
pub fn frame_as_is(instance: &mut Instance, table: &Table) -> Frame {
    instance.step(|| table.reads(), &table.latest).unwrap()
}

/// Each row: how many frames there were before, whether they had their input, and whether the engine was there.
#[test]
fn a_step_of_the_clock_starts_the_rule_fresh_once_whatever_state_it_is_told_in() {
    for (state, frames, x, has_engine) in [
        ("before the first frame", 0, HIGH, true),
        ("before the engine", 2, HIGH, false),
        ("warming", 2, f64::NAN, true),
        ("running", 2, HIGH, true),
    ] {
        let table = Table::new();
        let book = OrderBook::default();
        let mut instance = start_in(&book, &table);
        if has_engine {
            book.work_off();
        }
        for _ in 0..frames {
            frame(&mut instance, &table, x);
            table.clock.advance(PERIOD);
        }
        table.take(HIGH, None);
        table.lose_an_hour();
        book.work_off();
        table.clock.advance(A_MOMENT);
        let waits = frame_as_is(&mut instance, &table);
        assert!(!waits.continuous && waits.outputs.is_empty(), "{state}");
        assert_eq!(waits.run.number, 1, "{state}");
        for number in 0..4 {
            table.clock.advance(PERIOD);
            let runs = frame(&mut instance, &table, HIGH);
            assert_eq!(began(&runs), (2, number, RunStart::ClockStep), "{state}");
            let answer = match number {
                0..3 => Answer::NotEvaluated(NotEvaluated::Restarted),
                _ => Answer::Fault,
            };
            assert_eq!(runs.answer, answer, "{state}, {number}");
        }
    }
}

/// How long a test waits for what must not happen. In a test that fails it happens at once.
const A_WHILE: Duration = Duration::from_millis(100);

/// The frame that is due now, while whoever `tells` of a loss is stopped at `place`. In that moment a new reading of `x`
/// arrives, and the frame copies it. It cannot know of the loss, so it waits until it can.
#[track_caller]
fn frame_while_a_loss_gets_its_time(
    table: &Table,
    instance: &mut Instance,
    place: Place,
    tells: fn(&Table),
) -> Frame {
    thread::scope(|scope| {
        let stopped = table.losses.faults().stop_at(place);
        scope.spawn(move || tells(table));
        stopped.wait();
        table.clock.advance(A_MOMENT);
        table.take(HIGH, None);
        let has_its_copy = instance.rule.program.faults.stop_at(Place::Copy);
        let (gives, frames) = channel();
        scope.spawn(move || {
            let _ = gives.send(frame_as_is(instance, table));
        });
        has_its_copy.wait();
        drop(has_its_copy);
        let early = frames.recv_timeout(A_WHILE);
        assert!(early.is_err(), "{place:?}: {early:?}");
        drop(stopped);
        frames.recv().unwrap()
    })
}

const STEP: fn(&Table) = |table| table.lose_an_hour();

/// Before the clock is read, the loss is not earlier than the new reading, and the frame is held. Once it was read, the
/// reading is from after the loss, and a new run begins on it.
#[test]
fn a_frame_on_a_reading_that_arrives_while_a_loss_gets_its_time_waits_until_it_can_hear_of_it() {
    let lapse: fn(&Table) = |table| table.losses.lapsed([point()]);
    for (tells, cause) in [(STEP, RunStart::ClockStep), (lapse, RunStart::InputGap)] {
        for (place, is_later) in [(Place::Clock, false), (Place::Swap, true)] {
            let (table, mut instance) = due_there(WHERE[1]);
            let mut frame = frame_while_a_loss_gets_its_time(&table, &mut instance, place, tells);
            if !is_later {
                assert_eq!(frame.answer, held(HoldCause::Stale), "{cause:?}");
                table.clock.advance(PERIOD);
                table.take(HIGH, None);
                frame = frame_as_is(&mut instance, &table);
            }
            assert_eq!(began(&frame), (2, 0, cause));
            assert_eq!(frame.answer, Answer::NotEvaluated(NotEvaluated::Restarted));
        }
    }
}

/// `x` has a reading from after the loss, and the other input has one from before it.
#[test]
fn a_frame_that_copied_readings_from_both_sides_of_a_loss_gives_no_verdict_on_them() {
    let lapse: fn(&Table) = |table| table.losses.lapsed([other_point()]);
    for (tells, cause) in [(STEP, RunStart::ClockStep), (lapse, RunStart::InputGap)] {
        let table = Table::new();
        let book = OrderBook::default();
        let rule = on_two_inputs(&table);
        let mut instance = Instance::start_due_told(&book, &table.losses, rule, table.now());
        book.work_off();
        for number in 0..5 {
            table.take_of(other_point(), HIGH, None);
            let ran = frame(&mut instance, &table, HIGH);
            assert_eq!(ran.answer == Answer::Fault, number >= 3);
            table.clock.advance(PERIOD);
        }
        let both = frame_while_a_loss_gets_its_time(&table, &mut instance, Place::Swap, tells);
        let waits_for = HeldInput {
            input: "other".into(),
            cause: HoldCause::Stale,
        };
        let waits = Answer::NotEvaluated(NotEvaluated::InputHeld(waits_for));
        assert_eq!((both.answer, both.outputs.len()), (waits, 0));
        table.clock.advance(PERIOD);
        table.take_of(other_point(), HIGH, None);
        assert_eq!(began(&frame_as_is(&mut instance, &table)), (2, 0, cause));
    }
}

/// A rule that finds `x` too high beside another temperature.
pub fn on_two_inputs(table: &Table) -> BoundRule {
    let blocks = [
        ("ratio", "Reals.Divide", &[][..]),
        ("high", "Reals.GreaterThreshold", &[("t", 0.1)]),
        ("held", "Logical.TrueDelay", &[("delayTime", 15.0)]),
    ];
    let wires = [
        ("x", "ratio.u1"),
        ("other", "ratio.u2"),
        ("ratio.y", "high.u"),
        ("high.y", "held.u"),
        ("held.y", "yFault"),
    ];
    let graph = program_on(&["x", "other"], &blocks, &wires);
    let other = InputBinding::new("other", other_point());
    let other = in_units(TEMPERATURE, TEMPERATURE, other);
    let rule = load(&graph, VECTORS, CARD, &[]).unwrap();
    rule.bind([binding(), other], &table.latest).unwrap()
}

/// Where a frame lies: how many ran before it, and how many periods it comes after the last of them. After two of those a
/// new run begins in it.
const WHERE: [(u32, u32); 3] = [(0, 0), (3, 1), (3, 2)];

/// An instance whose next frame is due now and lies there, with a reading for it.
fn due_there((frames, periods): (u32, u32)) -> (Arc<Table>, Instance) {
    let table = Arc::new(Table::new());
    let mut instance = start(&table);
    for number in 0..frames {
        if number > 0 {
            table.clock.advance(PERIOD);
        }
        frame(&mut instance, &table, HIGH);
    }
    table.clock.advance(PERIOD * periods);
    table.take(HIGH, None);
    (table, instance)
}

/// Lets the clock lose an hour when the next frame is at `place`. A moment later the input is read, if `is_read` says so.
fn lose_an_hour_at(place: Place, is_read: bool, table: &Arc<Table>, instance: &Instance) {
    let table = Arc::clone(table);
    instance.rule.program.faults.act_at(place, move || {
        table.lose_an_hour();
        table.clock.advance(A_MOMENT);
        if is_read {
            table.take(HIGH, None);
        }
    });
}

/// The frame after one in which an hour was lost. Its input was read since, or it was not and the frame waits for that.
#[track_caller]
fn assert_starts_fresh_once_it_is_read(is_read: bool, table: &Table, instance: &mut Instance) {
    let before = instance.program.run.number;
    table.clock.advance(PERIOD);
    if !is_read {
        let waits = frame_as_is(instance, table);
        assert!(!waits.continuous && waits.outputs.is_empty());
        table.clock.advance(PERIOD);
        table.take(HIGH, None);
    }
    let fresh = frame_as_is(instance, table);
    assert_eq!(began(&fresh), (before + 1, 0, RunStart::ClockStep));
    assert_eq!(fresh.answer, Answer::NotEvaluated(NotEvaluated::Restarted));
}

/// What the frame has copied is from before the loss. If it looked for losses first, it would miss this one and have the
/// reading from after it in its copy.
#[test]
fn a_loss_that_is_told_while_the_inputs_are_copied_lets_nothing_be_evaluated_in_that_frame() {
    for place in WHERE {
        for is_read in [true, false] {
            let (table, mut instance) = due_there(place);
            lose_an_hour_at(Place::Copy, is_read, &table, &instance);
            let waits = frame_as_is(&mut instance, &table);
            assert!(!waits.continuous && waits.outputs.is_empty(), "{place:?}");
            let has_run = place != WHERE[0];
            if has_run {
                assert_eq!(waits.answer, held(HoldCause::Stale), "{place:?}");
            }
            assert_eq!(waits.run.number, 1, "{place:?}");
            assert_starts_fresh_once_it_is_read(is_read, &table, &mut instance);
        }
    }
}

/// All that the frame has copied came before the loss was told.
#[test]
fn a_loss_that_is_told_once_a_frame_has_looked_for_one_is_for_the_next_in_whichever_run() {
    for at in [Place::Gate, Place::Time, Place::Frame] {
        for (place, is_there, answer) in [
            (WHERE[0], (1, 0, RunStart::Load), None),
            (WHERE[1], (1, 3, RunStart::Load), Some(Answer::Fault)),
            (WHERE[2], (2, 0, RunStart::FrameMissed), None),
        ] {
            for is_read in [true, false] {
                let (table, mut instance) = due_there(place);
                lose_an_hour_at(at, is_read, &table, &instance);
                let during = frame_as_is(&mut instance, &table);
                assert_eq!(began(&during), is_there, "{at:?}");
                assert!(during.continuous, "{at:?}, {place:?}");
                let restarted = Answer::NotEvaluated(NotEvaluated::Restarted);
                assert_eq!(during.answer, answer.clone().unwrap_or(restarted));
                assert_starts_fresh_once_it_is_read(is_read, &table, &mut instance);
            }
        }
    }
}

#[test]
fn a_lapse_starts_only_the_rules_fresh_that_read_one_of_its_points() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut on_the_point = start_in(&book, &table);
    let other = table.bound_to_the_other_point();
    let mut on_the_other = Instance::start_due_told(&book, &table.losses, other, table.now());
    book.work_off();
    let both = |on_the_point: &mut Instance, on_the_other: &mut Instance| {
        let frames = [on_the_point, on_the_other].map(|it| frame_as_is(it, &table));
        table.clock.advance(PERIOD);
        frames
    };
    let read = || {
        for point in [point(), other_point()] {
            table.take_of(point, HIGH, None);
        }
    };
    read();
    both(&mut on_the_point, &mut on_the_other);
    read();
    table.losses.lapsed([point()]);
    table.clock.advance(A_MOMENT);
    let [waits, goes_on] = both(&mut on_the_point, &mut on_the_other);
    assert_eq!(waits.answer, held(HoldCause::Stale));
    assert_eq!(began(&goes_on), (1, 1, RunStart::Load));
    read();
    let [fresh, goes_on] = both(&mut on_the_point, &mut on_the_other);
    assert_eq!(began(&fresh), (2, 0, RunStart::InputGap));
    assert_eq!(began(&goes_on), (1, 2, RunStart::Load));
}

/// Each row: what happens to a rule that runs, one after another, with a frame after each. The next run says the first
/// of the causes in the order that is fixed, in whichever order they came.
#[test]
fn of_two_causes_a_run_gives_the_one_that_comes_first_in_the_fixed_order() {
    type Happens = fn(&mut Instance, &Table);
    let panics: Happens = |instance, _| {
        instance.rule.program.faults.panic_at(&[Place::Gate]);
    };
    let step: Happens = |_, table| table.lose_an_hour();
    let lapse: Happens = |_, table| table.losses.lapsed([point()]);
    let hold: Happens = |_, table| table.take(f64::NAN, None);
    let in_order = [
        (panics, RunStart::Panicked),
        (step, RunStart::ClockStep),
        (lapse, RunStart::InputGap),
        (hold, RunStart::InputsBack),
    ];
    for (first, (one, cause)) in in_order.into_iter().enumerate() {
        // A run says that it goes on from a stored state only when nothing else is to be said.
        assert_eq!(RunStart::Restored.or_before(cause), cause);
        for (other, _) in &in_order[first..] {
            for order in [[one, *other], [*other, one]] {
                let table = Table::new();
                let book = OrderBook::default();
                let mut instance = start_in(&book, &table);
                book.work_off();
                frame(&mut instance, &table, HIGH);
                let is_panic = |it: &Happens| std::ptr::fn_addr_eq(*it, panics);
                // Two panics within an hour park it, which has a test of its own.
                if order.iter().all(is_panic) {
                    continue;
                }
                for happens in order {
                    table.clock.advance(PERIOD);
                    table.take(HIGH, None);
                    happens(&mut instance, &table);
                    table.clock.advance(A_MOMENT);
                    frame_as_is(&mut instance, &table);
                }
                book.work_off();
                table.clock.advance(PERIOD);
                let runs = frame(&mut instance, &table, HIGH);
                assert_eq!(began(&runs), (2, 0, cause));
            }
        }
    }
}

#[test]
fn a_panic_after_a_loss_was_heard_lets_no_reading_from_before_it_through() {
    for place in [Place::Gate, Place::Time, Place::Tracker] {
        let table = Table::new();
        let book = OrderBook::default();
        let mut instance = start_in(&book, &table);
        book.work_off();
        frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD);
        // With a frame missed before it, the panic comes where the trackers of the new run are made too.
        table.clock.advance(PERIOD);
        table.take(HIGH, None);
        table.lose_an_hour();
        instance.rule.program.faults.panic_at(&[place]);
        table.clock.advance(A_MOMENT);
        frame_as_is(&mut instance, &table);
        book.work_off();
        table.clock.advance(PERIOD);
        let waits = frame_as_is(&mut instance, &table);
        assert!(waits.outputs.is_empty(), "{place:?}, {waits:?}");
        table.clock.advance(PERIOD);
        assert_eq!(frame(&mut instance, &table, HIGH).number, 0, "{place:?}");
    }
}

#[test]
fn a_parked_rule_stays_parked_whatever_is_told() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut instance = start_in(&book, &table);
    book.work_off();
    frame(&mut instance, &table, HIGH);
    for _ in 0..2 {
        table.clock.advance(PERIOD);
        instance.rule.program.faults.panic_at(&[Place::Gate]);
        frame(&mut instance, &table, HIGH);
        book.work_off();
    }
    assert_eq!(instance.state(), InstanceState::Parked);
    table.lose_an_hour();
    table.losses.lapsed([point()]);
    for _ in 0..3 {
        table.clock.advance(PERIOD);
        let parked = frame(&mut instance, &table, HIGH);
        assert_eq!(instance.state(), InstanceState::Parked);
        assert_eq!((parked.run.number, parked.outputs.len()), (1, 0));
    }
}

/// It lost nothing itself. But the value may be an hour old, and its age says that it is not.
#[test]
fn a_rule_that_starts_after_a_loss_runs_on_no_reading_from_before_it() {
    let table = Table::new();
    table.take(HIGH, None);
    table.lose_an_hour();
    table.clock.advance(A_MOMENT);
    let mut instance = start(&table);
    let waits = frame_as_is(&mut instance, &table);
    let waiting_for = HeldInput {
        input: "x".into(),
        cause: HoldCause::Stale,
    };
    let warming = NotRunning::Warming {
        waiting_for,
        overdue: false,
    };
    assert_eq!(
        waits.answer,
        Answer::NotEvaluated(NotEvaluated::NotRunning(warming))
    );
    table.clock.advance(PERIOD);
    let runs = frame(&mut instance, &table, HIGH);
    assert_eq!(began(&runs), (2, 0, RunStart::InputsBack));
}
