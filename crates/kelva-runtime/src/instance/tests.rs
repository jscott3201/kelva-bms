//! What only a program that gives numbers can show: the time it is told, and a frame that the engine
//! refuses. The rest is tested with a rule of the library, in `tests/fault_rule`.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use kelva_points::sample::Value;

use super::*;
use crate::made_up_rule::Table;

const PERIOD: Duration = Duration::from_secs(5);

/// `x` for which the made-up rule sees what it looks for.
const HIGH: f64 = 2.0;

fn start(table: &Table) -> Instance {
    Instance::start(table.bound(), table.now())
}

/// A new value of `x`, and the frame that is due.
fn frame(instance: &mut Instance, table: &Table, x: f64) -> Frame {
    table.take(x, None);
    instance.step(|| table.now(), &table.latest).unwrap()
}

/// The time that the program says it was told.
fn told(frame: &Frame) -> f64 {
    match frame.output("yTime") {
        Some(Value::Number(time)) => *time,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_program_is_told_whole_periods_since_its_run_began_however_late_the_frame_is() {
    let table = Table::new();
    let mut instance = start(&table);
    for number in 0..400_u32 {
        // Late by 0 ms to 1.2 s, never the same twice running.
        let late_by = Duration::from_millis(u64::from(number % 13) * 100);
        table.clock.advance(late_by);
        let frame = frame(&mut instance, &table, HIGH);
        assert_eq!(told(&frame).to_bits(), f64::from(number * 5).to_bits());
        assert_eq!(frame.engine_time, PERIOD * number);
        assert_eq!((frame.late_by(), frame.run.number), (late_by, 1));
        table.clock.advance(PERIOD - late_by);
    }

    // The next one is missed. The new run counts from zero again.
    table.clock.advance(PERIOD);
    for number in 0..4_u32 {
        let frame = frame(&mut instance, &table, HIGH);
        assert_eq!(told(&frame).to_bits(), f64::from(number * 5).to_bits());
        assert_eq!(frame.run.number, 2);
        table.clock.advance(PERIOD);
    }
}

#[test]
fn a_late_frame_tells_the_program_when_it_really_ran() {
    let table = Table::new();
    let mut instance = start(&table);
    let late_by = Duration::from_millis(4125);
    table.clock.advance(late_by);
    let late = frame(&mut instance, &table, HIGH);
    assert_eq!((told(&late), late.engine_time), (4.125, late_by));
    table.clock.advance(PERIOD - late_by);
    let next = frame(&mut instance, &table, HIGH);
    assert_eq!((told(&next), next.engine_time), (0.0, Duration::ZERO));
}

#[test]
fn a_frame_that_the_engine_refuses_holds_the_instance_and_the_next_run_is_fresh() {
    let table = Table::new();
    let mut instance = start(&table);
    for _ in 0..4 {
        frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD);
    }

    // 1 / 0. The value passes the gate.
    let refused = frame(&mut instance, &table, 0.0);
    let Answer::NotEvaluated(NotEvaluated::EngineRefused(reason)) = &refused.answer else {
        panic!("{refused:?}");
    };
    assert!(!reason.is_empty());
    assert_eq!(refused.outputs, []);
    assert!(!refused.continuous);
    assert_eq!((refused.number, refused.run.number), (4, 1));
    assert_eq!(refused.inputs[0].value, Some(Value::Number(0.0)));

    // It was not accepted, so the next verdict is not continuous.
    table.clock.advance(PERIOD);
    let next = frame(&mut instance, &table, HIGH);
    assert_eq!((next.number, next.run.number), (0, 2));
    assert_eq!(next.run.cause, RunStart::NotContinuous(Reason::Missed));
    for settling in 0..3 {
        let restarted = if settling == 0 {
            next.clone()
        } else {
            frame(&mut instance, &table, HIGH)
        };
        let reason = Answer::NotEvaluated(NotEvaluated::Restarted);
        assert_eq!(restarted.answer, reason, "{settling}");
        table.clock.advance(PERIOD);
    }
    assert_eq!(frame(&mut instance, &table, HIGH).answer, Answer::Fault);
}

#[test]
fn an_engine_that_refuses_every_frame_never_gives_an_answer() {
    let table = Table::new();
    let mut instance = start(&table);
    for number in 1..20 {
        let frame = frame(&mut instance, &table, 0.0);
        assert!(
            matches!(
                frame.answer,
                Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
            ),
            "{frame:?}"
        );
        assert_eq!((frame.number, frame.run.number), (0, number));
        table.clock.advance(PERIOD);
    }
}

#[test]
fn a_refused_frame_leaves_the_engine_as_it_was() {
    // The instance does not go on from such an engine. That its state is untouched is the engine's
    // promise, and why a refusal needs no repair.
    let program = Table::new().bound().program;
    let run = |frames: &[(f64, f64)]| {
        let (mut engine, slots) = program.fresh_engine().unwrap();
        let mut last = None;
        for &(time, x) in frames {
            let outputs = engine
                .execute_slots(&slots, time, &[oce_api::Value::Real(x)])
                .map(|frame| format!("{:?}", frame.outputs().collect::<Vec<_>>()));
            assert_eq!(outputs.is_err(), x == 0.0);
            last = outputs.ok();
        }
        last.unwrap()
    };
    let with_a_refusal = run(&[(0.0, HIGH), (5.0, HIGH), (10.0, 0.0), (15.0, HIGH)]);
    let without = run(&[(0.0, HIGH), (5.0, HIGH), (15.0, HIGH)]);
    assert_eq!(with_a_refusal, without);
}

#[test]
fn a_program_that_went_on_across_a_gap_would_report_a_fault_from_two_samples() {
    // Why a gap ends a run. The engine is driven here as the instance never does it: command on and
    // status off at 5 s, then nothing for ten minutes, then the same again.
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    let rule = crate::rule::FaultRule::load(bundle).unwrap();
    let (mut engine, slots) = rule.program().fresh_engine().unwrap();
    let mut outputs = |time: f64, status: bool, command: bool| -> Vec<bool> {
        let inputs = [status, command].map(oce_api::Value::Boolean);
        let frame = engine.execute_slots(&slots, time, &inputs).unwrap();
        let on = |value: &oce_api::Value| matches!(value, oce_api::Value::Boolean(true));
        frame.outputs().map(on).collect()
    };
    // yFailToStart, yFault, yUnexpectedRun.
    assert_eq!(outputs(0.0, false, false), [false, false, false]);
    assert_eq!(outputs(5.0, false, true), [false, false, false]);
    assert_eq!(outputs(605.0, false, true), [true, true, false]);
}

#[test]
fn a_loss_that_the_host_reports_starts_the_program_fresh() {
    let table = Table::new();
    let mut instance = start(&table);
    for _ in 0..5 {
        frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD);
    }
    // Every frame was on time by the clock, and the clock had stood still.
    instance.report(Break::ClockStep);
    let next = frame(&mut instance, &table, HIGH);
    let lost = RunStart::NotContinuous(Reason::Pending(Break::ClockStep));
    assert_eq!((next.number, next.run.cause), (0, lost));
    assert_eq!(next.answer, Answer::NotEvaluated(NotEvaluated::Restarted));

    table.clock.advance(PERIOD);
    assert!(frame(&mut instance, &table, HIGH).continuous);
}

#[test]
fn a_loss_that_the_host_reports_is_not_forgotten_when_the_next_frames_are_held() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    instance.report(Break::ClockStep);
    for _ in 0..3 {
        table.clock.advance(PERIOD);
        let held = frame(&mut instance, &table, f64::NAN);
        assert!(matches!(
            held.answer,
            Answer::NotEvaluated(NotEvaluated::InputHeld(_))
        ));
        assert_eq!(held.run.number, 1);
    }
    table.clock.advance(PERIOD);
    let next = frame(&mut instance, &table, HIGH);
    let lost = RunStart::NotContinuous(Reason::Pending(Break::ClockStep));
    assert_eq!((next.run.number, next.run.cause), (2, lost));

    // It was said once. The next hold has its own cause.
    table.clock.advance(PERIOD);
    frame(&mut instance, &table, f64::NAN);
    table.clock.advance(PERIOD);
    let after = frame(&mut instance, &table, HIGH);
    assert_eq!(
        (after.run.number, after.run.cause),
        (3, RunStart::InputsBack)
    );
}

#[test]
fn a_late_frame_gives_no_answer_even_when_the_rule_has_no_delay() {
    let table = Table::new();
    let program = crate::made_up_rule::program(
        &[("high", "Reals.GreaterThreshold", &[("t", 0.1)])],
        &[("x", "high.u"), ("high.y", "yFault")],
    );
    let card = "---\nseverity: 3\n---\n";
    let rule = crate::made_up_rule::load(&program, crate::made_up_rule::VECTORS, card, &[]);
    let bound = rule
        .unwrap()
        .bind([crate::made_up_rule::binding()], &table.latest);
    let mut instance = Instance::start(bound.unwrap(), table.now());
    assert_eq!(frame(&mut instance, &table, HIGH).answer, Answer::Fault);

    let late_by = Duration::from_secs(4);
    table.clock.advance(PERIOD + late_by);
    let late = frame(&mut instance, &table, HIGH);
    assert_eq!(late.answer, Answer::NotEvaluated(NotEvaluated::Restarted));
    assert_eq!(late.output("yFault"), Some(&Value::Boolean(true)));
    table.clock.advance(PERIOD - late_by);
    assert_eq!(frame(&mut instance, &table, HIGH).answer, Answer::Fault);
}

#[test]
fn the_time_of_a_frame_is_read_after_its_inputs_were_copied() {
    let table = Table::new();
    let mut instance = start(&table);
    table.take(HIGH, None);
    let mut readings = 0;
    let frame = instance.step(
        || {
            readings += 1;
            if readings == 2 {
                // The thread is held up once it has the inputs, and a new value comes meanwhile.
                table.clock.advance(Duration::from_secs(2));
                table.take(HIGH * 2.0, None);
            }
            table.now()
        },
        &table.latest,
    );
    let frame = frame.unwrap();
    assert_eq!(readings, 2);
    assert_eq!(frame.inputs[0].value, Some(Value::Number(HIGH)));
    assert_eq!(
        (frame.read_at, frame.late_by()),
        (table.now(), Duration::from_secs(2))
    );
    assert_eq!(told(&frame), 2.0);
    assert!(!frame.continuous);

    // With no frame due the clock is read once.
    let mut readings = 0;
    let none = instance.step(
        || {
            readings += 1;
            table.now()
        },
        &table.latest,
    );
    assert_eq!((none, readings), (None, 1));
}

#[test]
fn no_value_stays_in_the_instance_between_frames() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    assert!(instance.values.is_empty());
}

#[test]
fn a_time_before_the_start_has_no_frame() {
    let table = Table::new();
    let before = table.now();
    table.clock.advance(PERIOD);
    let mut instance = start(&table);
    assert_eq!(instance.step(|| before, &table.latest), None);
    assert!(instance.step(|| table.now(), &table.latest).is_some());
}
