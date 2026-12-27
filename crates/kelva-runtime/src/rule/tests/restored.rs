//! Engines that go on from a snapshot, for rules of the library, and what an engine refuses.

use std::time::Duration;

use kelva_base::clock::BootId;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::id::EquipmentId;
use serde_json::Value as Json;

use super::measures::program;
use super::other_bundles::given;
use super::*;
use crate::gap::Mark;
use crate::snapshot::{Checked, InstanceName, LastFrame, Refusal, Snapshot, ThisStart};
use crate::tests::faults::Place;

/// The snapshot of a rule whose engine has this state, after a frame at `seconds`. It has passed the checks.
fn checked(state: Vec<u8>, seconds: u64) -> Checked {
    let table = Table::new();
    let equipment = EquipmentId::mint(std::time::UNIX_EPOCH, [1; 10]).unwrap();
    let name = InstanceName::of(&table.bound(), equipment);
    let node = |number| ThisStart {
        number,
        boot: BootId::new("boot-1").unwrap(),
        build: "0.1.0".to_owned(),
    };
    let reading = SimulatedTrust::trusted().trust().read(&table.clock.clock());
    let last = LastFrame {
        mark: Mark::of(&node(1).boot, reading),
        silence_left: None,
    };
    let frame = (0, Duration::from_secs(seconds));
    let snapshot = Snapshot::of(&name, &node(1), frame, &last, state);
    snapshot.passes(&name, &node(2)).unwrap()
}

fn state(made: &Made) -> Vec<u8> {
    made.engine.state_snapshot().unwrap().into_bytes()
}

/// AHU-0022 has the largest state of the library, over 540 KB of windows that fill up. Each scenario of the rule's own
/// vectors is stopped once, halfway.
#[test]
fn a_rule_of_the_library_goes_on_from_its_state_as_if_it_had_never_stopped() {
    for (id, least) in [("AHU-0039", 1), ("AHU-0022", 500_000)] {
        let (program, period, _) = program(id);
        let bundle = open_control_library::bundle(id).unwrap();
        let vectors: Json = serde_json::from_slice(bundle.vectors()).unwrap();
        let horizon = vectors["clock"]["horizon_s"].as_u64().unwrap();
        for scenario in vectors["scenarios"].as_array().unwrap() {
            let own_name = |path: &str| path.rsplit('.').next().unwrap().to_owned();
            let values = |made: &Made, time| -> Vec<_> {
                let value = |input: &oce_api::InputDefinition| {
                    let given = given(&scenario["inputs"][&own_name(&input.path)], time);
                    match input.value_type {
                        ValueType::Boolean => oce_api::Value::Boolean(given.as_bool().unwrap()),
                        _ => oce_api::Value::Real(given.as_f64().unwrap()),
                    }
                };
                made.slots.inputs().iter().map(value).collect()
            };
            let run = |made: &mut Made, time: u64| {
                let values = values(made, time);
                let accepted = made.engine.execute_slots(&made.slots, time as f64, &values);
                format!("{:?}", accepted.unwrap().outputs().collect::<Vec<_>>())
            };
            let times: Vec<_> = (0..=horizon).step_by(period.seconds() as usize).collect();
            let (before, rest) = times.split_at(times.len() / 2);
            let mut never_stopped = program.make().unwrap();
            for time in before {
                run(&mut never_stopped, *time);
            }
            let bytes = state(&never_stopped);
            assert!(bytes.len() >= least, "{id}: {}", bytes.len());
            let last = *before.last().unwrap();
            let mut restored = program.restore(checked(bytes, last)).unwrap();
            for time in rest {
                let expected = run(&mut never_stopped, *time);
                assert_eq!(run(&mut restored, *time), expected, "{id} at {time} s");
            }
            assert!(state(&restored) == state(&never_stopped), "{id}");
        }
    }
}

/// The state of the made-up rule after two frames.
fn made_up_state() -> Vec<u8> {
    let mut made = made_up_rule::rule().program().make().unwrap();
    for time in [0.0, 5.0] {
        let x = [oce_api::Value::Real(2.0)];
        made.engine.execute_slots(&made.slots, time, &x).unwrap();
    }
    state(&made)
}

/// What the engine says to it. A fresh one of the same program is there after that, whatever it was.
fn refused(rule: &FaultRule, snapshot: Checked) -> String {
    let refusal = rule.program().restore(snapshot).map(|_| ()).unwrap_err();
    assert_eq!(refusal.code(), "refused_by_engine");
    let fresh = rule.program().make().unwrap();
    assert_eq!(fresh.engine.last_frame_time(), None);
    match refusal {
        Refusal::RefusedByEngine(why) => why,
        other => panic!("{other:?}"),
    }
}

/// The record was right in each case, so nothing before the engine could see it.
#[test]
fn a_state_that_the_engine_does_not_take_is_refused_and_a_fresh_engine_can_be_made() {
    let rule = made_up_rule::rule();
    let own = made_up_state();
    assert!(rule.program().restore(checked(own.clone(), 5)).is_ok());

    // The three numbers of the version are in front of everything that is checked with a sum. The minor one was 12.
    let mut of_0_12 = own.clone();
    assert_eq!(of_0_12[16..22], [0, 0, 13, 0, 0, 0]);
    of_0_12[18] = 12;
    let why = refused(&rule, checked(of_0_12, 5));
    assert!(why.contains("0.12.0"), "{why}");

    let mut damaged = own.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 1;
    refused(&rule, checked(damaged, 5));
    refused(&rule, checked(Vec::new(), 5));
    refused(&rule, checked(own[..own.len() - 1].to_vec(), 5));
    refused(&made_up_rule::another_revision(), checked(own.clone(), 5));
    // The frame of the record is not the last one of the state.
    let why = refused(&rule, checked(own, 10));
    assert_eq!(why, "its last frame is another one, at Some(5.0)");
}

#[test]
fn a_panic_while_a_state_is_restored_is_a_refusal_and_leaves_no_engine() {
    let rule = made_up_rule::rule();
    let own = made_up_state();
    let faults = &rule.program().faults;
    let takes = rule.footprint();
    for places in [
        &[Place::Make][..],
        &[Place::Restore],
        // The engine is dropped for the first, and that panics too.
        &[Place::Restore, Place::Drop],
    ] {
        faults.panic_at(places);
        assert_eq!(refused(&rule, checked(own.clone(), 5)), "it panicked");
        assert_eq!(faults.panics_left(), 0, "{places:?}");
        assert_eq!(takes.held(), (1, 0), "{places:?}");
    }
    faults.refuse_engines(1);
    refused(&rule, checked(own, 5));
    assert_eq!(takes.held(), (1, 0));
}
