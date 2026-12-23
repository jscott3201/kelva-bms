//! What parks an instance for good, but for panics, and what does not.

use kelva_base::supervision::Heartbeat;

use super::*;
use crate::loader::Loader;
use crate::rule::Program;

/// What a frame of a parked instance says.
fn parked(why: Parked) -> Answer {
    Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Parked(why)))
}

/// Runs some frames of a parked instance, on inputs that pass and on one that does not. Every one says why, and none
/// has run anything.
fn stays_parked(instance: &mut Instance, table: &Table, why: &Parked, run: Run) {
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
             why=the engine has no place for its time: {text}"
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

/// Three rules of one revision of a program: one runs already, the loader hangs in the engine of the next, and the last one
/// waits behind that. The instance of the first runs on until it needs an engine itself.
#[test]
fn a_program_that_hangs_the_loader_parks_each_rule_that_waits_for_it_or_asks_for_it_later() {
    let book = OrderBook::default();
    let tables = [(); 3].map(|()| Table::new());
    let start = |table: &Table| Instance::start_due_in(&book, table.bound(), table.now());
    let [of_runs, of_at, of_waits] = &tables;
    let mut runs = start(of_runs);
    book.work_off();
    assert_eq!(frame(&mut runs, of_runs, HIGH).outputs.len(), 3);

    let mut at = start(of_at);
    let hangs = at.rule.program.faults.hang();
    let loader = Loader::start(&book, Heartbeat::default()).unwrap();
    hangs.until_it_hangs();
    let mut waits = start(of_waits);
    for (instance, table) in [(&mut at, of_at), (&mut waits, of_waits)] {
        frame(instance, table, HIGH);
        assert_eq!(instance.state(), InstanceState::Loading);
        table.clock.advance(PERIOD);
    }

    // The next loader.
    book.work_off();
    let why = Parked::EngineBuildStalled;
    for (instance, table) in [(&mut at, of_at), (&mut waits, of_waits)] {
        let first = frame(instance, table, HIGH);
        assert_eq!((first.answer, first.inputs.len()), (parked(why.clone()), 1));
        stays_parked(instance, table, &why, first.run);
    }
    of_runs.clock.advance(PERIOD);
    assert_eq!(frame(&mut runs, of_runs, HIGH).outputs.len(), 3);

    runs.rule.program.faults.panic_at(&[Place::Frame]);
    of_runs.clock.advance(PERIOD);
    frame(&mut runs, of_runs, HIGH);
    assert_eq!(runs.state(), InstanceState::Loading);
    book.work_off();
    of_runs.clock.advance(PERIOD);
    let first = frame(&mut runs, of_runs, HIGH);
    assert_eq!(first.answer, parked(why.clone()));
    stays_parked(&mut runs, of_runs, &why, first.run);

    // What the first loader still hands over changes nothing.
    drop(hangs);
    assert_eq!(loader.stop(), Ok(()));
    let run = at.program.run;
    stays_parked(&mut at, of_at, &why, run);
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
