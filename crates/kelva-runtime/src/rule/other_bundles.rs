//! Rules of the library that a node may not run yet, loaded past the list of those that it may.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::id::PointId;
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Value, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;

use super::{FaultRule, RuleError};
use crate::binding::InputBinding;
use crate::frame::{Answer, NotEvaluated};
use crate::instance::Instance;

/// The rule of the library with this id, which no node can load.
fn load(id: &str) -> Result<FaultRule, RuleError> {
    let bundle = open_control_library::bundle(id).unwrap();
    let refused = FaultRule::load(bundle);
    assert!(matches!(refused, Err(RuleError::NotAdmitted(_))));
    FaultRule::from_parts(
        id,
        bundle.graph(),
        bundle.vectors(),
        bundle.card(),
        &["yWindowValid"],
    )
}

/// AHU-0018: a supply fan runs while nobody is in the building and nobody has overridden it. The fault is
/// there when the node starts, and the rule has two delays one after the other, of 30 and of 15 minutes.
#[test]
fn a_fault_that_is_there_at_the_start_is_not_called_clear_while_two_delays_run_out() {
    let rule = load("AHU-0018").unwrap();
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
    let mut instance = Instance::start(bound, clock.clock().now());

    for minute in 0..60 {
        for &(id, _, on) in &points {
            let observation = Observation {
                value: Ok(Value::Boolean(on)),
                flags: None,
                via: Via::Poll,
                arrived: clock.clock().now(),
            };
            intake.take(id, observation).unwrap();
        }
        let frame = instance.step(|| clock.clock().now(), &latest).unwrap();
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
    let refused = load("FCU-0001").unwrap_err();
    assert!(
        matches!(&refused, RuleError::UnsupportedType(name) if name == "Operating_Mode_Status"),
        "{refused:?}"
    );
}
