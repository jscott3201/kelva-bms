//! Frames in which the engine answers in another shape than the rule's program promises.
//!
//! The engine at the pin keeps every answer to the program that it loaded, so the stand-in is a real
//! engine that runs another program: the made-up rule's blocks, with the outputs wired otherwise. The
//! instance is given it in place of its own engine, which is how it would meet such an answer.

use kelva_points::sample::Value;
use oce_api::{Engine, FrameSlots};

use crate::instance::*;
use crate::tests::made_up_rule::{self, Block, Table};

const PERIOD: Duration = Duration::from_secs(5);

/// `x` for which the made-up rule sees what it looks for.
const HIGH: f64 = 2.0;

/// The outputs of the made-up rule's own program.
const OWN: &[(&str, &str)] = &[
    ("held.y", "yFault"),
    ("ratio.y", "yRatio"),
    ("clock.y", "yTime"),
];

/// An engine of the made-up rule's blocks, whose program has these outputs: each a wire from a block's
/// output, or from `x`, to an output of the program.
pub(super) fn stand_in(outputs: &[(&str, &str)]) -> (Engine, FrameSlots) {
    let blocks: &[Block] = &[
        ("one", "Reals.Sources.Constant", &[("k", 1.0)]),
        ("ratio", "Reals.Divide", &[]),
        ("high", "Reals.GreaterThreshold", &[("t", 0.1)]),
        ("held", "Logical.TrueDelay", &[("delayTime", 15.0)]),
        ("clock", "Reals.Sources.CivilTime", &[]),
    ];
    let mut wires = vec![
        ("one.y", "ratio.u1"),
        ("x", "ratio.u2"),
        ("ratio.y", "high.u"),
        ("high.y", "held.u"),
    ];
    wires.extend_from_slice(outputs);
    made_up_rule::engine_of(&made_up_rule::program(blocks, &wires))
}

/// Answers that do not fit the made-up rule, each with what the record says of it.
pub(super) const MISFITS: &[(&[(&str, &str)], &str)] = &[
    // Too few: yTime is missing.
    (
        &[("held.y", "yFault"), ("ratio.y", "yRatio")],
        "2 values came for its 3 outputs, and none for yTime",
    ),
    // Too few, and yFault is not among them. Read in order, yRatio would stand in its place.
    (
        &[("ratio.y", "yRatio"), ("clock.y", "yTime")],
        "2 values came for its 3 outputs, and none for yTime",
    ),
    // One too many.
    (
        &[
            ("held.y", "yFault"),
            ("ratio.y", "yRatio"),
            ("clock.y", "yTime"),
            ("x", "yX"),
        ],
        "4 values came for its 3 outputs, the last of them yTime",
    ),
    // yRatio is on or off.
    (
        &[
            ("held.y", "yFault"),
            ("high.y", "yRatio"),
            ("clock.y", "yTime"),
        ],
        "yRatio came as on or off, and it was a number at load",
    ),
    // yFault is a number, which is never on.
    (
        &[
            ("ratio.y", "yFault"),
            ("ratio.y", "yRatio"),
            ("clock.y", "yTime"),
        ],
        "yFault came as a number, and it was on or off at load",
    ),
];

fn start(table: &Table) -> Instance {
    Instance::start_due(table.bound(), table.now())
}

/// A new value of `x`, and the frame that is due.
fn frame(instance: &mut Instance, table: &Table, x: f64) -> Frame {
    table.take(x, None);
    instance.step(|| table.reads(), &table.latest).unwrap()
}

fn refusal(text: &str) -> Answer {
    let text = format!("its answer does not fit the program: {text}");
    Answer::NotEvaluated(NotEvaluated::EngineRefused(text))
}

/// The frames of a fresh run that follow a refused frame: they settle and then see the fault, from
/// the instance's own program.
fn fresh_run_after_a_refusal(instance: &mut Instance, table: &Table, run: u64) {
    table.clock.advance(PERIOD);
    let next = frame(instance, table, HIGH);
    assert_eq!((next.number, next.run.number), (0, run));
    // Nothing accepted the refused frame, so its instant has none.
    assert_eq!(next.run.cause, RunStart::FrameMissed);
    assert!(next.continuous);
    let names: Vec<&str> = next.outputs.iter().map(|output| &*output.name).collect();
    assert_eq!(names, ["yFault", "yRatio", "yTime"]);
    for settling in 0..3 {
        let restarted = if settling == 0 {
            next.clone()
        } else {
            frame(instance, table, HIGH)
        };
        let reason = Answer::NotEvaluated(NotEvaluated::Restarted);
        assert_eq!(restarted.answer, reason, "{settling}");
        table.clock.advance(PERIOD);
    }
    let settled = frame(instance, table, HIGH);
    assert_eq!((settled.answer, settled.run.number), (Answer::Fault, run));
}

#[test]
fn the_stand_in_with_the_rules_own_outputs_answers_as_the_rule_does() {
    // So what the cases below see comes from the wiring of the outputs alone.
    let table = Table::new();
    let mut own = start(&table);
    let mut stood_in = start(&table);
    stood_in.answer_with(stand_in(OWN), HIGH);
    for _ in 0..6 {
        let (own, stood_in) = (
            frame(&mut own, &table, HIGH),
            frame(&mut stood_in, &table, HIGH),
        );
        assert_eq!(own, stood_in);
        table.clock.advance(PERIOD);
    }
}

#[test]
fn an_answer_of_the_wrong_shape_is_refused_with_the_output_named_and_never_accepted() {
    for (outputs, text) in MISFITS {
        let table = Table::new();
        let mut instance = start(&table);
        for _ in 0..3 {
            frame(&mut instance, &table, HIGH);
            table.clock.advance(PERIOD);
        }
        // The run has settled, so a frame that fits would say fault or clear.
        assert_eq!(frame(&mut instance, &table, HIGH).answer, Answer::Fault);
        table.clock.advance(PERIOD);

        instance.answer_with(stand_in(outputs), HIGH);
        let refused = frame(&mut instance, &table, HIGH);
        assert_eq!(refused.answer, refusal(text));
        assert_eq!(refused.outputs, [], "{text}");
        assert!(!refused.continuous);
        assert!(!refused.out_of_service_input);
        assert_eq!((refused.number, refused.run.number), (4, 1));
        assert_eq!(refused.inputs[0].value, Some(Value::Number(HIGH)));

        fresh_run_after_a_refusal(&mut instance, &table, 2);
    }
}

#[test]
fn a_refused_answer_before_a_restart_and_in_the_first_frame_after_it_leaves_no_trace() {
    let table = Table::new();
    let mut before = start(&table);
    frame(&mut before, &table, HIGH);
    table.clock.advance(PERIOD);
    let (outputs, text) = MISFITS[0];
    before.answer_with(stand_in(outputs), HIGH);
    assert_eq!(frame(&mut before, &table, HIGH).answer, refusal(text));
    drop(before);

    // The instance starts again, and its very first frame is answered in the wrong shape.
    table.clock.advance(PERIOD);
    let mut after = start(&table);
    let (outputs, text) = MISFITS[4];
    after.answer_with(stand_in(outputs), HIGH);
    let first = frame(&mut after, &table, HIGH);
    assert_eq!(first.answer, refusal(text));
    assert_eq!((first.number, first.run.number), (0, 1));
    assert_eq!(first.run.cause, RunStart::Load);

    fresh_run_after_a_refusal(&mut after, &table, 2);
}

/// Each row: what the first frame after the report reads, and the outputs of its engine, which refuses zero. A tracker finds
/// a step in the next one, and is not the first who tells of it.
#[test]
fn a_frame_that_is_refused_leaves_a_report_of_a_step_in_force() {
    for (x, outputs) in [(0.0, OWN), (HIGH, MISFITS[0].0)] {
        let table = Table::new();
        let book = OrderBook::default();
        let now = table.now();
        let mut instance = Instance::start_due_told(&book, &table.losses, table.bound(), now);
        book.work_off();
        instance.answer_with(stand_in(outputs), HIGH);
        table.lose_an_hour();
        table.clock.advance(Duration::from_secs(1));
        let refused = frame(&mut instance, &table, x).answer;
        let is_refused = matches!(
            refused,
            Answer::NotEvaluated(NotEvaluated::EngineRefused(_))
        );
        assert!(is_refused, "{refused:?}");
        table.clock.advance(PERIOD);
        let faults = &instance.rule.program.faults;
        faults.go_back_at(Place::Judge, WentBack::Reading);
        frame(&mut instance, &table, HIGH);
        assert_eq!(table.losses.count(), 1);
    }
}
