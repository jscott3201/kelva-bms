//! What only a program that gives numbers can show: the time it is told, and a frame that the engine
//! refuses. The rest is tested with a rule of the library, in `tests/fault_rule`.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod wrong_shape;

use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use kelva_points::sample::Value;
use proptest::prelude::*;

use super::*;
use crate::tests::made_up_rule::Table;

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

/// The same for a thread that is held up for this long once it has found the frame. `None` when none is due.
fn held_up(instance: &mut Instance, table: &Table, x: f64, held_up: Duration) -> Option<Frame> {
    table.take(x, None);
    let mut readings = 0;
    let now = || {
        readings += 1;
        if readings == 2 {
            table.clock.advance(held_up);
        }
        table.now()
    };
    instance.step(now, &table.latest)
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
fn the_engines_tracker_is_told_of_a_late_frame_and_the_fresh_start_after_it_is_the_hosts_own() {
    // How long the thread is held up, and the first instant after the late frame. The third and the fourth
    // run in the window of the next instant, and the last one runs past that instant.
    for (late_by, following) in [
        (1_250_000_001, 1),
        (2_345_678_901, 1),
        (4_900_000_000, 1),
        (4_999_999_999, 1),
        (5_500_000_000, 2),
    ] {
        let late_by = Duration::from_nanos(late_by);
        let table = Table::new();
        let mut instance = start(&table);
        for _ in 0..2 {
            frame(&mut instance, &table, HIGH);
            table.clock.advance(PERIOD);
        }
        let late = held_up(&mut instance, &table, HIGH, late_by).unwrap();
        assert_eq!(
            (late.run.cause, late.continuous),
            (RunStart::FrameLate, false)
        );
        // The record has the time that the program saw.
        assert_eq!(late.engine_time, late_by);
        assert_eq!(told(&late).to_bits(), late_by.as_secs_f64().to_bits());

        // Nothing was lost up to the following instant, says the tracker.
        let on_time = instance.rule.grid.place(following, Duration::ZERO).unwrap();
        let Running {
            continuity, engine, ..
        } = &mut instance.program;
        let last = engine.as_ref().unwrap().0.last_frame_time();
        assert_eq!(last, Some(told(&late)));
        assert!(continuity.judge(&on_time, last).continuous, "{late_by:?}");

        table.clock.advance(PERIOD.saturating_sub(late_by));
        let next = frame(&mut instance, &table, HIGH);
        assert_eq!((next.number, next.run.number), (0, late.run.number + 1));
        assert_eq!(
            (next.run.cause, next.continuous),
            (RunStart::FrameLate, true)
        );
        assert_eq!(told(&next), 0.0);
        table.clock.advance(PERIOD);
        let after = frame(&mut instance, &table, HIGH);
        assert_eq!((after.number, after.run), (1, next.run));
    }
}

#[test]
fn an_instant_that_is_missed_after_a_late_frame_is_why_the_next_run_begins() {
    // The second one ran nearest to the instant that is missed, and the tracker counts it for that.
    for late_by in [2000, 4500].map(Duration::from_millis) {
        let table = Table::new();
        let mut instance = start(&table);
        table.clock.advance(late_by);
        frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD * 2 - late_by);
        let next = frame(&mut instance, &table, HIGH);
        assert_eq!((next.skipped, next.number), (1, 0));
        assert_eq!(next.run.cause, RunStart::FrameMissed);
    }
}

#[test]
fn a_late_frame_after_a_late_one_says_whether_one_was_missed_between() {
    let after = Duration::from_secs(2);
    // The second one ran nearest to the instant that is missed, and the tracker takes that one for served.
    for late_by in [2000, 4500].map(Duration::from_millis) {
        for (skipped, cause) in [(0, RunStart::FrameLate), (1, RunStart::FrameMissed)] {
            let table = Table::new();
            let mut instance = start(&table);
            table.clock.advance(late_by);
            let first = frame(&mut instance, &table, HIGH);
            assert_eq!(
                (first.late_by(), first.run.cause),
                (late_by, RunStart::FrameLate)
            );
            table
                .clock
                .advance(PERIOD * (skipped + 1) + after - late_by);
            let next = frame(&mut instance, &table, HIGH);
            assert_eq!((next.skipped, next.late_by()), (u64::from(skipped), after));
            assert_eq!(
                (next.run.number, next.run.cause),
                (first.run.number + 1, cause)
            );
            assert_eq!((next.number, next.continuous), (0, false));
        }
    }
}

#[test]
fn a_thread_that_is_held_up_past_a_tick_and_late_for_the_next_says_that_one_was_missed() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    table.clock.advance(PERIOD);
    let long = held_up(&mut instance, &table, HIGH, Duration::from_millis(11_500)).unwrap();
    assert_eq!((long.run.number, long.run.cause), (2, RunStart::FrameLate));
    // It runs the last of the two that are due by now, at once.
    let next = frame(&mut instance, &table, HIGH);
    let late_by = Duration::from_millis(1500);
    assert_eq!((next.skipped, next.late_by()), (1, late_by));
    assert_eq!(
        (next.run.number, next.run.cause),
        (3, RunStart::FrameMissed)
    );
}

#[test]
fn a_frame_that_the_engine_refuses_after_a_late_one_is_why_the_next_run_begins() {
    let table = Table::new();
    let mut instance = start(&table);
    let late_by = Duration::from_secs(2);
    table.clock.advance(late_by);
    frame(&mut instance, &table, HIGH);
    table.clock.advance(PERIOD - late_by);
    let refused = frame(&mut instance, &table, 0.0);
    assert!(matches!(
        refused.answer,
        Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
    ));
    assert_eq!(
        (refused.run.number, refused.run.cause),
        (3, RunStart::FrameLate)
    );
    table.clock.advance(PERIOD);
    let next = frame(&mut instance, &table, HIGH);
    assert_eq!(
        (next.run.number, next.run.cause),
        (4, RunStart::FrameMissed)
    );
    assert_eq!((next.number, next.continuous), (0, true));
}

/// What a frame leaves behind for the one after it.
#[derive(Clone, Copy)]
enum Left {
    /// It is the first one.
    Nothing,
    Held,
    Refused,
    Accepted {
        late: bool,
    },
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// The records of two frames say what lies between them, and the cause of a run is that and nothing
    /// else, wherever the engine's tracker puts a frame that is late.
    #[test]
    fn a_run_begins_for_what_lies_between_two_frames_and_for_nothing_else(
        frames in prop::collection::vec(
            (
                prop_oneof![6 => Just(HIGH), 1 => Just(0.0), 1 => Just(f64::NAN)],
                prop_oneof![3 => Just(5000), 2 => 0..7000_u64, 1 => 0..18_000_u64],
                prop_oneof![4 => Just(0), 1 => 0..14_000_u64],
            ),
            1..40,
        ),
    ) {
        let table = Table::new();
        let mut instance = start(&table);
        let mut run = instance.program.run;
        let mut left = Left::Nothing;
        for (x, wait, held_up_for) in frames {
            let held_up_for = Duration::from_millis(held_up_for);
            if let Some(frame) = held_up(&mut instance, &table, x, held_up_for) {
                let late = frame.late_by() > PERIOD / 4;
                let cause = match left {
                    _ if x.is_nan() => None,
                    Left::Held => Some(RunStart::InputsBack),
                    Left::Refused => Some(RunStart::FrameMissed),
                    _ if frame.skipped > 0 => Some(RunStart::FrameMissed),
                    Left::Accepted { late: true } => Some(RunStart::FrameLate),
                    _ if late => Some(RunStart::FrameLate),
                    Left::Nothing | Left::Accepted { .. } => None,
                };
                match cause {
                    None => prop_assert_eq!(frame.run, run),
                    Some(cause) => {
                        prop_assert_eq!((frame.run.number, frame.run.cause), (run.number + 1, cause));
                        prop_assert_eq!(frame.number, 0);
                    }
                }
                run = frame.run;
                left = if x.is_nan() {
                    Left::Held
                } else if x == 0.0 {
                    Left::Refused
                } else {
                    Left::Accepted { late }
                };
                let accepted = matches!(left, Left::Accepted { .. });
                prop_assert_eq!(frame.continuous, accepted && !late);
            }
            table.clock.advance(Duration::from_millis(wait));
        }
    }
}

#[test]
fn a_late_frame_that_the_engine_refuses_leaves_its_instant_empty() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    let late_by = Duration::from_secs(3);
    table.clock.advance(PERIOD + late_by);
    let refused = frame(&mut instance, &table, 0.0);
    assert!(matches!(
        refused.answer,
        Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
    ));
    assert_eq!(refused.run.cause, RunStart::FrameLate);
    table.clock.advance(PERIOD - late_by);
    let next = frame(&mut instance, &table, HIGH);
    assert_eq!(next.run.cause, RunStart::FrameMissed);
    assert_eq!((next.number, next.continuous), (0, true));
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
    assert_eq!(next.run.cause, RunStart::FrameMissed);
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
    assert_eq!((next.number, next.run.cause), (0, RunStart::ClockStep));
    assert_eq!(next.answer, Answer::NotEvaluated(NotEvaluated::Restarted));

    table.clock.advance(PERIOD);
    assert!(frame(&mut instance, &table, HIGH).continuous);
}

#[test]
fn a_loss_without_a_word_of_its_own_starts_the_program_fresh_too() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    instance.report(Break::Other);
    table.clock.advance(PERIOD);
    let next = frame(&mut instance, &table, HIGH);
    assert_eq!((next.number, next.run.cause), (0, RunStart::NotContinuous));
    table.clock.advance(PERIOD);
    assert_eq!(frame(&mut instance, &table, HIGH).run, next.run);
}

#[test]
fn a_loss_that_the_host_reports_after_a_late_frame_is_why_the_next_run_begins() {
    // The second one runs past the next instant, so that the engine would not take the next frame.
    for late_by in [2000, 5500].map(Duration::from_millis) {
        let table = Table::new();
        let mut instance = start(&table);
        let late = held_up(&mut instance, &table, HIGH, late_by).unwrap();
        assert_eq!(late.late_by(), late_by);
        instance.report(Break::ClockStep);
        table.clock.advance(PERIOD.saturating_sub(late_by));
        let next = frame(&mut instance, &table, HIGH);
        assert_eq!((next.number, next.run.cause), (0, RunStart::ClockStep));
    }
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
    assert_eq!((next.run.number, next.run.cause), (2, RunStart::ClockStep));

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
    let program = crate::tests::made_up_rule::program(
        &[("high", "Reals.GreaterThreshold", &[("t", 0.1)])],
        &[("x", "high.u"), ("high.y", "yFault")],
    );
    let card = "---\nseverity: 3\n---\n";
    let rule =
        crate::tests::made_up_rule::load(&program, crate::tests::made_up_rule::VECTORS, card, &[]);
    let bound = rule
        .unwrap()
        .bind([crate::tests::made_up_rule::binding()], &table.latest);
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
fn a_run_for_which_no_engine_can_be_built_leaves_nothing_for_the_next_one_to_go_on_from() {
    // The frame that begins the run is on time or late, and so is the one before it.
    let (on_time, late) = (Duration::ZERO, Duration::from_secs(2));
    for (before, at) in [
        (on_time, on_time),
        (late, on_time),
        (on_time, late),
        (late, late),
    ] {
        let table = Table::new();
        let bound = table.bound();
        let program = Arc::clone(&bound.program);
        let mut instance = Instance::start(bound, table.now());
        table.clock.advance(before);
        let ran = frame(&mut instance, &table, HIGH);

        // One is missed, so a new run begins, and then another in each frame that has its inputs.
        program.gives_no_engine.store(true, Ordering::Relaxed);
        table.clock.advance(PERIOD * 2 + at - before);
        for (more, cause) in [(1, RunStart::FrameMissed), (2, RunStart::InputsBack)] {
            let without = frame(&mut instance, &table, HIGH);
            assert!(matches!(
                without.answer,
                Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Loading(_)))
            ));
            assert_eq!((without.outputs.len(), without.continuous), (0, false));
            assert_eq!(
                (without.run.number, without.run.cause),
                (ran.run.number + more, cause)
            );
            assert_eq!((without.number, without.engine_time), (0, at));
            table.clock.advance(PERIOD);
        }

        program.gives_no_engine.store(false, Ordering::Relaxed);
        table.clock.advance(PERIOD - at);
        let fresh = frame(&mut instance, &table, HIGH);
        assert_eq!(fresh.run.cause, RunStart::InputsBack);
        assert_eq!((fresh.run.number, fresh.number), (ran.run.number + 3, 0));
        assert_eq!((told(&fresh), fresh.continuous), (0.0, true));
        table.clock.advance(PERIOD);
        let next = frame(&mut instance, &table, HIGH);
        assert_eq!((next.run, next.number, told(&next)), (fresh.run, 1, 5.0));
    }
}

#[test]
fn an_instance_that_got_no_engine_at_its_start_tries_again_in_its_first_frame() {
    for late_by in [Duration::ZERO, Duration::from_secs(2)] {
        let table = Table::new();
        let bound = table.bound();
        let program = Arc::clone(&bound.program);
        program.gives_no_engine.store(true, Ordering::Relaxed);
        let mut instance = Instance::start(bound, table.now());
        program.gives_no_engine.store(false, Ordering::Relaxed);
        table.clock.advance(late_by);
        let first = frame(&mut instance, &table, HIGH);
        // It is not the run of the start, and it did not begin because the frame is late.
        assert_eq!(
            (first.run.number, first.run.cause),
            (2, RunStart::InputsBack)
        );
        assert_eq!((first.number, told(&first)), (0, late_by.as_secs_f64()));
        assert_eq!(first.continuous, late_by.is_zero());
    }
}

/// The lines of the log.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl io::Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_instance_whose_clock_leaves_the_cadence_stops_for_good_and_the_log_says_so_once() {
    let lines = Lines::default();
    let writer = lines.clone();
    let log = tracing_subscriber::fmt()
        .with_ansi(false)
        .without_time()
        .with_target(false)
        .with_writer(move || writer.clone());
    let _log = tracing::subscriber::set_default(log.finish());

    let table = Table::new();
    let mut instance = start(&table);
    for _ in 0..4 {
        frame(&mut instance, &table, HIGH);
        table.clock.advance(PERIOD);
    }
    let century = PERIOD * (101 * 366 * 24 * 3600 / 5);
    table.clock.advance(century);
    let why = "the rule has stopped until the node starts again: its cadence has no place for the \
               frame: the time is after the last window, or the index after the last instant";
    let stopped = Answer::NotEvaluated(NotEvaluated::EngineRefused(why.to_owned()));
    // The last one has an input that does not pass the gate, which is no reason any more.
    for (more, x) in [HIGH, HIGH, f64::NAN].into_iter().enumerate() {
        let due = instance.next_due();
        let frame = frame(&mut instance, &table, x);
        assert_eq!(frame.answer, stopped);
        // It is a record like any other, of the run that was.
        assert_eq!((frame.run.number, frame.continuous), (1, false));
        assert_eq!((frame.outputs.len(), frame.inputs.len()), (0, 1));
        assert_eq!(
            frame.engine_time,
            PERIOD * 4 + century + PERIOD * more as u32
        );
        assert_eq!(frame.due, frame.read_at.monotonic());
        assert!(more == 0 || frame.due == due);
        table.clock.advance(PERIOD);
    }

    let lines = String::from_utf8(lines.0.lock().unwrap().clone()).unwrap();
    let line = "ERROR a fault rule has stopped until the node starts again: its clock or the first \
                instant of its run is wrong rule=\"MADE-UP\" run=1 \
                seconds_since_first_instant=3193862420.0 error=the time is after the last window, or \
                the index after the last instant";
    assert_eq!(lines.trim(), line);
}

#[test]
fn a_held_instance_whose_clock_leaves_the_cadence_stops_too() {
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    table.clock.advance(PERIOD);
    frame(&mut instance, &table, f64::NAN);
    table.clock.advance(PERIOD * (101 * 366 * 24 * 3600 / 5));
    for x in [f64::NAN, HIGH, HIGH] {
        let frame = frame(&mut instance, &table, x);
        assert!(
            matches!(
                frame.answer,
                Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
            ),
            "{frame:?}"
        );
        table.clock.advance(PERIOD);
    }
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
