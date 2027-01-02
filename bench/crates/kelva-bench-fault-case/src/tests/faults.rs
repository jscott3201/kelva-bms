//! The faults: every kind with its size, and what does not belong to it.

use std::collections::HashSet;

use super::{PLAIN, RECORDED, holds, place, rows, taken, with};
use crate::Fault;

const SEEN: &str = r#""seen_by": ["recorder"]"#;

/// `base` with `faults` in place of its own, each on a line of its own, and the line of the last one.
fn with_faults(base: &str, faults: &[String]) -> (String, usize) {
    let (before, rest) = base.split_once("\"faults\": [\n").unwrap();
    // `PLAIN` has a fault of its own to take out.
    let (_, behind) = rest.split_once("  ]").unwrap();
    let line = before.lines().count() + faults.len();
    let text = format!("{before}\"faults\": [\n{}\n  ]{behind}", faults.join(",\n"));
    (text, line)
}

/// A fault from second 0 to the end: `what` is what it acts on, its kind and its part, and `rest` its other fields.
fn fault(what: &str, rest: &str) -> String {
    let [acts_on, kind, part] = what.split(' ').collect::<Vec<_>>()[..] else {
        panic!("three words: {what}");
    };
    let rest = if rest.is_empty() {
        ""
    } else {
        &format!(", {rest}")
    };
    let what = format!(r#""acts_on": "{acts_on}", "kind": "{kind}", "part": "{part}""#);
    format!(r#"{{"id": "f1", "equipment": "ahu1", {what}, "from_s": 0, "to_s": null{rest}}}"#)
}

/// Each row: what becomes of a simulated case with the fault, what it acts on with its kind and its part, and its other
/// fields, in which `S` stands for the words of `SEEN`. What a fault that is taken holds is written out here, in parts with
/// `..` between them, because the table of the kinds cannot vouch for itself.
pub(super) const KINDS: &str = r#"
taken kind: Stuck, | actuator stuck Outside_Damper | "size": {"value": 0, "unit": "%"}
taken kind: Limited, | actuator limited Heating_Valve | "size": {"value": 100, "unit": "%"}
taken kind: Leaking, | actuator leaking Cooling_Valve | "size": {"value": 2.5, "unit": "%"}
taken kind: Slow, | actuator slow Outside_Damper | "size": {"value": 900, "unit": "s"}
taken kind: Bias, | sensor bias Mixed_Air_Temperature_Sensor | S, "size": {"value": -2, "unit": "K"}
taken kind: Drift, | sensor drift Mixed_Air_Temperature_Sensor | S, "size": {"value": 0.5, "unit": "K/h"}
taken kind: Frozen, .. seen_by: Some(Recorder) | sensor frozen Mixed_Air_Temperature_Sensor | S
taken kind: Noise, .. seed: Some(0) | sensor noise Mixed_Air_Temperature_Sensor | S, "size": {"value": 0.2, "unit": "K"}, "seed": 0
taken kind: Dropout, .. form: Some(FaultFlag) | sensor dropout Mixed_Air_Temperature_Sensor | S, "form": "fault_flag"
taken kind: Dropout, .. form: Some(NoAnswer) | sensor dropout all_points | S, "form": "no_answer"
taken kind: WrongState, | sensor wrong_state Fan_On_Off_Status__Supply_Fan | S, "size": {"value": true, "unit": "bool"}
taken kind: Fouled, | component fouled Cooling_Coil | "size": {"value": 60, "unit": "%"}
taken kind: LostCapacity, | component lost_capacity Supply_Fan | "size": {"value": 60, "unit": "%"}
taken kind: Stopped, | component stopped Supply_Fan |
taken kind: Overridden, | control overridden Start_Stop_Command__Supply_Fan | "size": {"value": true, "unit": "bool"}
taken kind: Overridden, | control overridden Valve_Position_Command__Cooling_Valve | "size": {"value": 40, "unit": "%"}
taken kind: Overridden, .. Number(12.0), unit: Unit("°C") | control overridden Supply_Air_Temperature_Setpoint | "size": {"value": 12, "unit": "°C"}
taken kind: WrongSchedule, | control wrong_schedule Start_Stop_Command__Supply_Fan |
taken kind: WrongSetpoint, | control wrong_setpoint Supply_Air_Temperature_Setpoint | "size": {"value": 2, "unit": "K"}
taken kind: Hunting, | control hunting Supply_Air_Temperature_Sensor | "size": {"value": 4, "unit": "1"}
taken kind: Hunting, | control hunting Start_Stop_Command__Supply_Fan | "size": {"value": 4, "unit": "1"}
taken kind: WrongTemperature, | supply wrong_temperature Supply_Chilled_Water | "size": {"value": 5, "unit": "K"}
taken kind: Bias, | sensor bias Sensor__primary | S, "size": {"value": 2, "unit": "Pa"}
taken kind: WrongState, | sensor wrong_state Sensor__primary | S, "size": {"value": true, "unit": "bool"}
taken kind: Bias, | sensor bias Made_Up_Sensor | S, "size": {"value": 1, "unit": "ppm"}

bad-value /acts_on | valve stuck Outside_Damper |
bad-value /kind | actuator tired Outside_Damper |
no-place-to-act /kind | actuator bias Outside_Damper | "size": {"value": 2, "unit": "K"}
no-place-to-act /kind | supply stopped Supply_Fan |
no-place-to-act /part | sensor frozen all_points | S
no-place-to-act /part | actuator stuck all_points | "size": {"value": 2, "unit": "%"}
no-place-to-act /part | sensor wrong_state Mixed_Air_Temperature_Sensor | S, "size": {"value": true, "unit": "bool"}
no-place-to-act /part | sensor bias Fan_On_Off_Status__Supply_Fan | S, "size": {"value": 1, "unit": "1"}
no-place-to-act /part | control wrong_setpoint Start_Stop_Command__Supply_Fan | "size": {"value": 1, "unit": "1"}
bad-value /part | sensor frozen mixed_air | S
bad-value /part | actuator stuck Speed__Outside_Damper | "size": {"value": 2, "unit": "%"}
bad-value /part | supply wrong_temperature brick:Water | "size": {"value": 2, "unit": "K"}

missing-field /size | actuator stuck Outside_Damper |
missing-field /size/value | actuator stuck Outside_Damper | "size": {"unit": "%"}
missing-unit /size/unit | actuator stuck Outside_Damper | "size": {"value": 2}
bad-value /size | actuator stuck Outside_Damper | "size": 2
unknown-field /size/of | actuator stuck Outside_Damper | "size": {"of": "", "value": 2, "unit": "%"}
unknown-unit /size/unit | actuator stuck Outside_Damper | "size": {"value": 2, "unit": "percent"}
bad-value /size/unit | actuator stuck Outside_Damper | "size": {"value": 2, "unit": "kW"}
bad-value /size/unit | actuator slow Outside_Damper | "size": {"value": 2, "unit": "%"}
bad-value /size/unit | sensor bias Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "°C"}
bad-value /size/unit | sensor bias Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "Pa"}
bad-value /size/unit | sensor bias Sensor__primary | S, "size": {"value": 2, "unit": "kPa/h"}
bad-value /size/unit | sensor noise Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "K/h"}, "seed": 1
bad-value /size/unit | sensor drift Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "K"}
bad-value /size/unit | sensor drift Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "°C/h"}
bad-value /size/unit | sensor wrong_state Fan_On_Off_Status__Supply_Fan | S, "size": {"value": 1, "unit": "1"}
bad-value /size/unit | control overridden Valve_Position_Command__Cooling_Valve | "size": {"value": 2, "unit": "kW"}
bad-value /size/unit | control overridden Start_Stop_Command__Supply_Fan | "size": {"value": 1, "unit": "1"}
bad-value /size/unit | control overridden Supply_Air_Temperature_Setpoint | "size": {"value": 285, "unit": "K"}
bad-value /size/unit | control wrong_setpoint Supply_Air_Temperature_Setpoint | "size": {"value": true, "unit": "bool"}
bad-value /size/unit | control hunting Supply_Air_Temperature_Sensor | "size": {"value": 4, "unit": "K"}
bad-value /size/unit | supply wrong_temperature Supply_Hot_Water | "size": {"value": 4, "unit": "°C"}
bad-value /size/value | actuator stuck Outside_Damper | "size": {"value": true, "unit": "%"}
bad-value /size/value | sensor wrong_state Fan_On_Off_Status__Supply_Fan | S, "size": {"value": 1, "unit": "bool"}

not-allowed /size | sensor frozen Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "K"}
not-allowed /size | component stopped Supply_Fan | "size": {"value": 2, "unit": "%"}
not-allowed /stated_as | component stopped Supply_Fan | "stated_as": "stopped"
not-allowed /form | actuator stuck Outside_Damper | "size": {"value": 2, "unit": "%"}, "form": "no_answer"
not-allowed /seed | sensor frozen Mixed_Air_Temperature_Sensor | S, "seed": 1
not-allowed /seen_by | component stopped Supply_Fan | S
unknown-field /cause | component stopped Supply_Fan | "cause": "wear"
bad-value /form | sensor dropout all_points | S
bad-value /form | sensor dropout all_points | S, "form": "silence"
bad-value /seed | sensor noise Mixed_Air_Temperature_Sensor | S, "size": {"value": 2, "unit": "K"}
no-place-to-act /seen_by | sensor frozen Mixed_Air_Temperature_Sensor |
bad-value /seen_by | sensor frozen Mixed_Air_Temperature_Sensor | "seen_by": []
bad-value /seen_by/0 | sensor frozen Mixed_Air_Temperature_Sensor | "seen_by": ["operator"]
duplicate-id /seen_by/1 | sensor frozen Mixed_Air_Temperature_Sensor | "seen_by": ["recorder", "recorder"]
too-many /seen_by | sensor frozen Mixed_Air_Temperature_Sensor | "seen_by": ["recorder", "controller", "recorder"]
"#;

/// The last fault of a case that is taken, which holds what `expected` says, or `None` and the place of the error.
fn outcome(base: &str, expected: &str, faults: &[String]) -> Option<Fault> {
    let (text, line) = with_faults(base, faults);
    let at = faults.len() - 1;
    if let Some(held) = expected.strip_prefix("taken") {
        let fault = taken(&text).faults.remove(at);
        holds(&fault, held.split(".."));
        return Some(fault);
    }
    let (name, field) = expected.split_once(' ').unwrap();
    let expected = format!("{line} {name} /faults/{at}{field}");
    assert_eq!(place(&text), expected, "{text}");
    None
}

#[test]
fn every_kind_is_taken_with_what_it_has_and_refused_with_anything_else() {
    // The one before is a good one, so that each row is also a look at a fault after the first.
    let first = with(&fault("component stopped Return_Fan", ""), "f1", "f0");
    let mut met = HashSet::new();
    for [expected, what, rest] in rows(KINDS) {
        let rest = rest.replacen('S', SEEN, usize::from(rest.starts_with('S')));
        let Some(fault) = outcome(PLAIN, expected, &[first.clone(), fault(what, &rest)]) else {
            continue;
        };
        let (word, acts_on) = (fault.kind.word(), fault.kind.acts_on());
        let acts_on = format!("{acts_on:?}").to_lowercase();
        assert!(what.starts_with(&format!("{acts_on} {word} ")), "{what}");
        met.insert(word);
    }
    assert_eq!(met.len(), 18, "each kind is taken");
}

/// Each row changes one thing in a fault of a stopped fan, and has the name and the field of the error.
const FIELDS: &str = r#"
missing-field /id | "id": "f1", |
bad-value /id | f1 | F1
missing-field /equipment | "equipment": "ahu1", |
no-place-to-act /equipment | ahu1 | ahu9
no-place-to-act /equipment | "ahu1" | 1
no-place-to-act /part | , "part": "Supply_Fan" |
no-place-to-act /acts_on | "acts_on": "component", |
missing-field /kind | "kind": "stopped", |
missing-field /from_s | "from_s": 0, |
missing-field /to_s | , "to_s": null |
"#;

#[test]
fn a_fault_needs_each_of_its_fields_and_an_item_that_the_case_lists() {
    let whole = fault("component stopped Supply_Fan", "");
    for [expected, old, new] in rows(FIELDS) {
        outcome(PLAIN, expected, &[with(&whole, old, new)]);
    }
    let first = with(&whole, "Supply", "Return");
    outcome(PLAIN, "duplicate-id /id", &[first, whole]);
}

/// Each row is like those of `KINDS`, for a recorded case. It can leave out the size, with the words of the dataset in its
/// place, and who reads the wrong value, and nothing else.
const OF_A_RECORDING: &str = r#"
missing-field /size | actuator leaking Cooling_Valve |
bad-value /stated_as | actuator leaking Cooling_Valve | "stated_as": ""
bad-value /size | actuator leaking Cooling_Valve | "stated_as": "low", "size": 1
bad-value /size/unit | actuator leaking Cooling_Valve | "stated_as": "low", "size": {"value": 2, "unit": "K"}
bad-value /form | sensor dropout all_points |
bad-value /seed | sensor noise Mixed_Air_Temperature_Sensor | "stated_as": "noisy"
bad-value /seen_by | sensor frozen Mixed_Air_Temperature_Sensor | "seen_by": []
taken size: Some( .. stated_as: None | actuator leaking Cooling_Valve | "size": {"value": 2, "unit": "%"}
taken size: None, stated_as: Some("leaking, low") | actuator leaking Cooling_Valve | "stated_as": "leaking, low"
taken size: Some( .. stated_as: Some("low") | actuator leaking Cooling_Valve | "stated_as": "low", "size": {"value": 2, "unit": "%"}
taken kind: Frozen .. seen_by: None | sensor frozen Mixed_Air_Temperature_Sensor |
taken kind: Frozen .. seen_by: Some(Recorder) | sensor frozen Mixed_Air_Temperature_Sensor | S
"#;

#[test]
fn a_recorded_fault_has_a_size_or_the_words_of_the_dataset() {
    for [expected, what, rest] in rows(OF_A_RECORDING) {
        outcome(RECORDED, expected, &[fault(what, &rest.replace("S", SEEN))]);
    }
}

const TWO_OF_A_SENSOR: &str = r#"
Fault { line: 39, id: "f1", equipment: "ahu1", part: Named("Mixed_Air_Temperature_Sensor"), kind: Noise,
size: Some(Quantity { value: Number(0.25), unit: Unit("K") }), stated_as: None,
during: Interval { from_s: 0, to_s: None }, seen_by: Some(Both), form: None, seed: Some(4294967295) },
Fault { line: 40, id: "f2", equipment: "vav1", part: AllPoints, kind: Dropout, size: None, stated_as: None,
during: Interval { from_s: 0, to_s: None }, seen_by: Some(Controller), form: Some(NoAnswer), seed: None }]
"#;

#[test]
fn what_a_fault_says_arrives_as_it_stands() {
    let size = r#""size": {"value": 0.25, "unit": "K"}, "seed": 4294967295"#;
    let size = format!(r#""seen_by": ["recorder", "controller"], {size}"#);
    let noise = fault("sensor noise Mixed_Air_Temperature_Sensor", &size);
    let form = r#""seen_by": ["controller"], "form": "no_answer""#;
    let silent = fault("sensor dropout all_points", form);
    let silent = with(&with(&silent, "ahu1", "vav1"), "f1", "f2");
    let case = taken(&with_faults(PLAIN, &[noise, silent]).0);
    holds(&case, TWO_OF_A_SENSOR.lines());
}

/// Each row: whether the two are at odds, each fault by what it acts on, its kind and its part, then from when to when,
/// and the equipment of the second.
const PAIRS: &str = r#"
overlapping | component stopped Supply_Fan | 0 600 | actuator slow Supply_Fan | 599 null | ahu1
overlapping | component stopped Supply_Fan | 599 null | component stopped Supply_Fan | 0 600 | ahu1
overlapping | component stopped Supply_Fan | 0 null | component stopped Supply_Fan | 86399 null | ahu1
overlapping | sensor dropout all_points | 0 null | sensor frozen Mixed_Air_Temperature_Sensor | 60 120 | ahu1
overlapping | sensor frozen Mixed_Air_Temperature_Sensor | 60 120 | sensor dropout all_points | 0 null | ahu1
overlapping | sensor dropout all_points | 0 60 | sensor dropout all_points | 59 120 | ahu1
apart | component stopped Supply_Fan | 0 600 | component stopped Supply_Fan | 600 null | ahu1
apart | component stopped Supply_Fan | 600 null | component stopped Supply_Fan | 0 600 | ahu1
apart | component stopped Supply_Fan | 0 null | component stopped Return_Fan | 0 null | ahu1
apart | component stopped Supply_Fan | 0 null | component stopped Supply_Fan | 0 null | vav1
apart | sensor dropout all_points | 0 null | sensor frozen Mixed_Air_Temperature_Sensor | 0 null | vav1
apart | sensor dropout all_points | 0 null | component stopped Supply_Fan | 0 null | ahu1
apart | control wrong_schedule Start_Stop_Command__Supply_Fan | 0 null | sensor dropout all_points | 0 null | ahu1
apart | sensor dropout all_points | 0 60 | sensor frozen Mixed_Air_Temperature_Sensor | 60 120 | ahu1
"#;

#[test]
fn two_faults_act_on_one_part_at_one_time_only_one_after_the_other() {
    let of = |what: &str, time: &str, id: &str, item: &str| {
        let rest = match what.split(' ').nth(1) {
            Some("slow") => r#""size": {"value": 9, "unit": "s"}"#,
            Some("dropout") => &format!(r#"{SEEN}, "form": "no_answer""#),
            Some("frozen") => SEEN,
            _ => "",
        };
        let (from, to) = time.split_once(' ').unwrap();
        let time = format!("\"from_s\": {from}, \"to_s\": {to}");
        let text = with(&fault(what, rest), r#""from_s": 0, "to_s": null"#, &time);
        with(&with(&text, "f1", id), "ahu1", item)
    };
    for [expected, one, its_time, other, other_time, item] in rows(PAIRS) {
        let one = of(one, its_time, "f1", "ahu1");
        let (text, _) = with_faults(PLAIN, &[one, of(other, other_time, "f2", item)]);
        match expected {
            "apart" => assert_eq!(taken(&text).faults.len(), 2),
            _ => assert_eq!(place(&text), "40 overlapping-faults /faults/1", "{text}"),
        }
    }
}

#[test]
fn a_fault_is_held_against_every_earlier_one_and_not_only_the_last() {
    let first = fault("component stopped Supply_Fan", "");
    let second = with(&fault("component stopped Return_Fan", ""), "f1", "f2");
    let third = with(&first, "f1", "f3");
    outcome(PLAIN, "overlapping-faults ", &[first, second, third]);
}

/// Each row: what becomes of a bias on the power that an item gives, when `ahu1` is a chiller and `vav1` a boiler.
const POWERS: &str = r#"
taken | ahu1 | tons
taken | vav1 | kW
bad-value /size/unit | ahu1 | kW
bad-value /size/unit | vav1 | tons
"#;

#[test]
fn the_size_of_a_fault_has_the_unit_that_the_point_has_on_its_own_item() {
    let plant = with(PLAIN, "brick:Air_Handling_Unit", "brick:Chiller");
    let plant = with(&plant, "brick:Variable_Air_Volume_Box", "brick:Boiler");
    for [expected, item, unit] in rows(POWERS) {
        let size = format!(r#"{SEEN}, "size": {{"value": 1, "unit": "{unit}"}}"#);
        let bias = with(
            &fault("sensor bias Thermal_Power_Sensor", &size),
            "ahu1",
            item,
        );
        outcome(&plant, expected, &[bias]);
    }
}

/// Each row: what the fault acts on, its kind and its part, its unit, the smallest size and one below it, and the largest
/// and one above it.
const SIZES: &str = r#"
actuator stuck Outside_Damper | % | 0 | -0.0001 | 100 | 100.0001
actuator limited Outside_Damper | % | 0 | -0.0001 | 100 | 100.0001
actuator leaking Outside_Damper | % | 0 | -0.0001 | 100 | 100.0001
actuator slow Outside_Damper | s | 0 | -0.0001 | 1e9 | 1000000000.0001
sensor bias Mixed_Air_Temperature_Sensor | K | -1e9 | -1000000000.0001 | 1e9 | 1000000000.0001
sensor drift Mixed_Air_Temperature_Sensor | K/h | -1e9 | -1000000000.0001 | 1e9 | 1000000000.0001
sensor noise Mixed_Air_Temperature_Sensor | K | 0 | -0.0001 | 1e9 | 1000000000.0001
component fouled Cooling_Coil | % | 0 | -0.0001 | 100 | 100.0001
component lost_capacity Supply_Fan | % | 0 | -0.0001 | 100 | 100.0001
control overridden Speed_Command__Supply_Fan | % | -1e9 | -1000000000.0001 | 1e9 | 1000000000.0001
control wrong_setpoint Supply_Air_Temperature_Setpoint | K | -1e9 | -1000000000.0001 | 1e9 | 1000000000.0001
control hunting Supply_Air_Temperature_Sensor | 1 | 0 | -0.0001 | 1e9 | 1000000000.0001
supply wrong_temperature Supply_Hot_Water | K | -1e9 | -1000000000.0001 | 1e9 | 1000000000.0001
"#;

#[test]
fn a_size_is_taken_at_its_bounds_and_refused_past_them() {
    for [what, unit, least, below, most, above] in rows(SIZES) {
        let seen = match what.split_once(' ') {
            Some(("sensor", "noise Mixed_Air_Temperature_Sensor")) => {
                &format!("{SEEN}, \"seed\": 1, ")
            }
            Some(("sensor", _)) => &format!("{SEEN}, "),
            _ => "",
        };
        let past = "bad-value /size/value";
        for (value, expected) in [
            (least, "taken"),
            (most, "taken"),
            (below, past),
            (above, past),
        ] {
            let size = format!(r#"{seen}"size": {{"value": {value}, "unit": "{unit}"}}"#);
            outcome(PLAIN, expected, &[fault(what, &size)]);
        }
    }
    let past = "bad-value /seed";
    for (seed, expected) in [
        ("0", "taken"),
        ("4294967295", "taken"),
        ("-1", past),
        ("4294967296", past),
    ] {
        let noise = format!(r#"{SEEN}, "size": {{"value": 1, "unit": "K"}}, "seed": {seed}"#);
        let noise = fault("sensor noise Mixed_Air_Temperature_Sensor", &noise);
        outcome(PLAIN, expected, &[noise]);
    }
}
