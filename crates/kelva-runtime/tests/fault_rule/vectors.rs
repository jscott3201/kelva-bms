//! The rule's own vectors, through the whole host. This is what shows that the host runs the rule as
//! the library verified it.

use kelva_runtime::frame::Answer;
use serde_json::Value as Json;

use crate::support::{COMMAND, Fan, RESTARTED, STATUS, is_on, rule};

/// The value of an input at `time`: one value for all of the scenario, or the last change so far.
fn at(input: &Json, time: u64) -> bool {
    match input {
        Json::Bool(on) => *on,
        Json::Array(changes) => changes
            .iter()
            .rfind(|change| change["t"].as_u64().unwrap() <= time)
            .unwrap()["value"]
            .as_bool()
            .unwrap(),
        other => panic!("{other}"),
    }
}

#[test]
fn every_scenario_of_the_rule_gives_the_outputs_that_the_library_expects() {
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    let vectors: Json = serde_json::from_slice(bundle.vectors()).unwrap();
    let step = vectors["clock"]["step_s"].as_u64().unwrap();
    let horizon = vectors["clock"]["horizon_s"].as_u64().unwrap();
    let scenarios = vectors["scenarios"].as_array().unwrap();
    assert!(!scenarios.is_empty() && horizon > 0);
    let settling = rule().settling().as_secs();

    for scenario in scenarios {
        let name = &scenario["name"];
        let inputs = scenario["inputs"].as_object().unwrap();
        assert_eq!(inputs.len(), 2, "{name}");
        let mut fan = Fan::new();
        let times: Vec<u64> = (0..=horizon)
            .step_by(usize::try_from(step).unwrap())
            .collect();
        let frames: Vec<_> = times
            .iter()
            .map(|&time| fan.frame(at(&inputs[COMMAND], time), at(&inputs[STATUS], time)))
            .collect();

        for (&time, frame) in times.iter().zip(&frames) {
            assert_eq!(frame.engine_time.as_secs(), time, "{name}");
            assert_eq!(frame.continuous, time > 0, "{name} at {time} s");
            let fault = is_on(frame, "yFault");
            let answer = if time < settling {
                // No scenario has a fault that the answer would hide.
                assert!(!fault, "{name} at {time} s");
                RESTARTED
            } else if fault {
                Answer::Fault
            } else {
                Answer::Clear
            };
            assert_eq!(frame.answer, answer, "{name} at {time} s");
        }
        for expected in scenario["expect"].as_array().unwrap() {
            let output = expected["output"].as_str().unwrap();
            let from = expected["from_s"].as_u64().unwrap();
            let to = expected["to_s"].as_u64().unwrap();
            let on = expected["equals"].as_bool().unwrap();
            assert!(!on || from >= settling, "{name}: {output} from {from} s");
            let mut compared = 0;
            for (time, frame) in times.iter().zip(&frames) {
                if (from..=to).contains(time) {
                    assert_eq!(is_on(frame, output), on, "{name}: {output} at {time} s");
                    compared += 1;
                }
            }
            assert_eq!(compared, (to - from) / step + 1, "{name}: {output}");
        }
    }
}
