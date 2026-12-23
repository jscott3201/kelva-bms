//! The span of made-up programs, and that it is the time the engine takes.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use super::*;
use crate::rule::{FaultRule, Made};
use crate::tests::made_up_rule::{Block, VECTORS, load, program};

const HIGH: Block = ("high", "Reals.GreaterThreshold", &[("t", 0.1)]);
const CARD: &str = "---\nseverity: 3\n---\n";

/// The rule with these blocks behind the one that says whether `x` is high.
fn rule(blocks: &[Block], wires: &[(&str, &str)]) -> Result<FaultRule, RuleError> {
    let blocks = [&[HIGH], blocks].concat();
    let wires = [&[("x", "high.u")], wires].concat();
    load(&program(&blocks, &wires), VECTORS, CARD, &["yOther"])
}

/// How long a program takes to say that there is a fault, from the frame in which `x` goes high. That is
/// the second frame: by default a delay lets through what is there in the first.
fn time_to_fault(rule: &FaultRule) -> u64 {
    let program = rule.program();
    let Made { mut engine, slots } = program.make().unwrap();
    let step = rule.period().seconds();
    for frame in 0..1000 {
        let x = if frame == 0 { 0.0 } else { 1.0 };
        let x = [oce_api::Value::Real(x)];
        let time = (frame * step) as f64;
        let outputs = engine.execute_slots(&slots, time, &x).unwrap();
        let fault = outputs.outputs().nth(program.fault).unwrap();
        if matches!(fault, oce_api::Value::Boolean(true)) {
            return (frame - 1) * step;
        }
    }
    panic!("no fault in 1000 frames");
}

fn delay<'a>(name: &'a str, time: &'a [(&'a str, f64)]) -> Block<'a> {
    (name, "Logical.TrueDelay", time)
}

#[test]
fn delays_in_a_row_add_up_and_a_retuned_one_moves_the_span() {
    let in_a_row = [
        ("high.y", "first.u"),
        ("first.y", "second.u"),
        ("second.y", "yFault"),
    ];
    for (first, second, span) in [
        (10.0, 15.0, 25),
        (20.0, 15.0, 35),
        (10.0, 600.0, 610),
        (0.0, 15.0, 15),
        (-3.0, 15.0, 15),
        // A delay ends in a frame: each of these takes two.
        (7.0, 7.0, 20),
        (5.1, 10.0, 20),
    ] {
        let (first, second) = ([("delayTime", first)], [("delayTime", second)]);
        let blocks = [delay("first", &first), delay("second", &second)];
        let rule = rule(&blocks, &in_a_row).unwrap();
        assert_eq!(rule.settling().as_secs(), span, "{first:?} {second:?}");
        assert_eq!(time_to_fault(&rule), span, "{first:?} {second:?}");
    }
}

#[test]
fn delays_side_by_side_do_not_add_up() {
    let (short, long) = ([("delayTime", 10.0)], [("delayTime", 15.0)]);
    for (join, first) in [("Logical.And", 15), ("Logical.Or", 10)] {
        let rule = rule(
            &[
                delay("short", &short),
                delay("long", &long),
                ("join", join, &[]),
            ],
            &[
                ("high.y", "short.u"),
                ("high.y", "long.u"),
                ("short.y", "join.u1"),
                ("long.y", "join.u2"),
                ("join.y", "yFault"),
            ],
        )
        .unwrap();
        assert_eq!(rule.settling().as_secs(), 15, "{join}");
        // One of two faults may show earlier. Only then does the program know of both.
        assert_eq!(time_to_fault(&rule), first, "{join}");
    }
}

#[test]
fn the_longest_path_counts_where_paths_part_and_meet_again() {
    // 5 s, then 10 s beside 20 s, then 15 s.
    let times = [5.0, 10.0, 20.0, 15.0].map(|time| [("delayTime", time)]);
    let rule = rule(
        &[
            delay("first", &times[0]),
            delay("short", &times[1]),
            delay("long", &times[2]),
            ("join", "Logical.And", &[]),
            delay("last", &times[3]),
        ],
        &[
            ("high.y", "first.u"),
            ("first.y", "short.u"),
            ("first.y", "long.u"),
            ("short.y", "join.u1"),
            ("long.y", "join.u2"),
            ("join.y", "last.u"),
            ("last.y", "yFault"),
        ],
    )
    .unwrap();
    assert_eq!(rule.settling().as_secs(), 40);
    assert_eq!(time_to_fault(&rule), 40);
}

#[test]
fn a_delay_that_the_fault_does_not_wait_for_does_not_count() {
    let time = [("delayTime", 600.0)];
    let rule = rule(
        &[delay("aside", &time)],
        &[
            ("high.y", "yFault"),
            ("high.y", "aside.u"),
            ("aside.y", "yOther"),
        ],
    )
    .unwrap();
    assert_eq!(rule.settling(), Duration::ZERO);
    assert_eq!(time_to_fault(&rule), 0);
}

#[test]
fn a_block_without_a_known_time_is_refused_by_its_name() {
    let after_x = |block: Block, name: &'static str| {
        let (input, output) = (format!("{name}.u"), format!("{name}.y"));
        let blocks = [block, HIGH];
        let wires = [("x", &*input), (&*output, "high.u"), ("high.y", "yFault")];
        load(&program(&blocks, &wires), VECTORS, CARD, &[])
    };
    let mean = after_x(("mean", "Reals.MovingAverage", &[("delta", 60.0)]), "mean");
    let sample: Block = ("sample", "Discrete.Sampler", &[("samplePeriod", 60.0)]);
    let sample = after_x(sample, "sample");

    // A source that moves with time by itself.
    let blocks: [Block; 2] = [("clock", "Reals.Sources.CivilTime", &[]), HIGH];
    let wires = [("clock.y", "high.u"), ("high.y", "yFault")];
    let clock = load(&program(&blocks, &wires), VECTORS, CARD, &[]);

    // A fault that stays on once it was: a loop through what the last frame gave.
    let latch = rule(
        &[("either", "Logical.Or", &[]), ("last", "Logical.Pre", &[])],
        &[
            ("high.y", "either.u1"),
            ("last.y", "either.u2"),
            ("either.y", "last.u"),
            ("either.y", "yFault"),
        ],
    );
    for (refused, name) in [
        (mean, "mean"),
        (sample, "sample"),
        (clock, "clock"),
        (latch, "last"),
    ] {
        assert!(
            matches!(&refused, Err(RuleError::NoKnownSpan(block)) if block == name),
            "{name}: {refused:?}"
        );
    }
}

#[test]
fn a_comparison_is_refused_by_its_name_when_it_has_a_hysteresis_and_only_then() {
    let compare = |class, parameters: &[(&str, f64)]| {
        let blocks: [Block; 2] = [
            ("limit", "Reals.Sources.Constant", &[("k", 0.1)]),
            ("band", class, parameters),
        ];
        let wires: &[_] = if class.ends_with("Threshold") {
            &[("x", "band.u"), ("band.y", "yFault")]
        } else {
            &[
                ("x", "band.u1"),
                ("limit.y", "band.u2"),
                ("band.y", "yFault"),
            ]
        };
        load(&program(&blocks, wires), VECTORS, CARD, &[])
    };
    for class in [
        "Reals.Greater",
        "Reals.GreaterThreshold",
        "Reals.Less",
        "Reals.LessThreshold",
    ] {
        for without in [&[][..], &[("h", 0.0)]] {
            let rule = compare(class, without).unwrap();
            assert_eq!(rule.settling(), Duration::ZERO, "{class}");
        }
        let refused = compare(class, &[("h", 0.05)]);
        assert!(
            matches!(&refused, Err(RuleError::NoKnownSpan(block)) if block == "band"),
            "{class}: {refused:?}"
        );
    }
}

/// The graph of a program, as the engine gives it.
fn topology(blocks: &[Block], wires: &[(&str, &str)]) -> Topology {
    let mut engine = oce_api::Engine::new();
    let cxf = program(blocks, wires).to_string();
    engine.load_cxf(cxf.as_bytes()).unwrap();
    engine.topology()
}

fn span(topology: &Topology) -> Result<Duration, RuleError> {
    of(
        topology,
        "urn:made-up.",
        Period::for_fault_rule(5.0).unwrap(),
    )
}

#[test]
fn a_path_that_ends_at_no_input_of_the_program_is_refused_by_the_name_of_its_end() {
    // The engine gives no such graph. If it ever did, the span of what is missing would not be zero.
    let whole = topology(
        &[HIGH, delay("held", &[("delayTime", 15.0)])],
        &[("x", "high.u"), ("high.y", "held.u"), ("held.y", "yFault")],
    );
    assert_eq!(span(&whole).unwrap(), Duration::from_secs(15));

    let mut input_unknown = whole.clone();
    input_unknown.external_inputs.clear();
    let mut wire_gone = whole.clone();
    wire_gone.connections.clear();
    let mut source_unknown = whole.clone();
    source_unknown.connections[0].from = "urn:made-up.nowhere.y".into();
    let mut driver_unknown = whole.clone();
    driver_unknown.boundary_outputs[0].driver_path = "urn:made-up.nowhere.y".into();
    for (broken, name) in [
        (input_unknown, "x"),
        (wire_gone, "held.u"),
        (source_unknown, "nowhere.y"),
        (driver_unknown, "nowhere.y"),
    ] {
        let refused = span(&broken);
        assert!(
            matches!(&refused, Err(RuleError::NoKnownSpan(end)) if end == name),
            "{name}: {refused:?}"
        );
    }
}

#[test]
fn an_input_that_is_the_fault_output_as_well_waits_for_nothing() {
    let mut straight_through = topology(
        &[HIGH],
        &[("x", "high.u"), ("high.y", "yOther"), ("x", "yFault")],
    );
    assert_eq!(span(&straight_through).unwrap(), Duration::ZERO);

    // That some other output is an input says nothing of this one.
    straight_through.pass_through[0].output = "urn:made-up.yOther".into();
    let refused = span(&straight_through);
    assert!(
        matches!(&refused, Err(RuleError::NoKnownSpan(end)) if end == "yFault"),
        "{refused:?}"
    );
}

#[test]
fn a_loop_of_blocks_that_remember_nothing_is_refused_and_ends() {
    // The engine refuses such a program before anyone asks for its span, so the loop is made here.
    let blocks: [Block; 3] = [
        HIGH,
        ("either", "Logical.Or", &[]),
        ("both", "Logical.And", &[]),
    ];
    let wires = [
        ("x", "high.u"),
        ("high.y", "either.u1"),
        ("high.y", "both.u1"),
        ("either.y", "both.u2"),
        ("both.y", "yFault"),
        ("high.y", "either.u2"),
    ];
    let mut topology = topology(&blocks, &wires);
    assert_eq!(span(&topology).unwrap(), Duration::ZERO);

    let back = topology
        .connections
        .iter_mut()
        .find(|connection| connection.to.ends_with("either.u2"))
        .unwrap();
    back.from = "urn:made-up.both.y".into();
    let refused = span(&topology);
    assert!(
        matches!(refused, Err(RuleError::NoKnownSpan(_))),
        "{refused:?}"
    );
}

#[test]
fn the_library_rule_settles_for_the_longer_of_its_two_proof_times() {
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    let rule = FaultRule::load(bundle).unwrap();
    assert_eq!(rule.settling(), Duration::from_secs(15));
}
