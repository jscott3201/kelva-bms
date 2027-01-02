//! Rules of the library that a node may not run yet, loaded past the list of those that it may.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::id::PointId;
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Value, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use oce_api::{Engine, ExecutionMode, FrameSlots};
use serde_json::Value as Json;

use super::measures::program;
use crate::binding::InputBinding;
use crate::continuity::Grid;
use crate::frame::{Answer, NotEvaluated};
use crate::instance::Instance;
use crate::rule::{
    FaultRule, Footprint, Made, ProgramIdentity, ProgramKey, RestartClass, RuleError, Severity,
    TABLE,
};
use crate::tests::made_up_rule::read;

/// The rule of the library with this id, which no node can load. `outputs` are those beside `yFault`.
pub(crate) fn load(id: &str, outputs: &[&str]) -> Result<FaultRule, RuleError> {
    let bundle = open_control_library::bundle(id).unwrap();
    let refused = FaultRule::load(bundle);
    assert!(matches!(refused, Err(RuleError::NotAdmitted(_))));
    let (graph, vectors, card) = (bundle.graph(), bundle.vectors(), bundle.card());
    let class = RestartClass::of(TABLE, id, ProgramKey::of(graph))?;
    FaultRule::from_parts(id, graph, vectors, card, outputs, class)
}

/// The same for a rule that the engine and the library load and the node does not take. It cannot tell from the blocks of
/// the program for how long a fresh one holds a fault back, so the test says it. Of some it cannot read the card either: one
/// parameter there is for two blocks.
pub(crate) fn load_settling_in(id: &str, outputs: &[&str], settling: Duration) -> FaultRule {
    let refused = load(id, outputs);
    assert!(
        matches!(refused, Err(RuleError::NoKnownSpan(_) | RuleError::Card(_))),
        "{id}: {refused:?}"
    );
    let graph = open_control_library::bundle(id).unwrap().graph();
    let (program, period, _) = program(id);
    let mut engine = Engine::new();
    engine.load_cxf(graph).unwrap();
    let program = Arc::new(program);
    FaultRule {
        id: id.to_owned(),
        identity: ProgramIdentity::new(graph, &engine.content_id().unwrap()),
        grid: Grid::new(period).unwrap(),
        settling,
        severity: Severity::Warning,
        restart_class: RestartClass::of(TABLE, id, program.key).unwrap(),
        timers: Vec::new(),
        footprint: Footprint::of(&program, graph.len() as u64),
        program,
    }
}

/// AHU-0018: a supply fan runs while nobody is in the building and nobody has overridden it. The fault is
/// there when the node starts, and the rule has two delays one after the other, of 30 and of 15 minutes.
#[test]
fn a_fault_that_is_there_at_the_start_is_not_called_clear_while_two_delays_run_out() {
    let rule = load("AHU-0018", &[]).unwrap();
    assert_eq!(rule.settling(), Duration::from_secs(45 * 60));
    let period = Duration::from_secs(60);
    assert_eq!(rule.period().seconds(), period.as_secs());

    let inputs = [
        ("Fan_On_Off_Status__Supply_Fan", true),
        ("Occupancy_Command", false),
        ("Overridden_Status", false),
    ];
    let points: Vec<_> = (1..)
        .zip(inputs)
        .map(|(number, (name, on))| {
            let id = PointId::mint(UNIX_EPOCH, [number; 10]).unwrap();
            (id, name, on)
        })
        .collect();
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
    let table = points.iter().map(|&(id, name, _)| Point {
        id,
        name: FieldText::new(name),
        accepts: Accepts::Boolean,
        stale_after: period * 3,
        enabled: true,
    });
    let intake = Intake::new(table, clock.clock(), 1).unwrap();
    let latest = intake.latest_values();
    let bindings = points
        .iter()
        .map(|&(id, name, _)| InputBinding::new(name, id));
    let bound = rule.bind(bindings, &latest).unwrap();
    let mut instance = Instance::start_due(bound, clock.clock().now());

    for minute in 0..60 {
        for &(id, _, on) in &points {
            let observation = Observation {
                value: Ok(Value::Boolean(on)),
                unit_stated: false,
                flags: None,
                via: Via::Poll,
                arrived: clock.clock().now(),
            };
            intake.take(id, observation).unwrap();
        }
        let frame = instance.step(|| read(&clock), &latest).unwrap();
        assert_eq!(frame.engine_time, period * minute);
        let expected = if minute < 45 {
            Answer::NotEvaluated(NotEvaluated::Restarted)
        } else {
            Answer::Fault
        };
        assert_eq!(frame.answer, expected, "after {minute} minutes");
        clock.advance(period);
    }
}

/// FCU-0001 reads the state of a fan coil, which is a whole number, and the host gives none yet. When it
/// does, this rule needs a test of its own: its `yWindowValid` is true before its sum has run.
#[test]
fn a_rule_that_reads_a_whole_number_is_refused() {
    let refused = load("FCU-0001", &["yWindowValid"]).unwrap_err();
    assert!(
        matches!(&refused, RuleError::UnsupportedType(name) if name == "Operating_Mode_Status"),
        "{refused:?}"
    );
}

/// Each of these divides by a number that a healthy building brings to zero: outdoor air as warm as the
/// return air, or a box whose airflow setpoint is 0. The engine that a node runs refuses a frame with an
/// infinite result, so the library guards the divisor, and has a scenario for it.
#[test]
fn a_rule_that_divides_judges_every_scenario_as_the_library_expects_and_no_frame_is_refused() {
    for (id, can_judge, zero_divisor) in [
        ("AHU-0006", "yTempDeltaOk", "zero_denominator_divide_guard"),
        ("AHU-0021", "yTempDeltaOk", "zero_separation_divide_guard"),
        ("AHU-0030", "yTempDeltaOk", "zero_separation_divide_guard"),
        (
            "VAV-0004",
            "ySetpointOk",
            "night_setback_zero_setpoint_divide_guard",
        ),
    ] {
        let rule = load(id, &[can_judge]).unwrap();
        let bundle = open_control_library::bundle(id).unwrap();
        let vectors: Json = serde_json::from_slice(bundle.vectors()).unwrap();
        let scenarios = vectors["scenarios"].as_array().unwrap();
        assert!(
            scenarios.iter().any(|one| one["name"] == zero_divisor),
            "{id}"
        );
        for scenario in scenarios {
            let Made { mut engine, slots } = rule.program().make().unwrap();
            assert_eq!(engine.execution_mode(), ExecutionMode::Checked);
            replay(id, &vectors["clock"], scenario, (&mut engine, &slots));

            let mut reference = Engine::with_execution_mode(ExecutionMode::Reference);
            reference.load_cxf(bundle.graph()).unwrap();
            assert_eq!(reference.execution_mode(), ExecutionMode::Reference);
            let slots = reference.frame_slots().unwrap();
            replay(id, &vectors["clock"], scenario, (&mut reference, &slots));
        }
    }
}

/// Runs one scenario of a rule's vectors in a fresh engine. It fails at a frame that the engine refuses,
/// and at an output that is not the expected one.
fn replay(id: &str, clock: &Json, scenario: &Json, (engine, slots): (&mut Engine, &FrameSlots)) {
    let name = format!("{id}, {}, {:?}", scenario["name"], engine.execution_mode());
    let step = clock["step_s"].as_u64().unwrap();
    let horizon = clock["horizon_s"].as_u64().unwrap();
    let own_name = |path: &str| path.rsplit('.').next().unwrap().to_owned();
    let inputs = scenario["inputs"].as_object().unwrap();
    assert_eq!(inputs.len(), slots.inputs().len(), "{name}");

    let mut frames = Vec::new();
    for time in (0..=horizon).step_by(usize::try_from(step).unwrap()) {
        let input = |path: &str| oce_api::Value::Real(at(&inputs[&own_name(path)], time));
        let values: Vec<_> = slots
            .inputs()
            .iter()
            .map(|slot| input(&slot.path))
            .collect();
        let accepted = engine
            .execute_slots(slots, time as f64, &values)
            .unwrap_or_else(|refusal| panic!("{name} at {time} s: {refusal}"));
        frames.push((time, accepted.outputs().cloned().collect::<Vec<_>>()));
    }
    let expectations = scenario["expect"].as_array().unwrap();
    assert!(!expectations.is_empty(), "{name} expects nothing");
    for expected in expectations {
        let output = expected["output"].as_str().unwrap();
        let mut paths = slots.outputs().iter();
        let slot = paths.position(|path| own_name(path) == output).unwrap();
        let from = expected["from_s"].as_u64().unwrap();
        let to = expected["to_s"].as_u64().unwrap();
        let on = expected["equals"].as_bool().unwrap();
        let mut compared = 0;
        for (time, outputs) in &frames {
            if (from..=to).contains(time) {
                let is_on = outputs[slot].as_boolean().unwrap();
                assert_eq!(is_on, on, "{name}: {output} at {time} s");
                compared += 1;
            }
        }
        assert_eq!(compared, (to - from) / step + 1, "{name}: {output}");
    }
}

fn at(input: &Json, time: u64) -> f64 {
    given(input, time).as_f64().unwrap()
}

/// The value of an input at `time`: one value for all of the scenario, or the last change so far.
pub(crate) fn given(input: &Json, time: u64) -> &Json {
    match input {
        Json::Array(changes) => {
            let so_far = |change: &&Json| change["t"].as_u64().unwrap() <= time;
            &changes.iter().rfind(so_far).unwrap()["value"]
        }
        constant => constant,
    }
}
