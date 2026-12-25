//! What parks an instance for good, but for panics, and what does not.

use std::time::UNIX_EPOCH;

use super::*;
use crate::rule::Program;

/// What a frame of a parked instance says.
pub fn parked(why: Parked) -> Answer {
    Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(why)))
}

/// Runs some frames of a parked instance, on inputs that pass and on one that does not. Every one says why, and none
/// has run anything.
pub fn stays_parked(instance: &mut Instance, table: &Table, why: &Parked, run: Run) {
    let faults = Arc::clone(&instance.rule.program.faults);
    faults.panic_at(&[Place::Gate, Place::Make, Place::Frame]);
    let left = faults.panics_left();
    for x in [HIGH, f64::NAN, 0.0, HIGH] {
        table.clock.advance(PERIOD);
        let due = instance.next_due();
        let frame = frame(instance, table, x);
        assert_eq!(frame.answer, parked(why.clone()));
        assert_eq!(instance.state(), InstanceState::Parked);
        assert_eq!((frame.run, frame.continuous), (run, false));
        assert_eq!((&*frame.inputs, &*frame.outputs), (&[][..], &[][..]));
        assert_eq!((frame.due, frame.skipped), (due, 0));
        assert!(instance.ticket.is_none() && instance.program.engine.is_none());
    }
    assert_eq!(faults.panics_left(), left);
}

/// It says so before anybody steps it, and its frames come when those of any other instance on its equipment do.
#[test]
fn an_instance_that_is_parked_from_its_start_orders_no_engine_and_none_of_its_frames_runs_anything()
{
    let log = Log::new();
    let table = Table::new();
    let book = OrderBook::default();
    let equipment = EquipmentId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let (now, losses) = (table.now(), &table.losses);
    let mut instance = Instance::start_parked(table.bound(), equipment, now, &book, losses);
    assert_eq!(book.take_the_orders(), 0);
    assert_eq!(instance.state(), InstanceState::Parked);
    let why = Parked::ProgramUnreadable;
    let text = "what the store has of its program cannot be read";
    assert_eq!(why.to_string(), text);

    let started = Instance::start(table.bound(), equipment, now, &book, losses);
    assert_eq!(instance.next_due(), started.next_due());
    // It is not at the start itself, so the frames below are one for each period.
    assert_ne!(instance.next_due(), now.monotonic());
    let run = Run {
        number: 1,
        cause: RunStart::Load,
        offset: Offset::of("MADE-UP", equipment, instance.period()),
        origin: instance.next_due(),
        began: now,
        decided: None,
    };
    drop(started);
    stays_parked(&mut instance, &table, &why, run);
    // Nothing that is told to every instance has it try again.
    table.lose_an_hour();
    stays_parked(&mut instance, &table, &why, run);
    book.work_off();
    assert!(instance.rule.program.faults.makers().is_empty());
    let line = format!(
        "ERROR a fault rule is parked until the node starts again rule=\"MADE-UP\" run=1 why={text}"
    );
    assert_eq!(log.lines(), [line]);
}

/// The clock jumps by a century. The rule runs then, or one of its inputs does not pass, or it waits for its engine.
#[test]
fn an_instance_whose_clock_leaves_the_cadence_is_parked_whatever_it_did_and_the_log_says_so_once() {
    let text = "the time is after the last window, or the index after the last instant";
    let century = PERIOD * (101 * 366 * 24 * 3600 / 5);
    for (is_loading, before) in [(false, HIGH), (false, f64::NAN), (true, HIGH)] {
        let log = Log::new();
        let table = Table::new();
        let book = OrderBook::default();
        let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
        if !is_loading {
            book.work_off();
        }
        for x in [HIGH, before] {
            frame(&mut instance, &table, x);
            table.clock.advance(PERIOD);
        }
        table.clock.advance(century);
        let first = frame(&mut instance, &table, HIGH);
        let why = Parked::ClockOutOfRange(text.to_owned());
        assert_eq!(first.answer, parked(why.clone()));
        // It is a record like any other, of the run that was.
        assert_eq!((first.run.number, first.inputs.len()), (1, 1));
        assert_eq!(first.engine_time, PERIOD * 2 + century);
        assert_eq!(first.due, first.read_at.monotonic());

        stays_parked(&mut instance, &table, &why, first.run);
        let line = format!(
            "ERROR a fault rule is parked until the node starts again rule=\"MADE-UP\" run=1 \
             why=its times are wrong: {text}"
        );
        assert_eq!(log.lines(), [line]);
    }
}

#[test]
fn a_frame_that_the_engine_refuses_parks_nothing_however_often_and_the_rule_goes_on() {
    let log = Log::new();
    let table = Table::new();
    let mut instance = start(&table);
    frame(&mut instance, &table, HIGH);
    assert_eq!(instance.state(), InstanceState::Running);
    for _ in 0..1000 {
        table.clock.advance(PERIOD);
        let refused = frame(&mut instance, &table, 0.0).answer;
        assert!(
            matches!(
                refused,
                Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
            ),
            "{refused:?}"
        );
        assert_eq!(instance.state(), InstanceState::Holding);
    }
    table.clock.advance(PERIOD);
    assert_eq!(frame(&mut instance, &table, HIGH).outputs.len(), 3);
    assert_eq!(instance.state(), InstanceState::Running);
    assert_eq!(log.lines(), [""; 0]);
}

/// The engine refuses once. A second try would give an engine.
#[test]
fn an_engine_that_is_not_built_parks_at_once_on_either_thread_and_nobody_tries_again() {
    // Which engine it is: that of the start, that after a gap, or that after a panic.
    for which in ["first", "after a gap", "after a panic"] {
        let log = Log::new();
        let table = Table::new();
        let book = OrderBook::default();
        let mut instance = Instance::start_due_in(&book, table.bound(), table.now());
        let faults = Arc::clone(&instance.rule.program.faults);
        let runs = if which == "first" {
            1
        } else {
            book.work_off();
            frame(&mut instance, &table, HIGH);
            // One is missed, or the next one panics.
            table.clock.advance(PERIOD * 2);
            2
        };
        if which == "after a panic" {
            faults.panic_at(&[Place::Frame]);
            frame(&mut instance, &table, HIGH);
            table.clock.advance(PERIOD);
        }
        faults.refuse_engines(1);
        book.work_off();
        let first = frame(&mut instance, &table, HIGH);
        let Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(why))) = &first.answer
        else {
            panic!("{which}: {first:?}");
        };
        let Parked::EngineNotBuilt(text) = why else {
            panic!("{which}: {why:?}");
        };
        assert!(!text.is_empty());
        assert_eq!((first.run.number, first.inputs.len()), (runs, 1), "{which}");
        let run = first.run;
        stays_parked(&mut instance, &table, &why.clone(), run);
        let line = format!("run={runs} why=its engine cannot be made: {text}");
        let lines = log.lines();
        let parked: Vec<_> = lines.iter().filter(|it| it.contains(&line)).collect();
        assert_eq!(parked.len(), 1, "{which}: {lines:?}");
    }
}

/// The program of an instance that nothing else has yet.
fn program_of(rule: &mut BoundRule) -> &mut Program {
    Arc::get_mut(&mut rule.program).unwrap()
}

/// Nothing at the pin gives such an engine, so the host's own record of the program is changed instead.
#[test]
fn an_engine_whose_outputs_are_not_the_programs_in_name_type_or_place_is_never_run() {
    type Change = fn(&mut Program);
    let rows: [(Change, &str); 4] = [
        // Two numbers. A frame would be read as if nothing were wrong.
        (
            |program| program.outputs.swap(1, 2),
            "yRatio, a number, is in the place of yTime, a number",
        ),
        (
            |program| program.outputs[2].name = "yHours".into(),
            "yTime, a number, is in the place of yHours, a number",
        ),
        (
            |program| program.outputs[1].kind = kelva_points::point::Kind::Boolean,
            "yRatio, a number, is in the place of yRatio, on or off",
        ),
        (
            |program| drop(program.outputs.pop()),
            "there are 3, and not 2",
        ),
    ];
    for (change, difference) in rows {
        let table = Table::new();
        let mut rule = table.bound();
        change(program_of(&mut rule));
        let mut instance = Instance::start_due(rule, table.now());
        let first = frame(&mut instance, &table, HIGH);
        let text = format!("its outputs are not the program's: {difference}");
        let why = Parked::EngineNotBuilt(text);
        assert_eq!(first.answer, parked(why.clone()));
        stays_parked(&mut instance, &table, &why, first.run);
    }
}
