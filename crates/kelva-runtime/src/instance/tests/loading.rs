//! An instance that waits for its first engine.

use super::*;

const LOADING: Answer = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Loading));

/// What a frame has to say of an input that is not a number.
fn is_held(frame: &Frame) -> bool {
    matches!(
        frame.answer,
        Answer::NotEvaluated(NotEvaluated::InputHeld(_))
    )
}

#[test]
fn a_rule_is_loading_from_its_start_until_its_engine_is_there_and_then_runs_from_zero() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
    assert_eq!(instance.state(), InstanceState::Loading);
    // It takes longer than the rule needs to settle, so none of these may count.
    for number in 0..20 {
        let loading = frame(&mut instance, &table, HIGH);
        assert_eq!(loading.answer, LOADING);
        assert_eq!(instance.state(), InstanceState::Loading);
        assert_eq!((loading.number, loading.run.number), (number, 1));
        assert_eq!((loading.outputs.len(), loading.inputs.len()), (0, 1));
        assert!(!loading.continuous);
        table.clock.advance(PERIOD);
    }
    book.work_off();
    assert_eq!(instance.state(), InstanceState::Loading);
    for number in 0..5_u32 {
        let runs = frame(&mut instance, &table, HIGH);
        assert_eq!((runs.number, runs.run.number), (number.into(), 2));
        assert_eq!(runs.run.cause, RunStart::Load);
        assert_eq!(told(&runs), f64::from(number) * 5.0);
        let answer = match number {
            0..3 => Answer::NotEvaluated(NotEvaluated::Restarted),
            _ => Answer::Fault,
        };
        assert_eq!(runs.answer, answer, "{number}");
        assert_eq!(instance.state(), InstanceState::Running);
        table.clock.advance(PERIOD);
    }
}

/// Each row: the values of `x` in the frames before the engine is there, and in the first one after it, and why the run
/// that comes next begins.
#[test]
fn an_input_that_passes_while_the_engine_is_made_has_passed_and_one_that_did_not_is_waited_for() {
    use InstanceState::{Holding, Running, Warming};
    let bad = f64::NAN;
    let rows: [(&[f64], f64, InstanceState, RunStart); 6] = [
        (&[], HIGH, Running, RunStart::Load),
        (&[], bad, Warming, RunStart::InputsBack),
        (&[bad], bad, Warming, RunStart::InputsBack),
        (&[bad], HIGH, Running, RunStart::InputsBack),
        (&[HIGH], bad, Holding, RunStart::InputsBack),
        (&[HIGH, bad], bad, Holding, RunStart::InputsBack),
    ];
    for (before, first, state, cause) in rows {
        let row = format!("{before:?}, {first}");
        let table = Table::new();
        let book = OrderBook::default();
        let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
        for x in before {
            assert_eq!(frame(&mut instance, &table, *x).answer, LOADING, "{row}");
            table.clock.advance(PERIOD);
        }
        book.work_off();
        let then = frame(&mut instance, &table, first);
        assert_eq!(instance.state(), state, "{row}");
        assert_eq!(is_held(&then), state == Holding, "{row}");
        let runs = if state == Running {
            then
        } else {
            table.clock.advance(PERIOD);
            frame(&mut instance, &table, HIGH)
        };
        assert_eq!((runs.number, runs.run.cause), (0, cause), "{row}");
        assert_eq!((instance.state(), told(&runs)), (Running, 0.0), "{row}");
    }
}

/// It counts from the first instant, whatever the instance waited for until then.
#[test]
fn an_engine_that_comes_late_does_not_put_off_the_end_of_the_warming_limit() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
    let overdue_at = |seconds: u64, instance: &mut Instance| {
        let since = table.now().monotonic().since_origin();
        table.clock.advance(Duration::from_secs(seconds) - since);
        match frame(instance, &table, f64::NAN).answer {
            Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Warming {
                overdue, ..
            })) => Some(overdue),
            LOADING => None,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(overdue_at(290, &mut instance), None);
    book.work_off();
    assert_eq!(overdue_at(295, &mut instance), Some(false));
    assert_eq!(overdue_at(300, &mut instance), Some(true));
}

/// The clock lost time while nothing ran.
#[test]
fn a_loss_that_is_reported_while_the_engine_is_made_is_why_the_run_begins() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
    frame(&mut instance, &table, HIGH);
    instance.report(Break::ClockStep);
    table.clock.advance(PERIOD);
    frame(&mut instance, &table, f64::NAN);
    book.work_off();
    table.clock.advance(PERIOD);
    let runs = frame(&mut instance, &table, HIGH);
    assert_eq!((runs.number, runs.run.cause), (0, RunStart::ClockStep));
}

/// The engine of the loader is used and no second one is made for the first run.
#[test]
fn the_engine_that_was_handed_over_is_the_one_that_runs() {
    let table = Table::new();
    let mut instance = start(&table);
    // Another one that is made panics.
    instance.rule.program.faults.panic_at(&[Place::Make]);
    let frames: [_; 3] = std::array::from_fn(|_| {
        let ran = frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD);
        ran.run.number
    });
    assert_eq!(frames, [1; 3]);
    assert_eq!(instance.rule.program.faults.panics_left(), 1);
}

/// Nobody makes engines any more. The records go on.
#[test]
fn an_instance_whose_orders_are_gone_goes_on_loading() {
    let table = Table::new();
    let book = OrderBook::default();
    let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
    drop(book);
    for _ in 0..3 {
        assert_eq!(frame(&mut instance, &table, HIGH).answer, LOADING);
        table.clock.advance(PERIOD);
    }
}
