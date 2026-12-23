//! A loss that is told while the instance is in one state or another. That a rule judges on no reading from before it is
//! tested with a rule of the library, in `tests/fault_rule`.

use super::*;
use crate::frame::HoldCause;
use crate::tests::faults::Place;
use crate::tests::made_up_rule::{other_point, point};

fn held(cause: HoldCause) -> Answer {
    let input = HeldInput {
        input: "x".into(),
        cause,
    };
    Answer::NotEvaluated(NotEvaluated::InputHeld(input))
}

/// The number of the run, the place of the frame in it, and why it began.
fn began(frame: &Frame) -> (u64, u64, RunStart) {
    (frame.run.number, frame.number, frame.run.cause)
}

/// A frame that is due now, on what the table has.
fn frame_as_is(instance: &mut Instance, table: &Table) -> Frame {
    instance.step(|| table.now(), &table.latest).unwrap()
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

/// The inputs are copied by then, so the frame does not know of it. The next one does.
#[test]
fn a_loss_that_is_told_while_a_frame_runs_is_for_the_next_one() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    table.clock.advance(PERIOD);
    table.take(HIGH, None);
    let mut readings = 0;
    let now = || {
        readings += 1;
        if readings == 2 {
            table.lose_an_hour();
        }
        table.now()
    };
    let during = instance.step(now, &table.latest).unwrap();
    assert_eq!(began(&during), (1, 1, RunStart::Load));
    assert!(during.continuous);
    table.clock.advance(PERIOD);
    assert_eq!(
        frame_as_is(&mut instance, &table).answer,
        held(HoldCause::Stale)
    );
    table.take(HIGH, None);
    table.clock.advance(PERIOD);
    let after = frame_as_is(&mut instance, &table);
    assert_eq!(began(&after), (2, 0, RunStart::ClockStep));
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
