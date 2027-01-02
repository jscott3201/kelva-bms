//! What the gate plant does not run, by name and before anything was made.

use super::super::RECORDED;
use super::{Run, VERSION, file, refusal, rows, taken, with};
use crate::Kind;
use crate::gate_plant::{PLANT, prepare};

/// Each row changes one thing in a case: what it was and what it is, the name, the line and the pointer of the refusal, and
/// what stands in its reason.
const SOURCES_AND_ITEMS: &str = r#"
    kelva/gate-plant        | kelva/fidelity-plant             | plant-mismatch 5 /source      | kelva/fidelity-plant
    kelva/gate-plant        | Kelva/gate-plant                 | plant-mismatch 5 /source      | Kelva/gate-plant
    "weather": "winter"     | "weather": "Winter"              | plant-mismatch 5 /source      | Winter
    "weather": "winter"     | "weather": "chicago-2027"        | plant-mismatch 5 /source      | chicago-2027
    "weather": "winter"     | "weather": "winter", "weather_digest": "sha256:00000000000000000000000000000000000000000000000000000000000000ff" | plant-mismatch 5 /source | weather_digest
    "id": "ahu1"            | "id": "ahu2"                     | plant-mismatch 8 /equipment/0 | ahu1
    "id": "ahu1"            | "id": "vav6"                     | plant-mismatch 8 /equipment/0 | vav5
    "id": "vav3"            | "id": "vav0"                     | plant-mismatch 11 /equipment/3 | vav5
    "id": "vav5"            | "id": "vav05"                    | plant-mismatch 13 /equipment/5 | vav5
    brick:Air_Handling_Unit | brick:Variable_Air_Volume_Box    | plant-mismatch 8 /equipment/0 | brick:Air_Handling_Unit
    brick:Air_Handling_Unit | oco:Air_Handling_Unit            | plant-mismatch 8 /equipment/0 | brick:Air_Handling_Unit
    brick:Variable_Air_Volume_Box | brick:Air_Handling_Unit    | plant-mismatch 9 /equipment/1 | brick:Variable_Air_Volume_Box
"#;

#[test]
fn another_plant_weather_or_item_is_refused_with_its_place() {
    for [old, new, place, reason] in rows(SOURCES_AND_ITEMS) {
        let refusal = refusal(&with(&file(0, 600, ""), old, new));
        let found = format!("{} {} {}", refusal.name, refusal.line, refusal.pointer);
        assert_eq!(found, place, "{new}");
        assert!(refusal.reason.contains(reason), "{new}: {refusal}");
        assert_eq!(refusal.fault, None);
    }
}

#[test]
fn another_version_is_refused_with_both_and_a_digest_and_a_recorded_case_too() {
    let plain = file(0, 600, "");
    let version = format!(r#""plant_version": "{VERSION}""#);
    for (new, of_the_case) in [
        (r#""plant_version": "0123456789abcdef""#, "0123456789abcdef"),
        (r#""plant_version": "v0.2.0""#, "v0.2.0"),
        (
            r#""plant_digest": "sha256:00000000000000000000000000000000000000000000000000000000000000ff""#,
            "plant_digest",
        ),
    ] {
        let refusal = refusal(&with(&plain, &version, new));
        assert_eq!((refusal.name.word(), refusal.line), ("plant-mismatch", 5));
        for told in [of_the_case, VERSION] {
            assert!(refusal.reason.contains(told), "{refusal}");
        }
    }
    let recorded = refusal(RECORDED);
    let place = (
        recorded.name.word(),
        recorded.pointer.as_str(),
        recorded.line,
    );
    assert_eq!(place, ("plant-mismatch", "/source", 5));
    // The version in capitals is another text, and is not taken for the same.
    let capitals = format!(r#""plant_version": "{}""#, VERSION.to_uppercase());
    assert_eq!(refusal(&with(&plain, &version, &capitals)).line, 5);
}

/// Each row: a fault without its time, and what stands in the reason.
const FAULTS: &str = "
    ahu1 hunting Supply_Air_Temperature_Sensor 4 1                       | no input
    ahu1 limited Outside_Damper 50 %                                     | no input
    ahu1 slow Heating_Valve 900 s                                        | no input
    ahu1 fouled Supply_Fan 50 %                                          | no input
    ahu1 lost_capacity Supply_Fan 50 %                                   | no input
    ahu1 wrong_schedule Start_Stop_Command__Supply_Fan                   | no input
    ahu1 wrong_setpoint Supply_Air_Temperature_Setpoint 2 K              | Supply_Air_Temperature_Setpoint of ahu1 is a point that takes no fault
    ahu1 stopped Return_Fan                                              | ahu1 of the plant has no Return_Fan.
    ahu1 stuck Return_Damper 50 %                                        | ahu1 of the plant has no Return_Damper.
    ahu1 stuck Supply_Fan 50 %                                           | no input
    ahu1 stopped Heating_Valve                                           | no input
    ahu1 stuck Reheat_Valve 50 %                                         | ahu1 of the plant has no Reheat_Valve.
    vav1 stuck Heating_Valve 50 %                                        | vav1 of the plant has no Heating_Valve.
    vav1 stopped Supply_Fan                                              | vav1 of the plant has no Supply_Fan.
    vav1 wrong_temperature Supply_Hot_Water -20 K                        | vav1 of the plant has no Supply_Hot_Water.
    vav1 wrong_temperature Supply_Chilled_Water 5 K                      | vav1 of the plant has no Supply_Chilled_Water.
    ahu1 wrong_temperature Hot_Water 5 K                                 | ahu1 of the plant has no Hot_Water.
    vav1 overridden Damper_Position_Command__Damper 50 %                 | vav1 of the plant has no Damper_Position_Command__Damper.
    vav1 overridden Damper_Position_Command 50 %                         | vav1 of the plant has no Damper_Position_Command.
    ahu1 overridden Occupancy_Command false bool                         | Occupancy_Command of ahu1 is a point that takes no fault
    ahu1 overridden Valve_Position_Command__Reheat_Valve 50 %            | ahu1 of the plant has no Valve_Position_Command__Reheat_Valve.
    ahu1 overridden Supply_Air_Temperature_Setpoint 12 °C                | Supply_Air_Temperature_Setpoint of ahu1 is a point that takes no fault
    ahu1 overridden Supply_Air_Temperature_Sensor 12 °C                  | no input
    ahu1 frozen Valve_Position_Command__Heating_Valve                    | no input
    ahu1 frozen Fan_On_Off_Status__Supply_Fan                            | no input
    ahu1 dropout Fan_On_Off_Status__Supply_Fan no_answer                 | no input
    ahu1 dropout Fan_On_Off_Status__Supply_Fan fault_flag                | no input
    ahu1 wrong_state Start_Stop_Command__Supply_Fan true bool            | no input
    ahu1 bias Sensor__primary 2 Pa                                       | ahu1 of the plant has no Sensor__primary.
    ahu1 bias Zone_Air_Temperature_Sensor 2 K                            | ahu1 of the plant has no Zone_Air_Temperature_Sensor.
    vav1 bias Mixed_Air_Temperature_Sensor 2 K                           | vav1 of the plant has no Mixed_Air_Temperature_Sensor.
    vav1 bias Damper_Position_Sensor__Damper 2 %                         | Damper_Position_Sensor__Damper of vav1 is a point that takes no fault
    ahu1 dropout all_points fault_flag                                   | only be silent
    ahu1 overridden Valve_Position_Command__Cooling_Valve -1 %           | not -1 %
    ahu1 overridden Valve_Position_Command__Heating_Valve 101 %          | not 101 %
    ahu1 overridden Damper_Position_Command__Outside_Damper 100.00000000000001 % | not 100.00000000000001 %
    vav5 overridden Valve_Position_Command__Reheat_Valve 1000000000 %    | not 1000000000 %
    ahu1 bias Mixed_Air_Temperature_Sensor 1000.1 K                      | from -1000 to 1000 K
    ahu1 bias Mixed_Air_Temperature_Sensor -1000.1 K                     | from -1000 to 1000 K
    vav1 bias Supply_Air_Flow_Sensor 1000000000 L/s                      | from -1000 to 1000 L/s
    ahu1 noise Mixed_Air_Temperature_Sensor 1000.1 K                     | from 0 to 1000 K
    ahu1 wrong_temperature Supply_Hot_Water -343.2 K                     | from -273.15 to 1000 °C
    ahu1 wrong_temperature Supply_Hot_Water 930.1 K                      | from -273.15 to 1000 °C
    ahu1 wrong_temperature Supply_Chilled_Water -280.2 K                 | from -273.15 to 1000 °C
    ahu1 wrong_temperature Supply_Chilled_Water 993.1 K                  | from -273.15 to 1000 °C
";

/// The fault stands behind one that fits, so the place is its own.
#[test]
fn a_fault_that_the_plant_cannot_apply_is_refused_with_its_id_part_kind_and_the_plant() {
    for [fault, reason] in rows(FAULTS) {
        let faults = format!("vav2 stuck Damper 50 % | 10 null\n{fault} | 10 null");
        let refusal = refusal(&file(10, 600, &faults));
        let place = (refusal.name.word(), refusal.pointer.as_str(), refusal.line);
        assert_eq!(place, ("cannot-apply", "/faults/1", 17), "{fault}");
        assert!(refusal.reason.contains(reason), "{fault}: {refusal}");
        let words: Vec<_> = fault.split(' ').collect();
        let its = refusal.fault.as_deref().unwrap();
        let told = [&its.id, its.kind.word(), &its.part, its.plant];
        assert_eq!(told, ["f2", words[1], words[2], PLANT]);
        let text = refusal.to_string();
        for told in told
            .into_iter()
            .chain(["line 17, /faults/1: cannot-apply: "])
        {
            assert!(text.contains(told), "{text}");
        }
    }
}

#[test]
fn a_name_that_takes_no_fault_is_refused_with_all_that_the_item_has() {
    let refusal = refusal(&file(0, 600, "vav2 stuck Dampr 50 % | 10 null"));
    assert_eq!(
        refusal.reason,
        "vav2 of the plant has no Dampr. A fault can be on Zone_Air_Temperature_Sensor, Supply_Air_Flow_Sensor, \
         Supply_Air_Temperature_Sensor__Variable_Air_Volume_Box, Valve_Position_Command__Reheat_Valve, Reheat_Valve, Damper"
    );
}

/// What is taken at a bound, without its time.
const AT_A_BOUND: &str = "
    ahu1 overridden Valve_Position_Command__Cooling_Valve 0 %
    ahu1 overridden Valve_Position_Command__Cooling_Valve 100 %
    ahu1 bias Mixed_Air_Temperature_Sensor 1000 K
    vav1 bias Supply_Air_Flow_Sensor -1000 L/s
    ahu1 noise Mixed_Air_Temperature_Sensor 1000 K
    ahu1 noise Mixed_Air_Temperature_Sensor 0 K
    ahu1 wrong_temperature Supply_Hot_Water -343 K
    ahu1 wrong_temperature Supply_Hot_Water 930 K
    ahu1 wrong_temperature Supply_Chilled_Water -280 K
    ahu1 wrong_temperature Supply_Chilled_Water 993 K
";

#[test]
fn a_size_at_a_bound_of_the_plant_is_taken_and_no_step_is_refused() {
    for [fault] in rows(AT_A_BOUND) {
        let mut run = Run::of(&file(10, 100, &format!("{fault} | 0 null")));
        run.until(90);
    }
}

/// The loops act on what a sensor reads, and a silent device is the recorder's alone.
#[test]
fn a_fault_of_a_sensor_is_seen_by_both_and_that_of_a_whole_device_by_the_recorder_alone() {
    let (both, recorder) = (r#"["controller", "recorder"]"#, r#"["recorder"]"#);
    let controller = r#"["controller"]"#;
    for (fault, as_it_is, others) in [
        (
            "ahu1 bias Mixed_Air_Temperature_Sensor 2 K",
            both,
            [recorder, controller],
        ),
        (
            "ahu1 drift Mixed_Air_Temperature_Sensor 2 K/h",
            both,
            [recorder, controller],
        ),
        (
            "ahu1 noise Mixed_Air_Temperature_Sensor 2 K",
            both,
            [recorder, controller],
        ),
        (
            "ahu1 frozen Mixed_Air_Temperature_Sensor",
            both,
            [recorder, controller],
        ),
        (
            "ahu1 dropout Mixed_Air_Temperature_Sensor no_answer",
            both,
            [recorder, controller],
        ),
        (
            "ahu1 wrong_state Fan_On_Off_Status__Supply_Fan true bool",
            both,
            [recorder, controller],
        ),
        (
            "ahu1 dropout all_points no_answer",
            recorder,
            [both, controller],
        ),
    ] {
        let text = file(10, 600, &format!("{fault} | 10 null"));
        assert!(prepare(&taken(&text)).is_ok(), "{fault}");
        for other in others {
            let refusal = refusal(&with(&text, as_it_is, other));
            assert_eq!(refusal.name.word(), "cannot-apply", "{fault} {other}");
            assert!(refusal.reason.contains("seen_by"), "{refusal}");
        }
    }
}

const CHANGE: &str = r#""readings": {"seed": 9, "changes": [{"point": "Mixed_Air_Temperature_Sensor", "unit": "K", "offset": 0.3}]},
  "equipment""#;

#[test]
fn changed_readings_are_refused_and_an_empty_list_of_them_is_not() {
    let plain = file(0, 600, "");
    let refusal = refusal(&with(&plain, r#""equipment""#, CHANGE));
    let place = (refusal.name.word(), refusal.pointer.as_str(), refusal.line);
    assert_eq!(place, ("cannot-apply", "/readings", 7));
    assert_eq!(refusal.fault, None);
    let none = CHANGE.split_once("{\"point").unwrap().0;
    let none = format!("{none}]}},\n  \"equipment\"");
    Run::of(&with(&plain, r#""equipment""#, &none));
}

/// A mistake in each of the five places, and two faults that do not fit: each is told once those before it are gone.
#[test]
fn the_first_mistake_is_told_in_the_order_of_the_places() {
    let faults =
        "ahu1 stopped Return_Fan | 0 null\nahu1 hunting Supply_Air_Temperature_Sensor 4 1 | 0 null";
    let mut text = file(20, 600, faults);
    let steps: [(&str, &str, &str); 6] = [
        ("\"winter\"", "\"spring\"", "plant-mismatch /source"),
        ("T00:00:20", "T00:00:30", "cannot-run-clock /clock"),
        ("\"vav4\"", "\"vav9\"", "plant-mismatch /equipment/4"),
        ("", "", "cannot-apply /faults/0"),
        ("", "", "cannot-apply /faults/1"),
        (r#""equipment""#, CHANGE, "cannot-apply /readings"),
    ];
    for (right, wrong, _) in steps {
        text = with(&text, right, wrong);
    }
    for (right, wrong, place) in steps {
        let refusal = refusal(&text);
        assert_eq!(format!("{} {}", refusal.name, refusal.pointer), place);
        let its = refusal
            .fault
            .as_deref()
            .map(|it| (it.id.as_str(), it.part.as_str(), it.kind));
        match place {
            "cannot-apply /faults/0" => {
                assert_eq!(its, Some(("f1", "Return_Fan", Kind::Stopped)));
                text = with(&text, "Return_Fan", "Supply_Fan");
            }
            "cannot-apply /faults/1" => {
                let part = "Supply_Air_Temperature_Sensor";
                assert_eq!(its, Some(("f2", part, Kind::Hunting)));
                let as_read = fault_row(&text, 2);
                let fits = super::fault(2, "ahu1 wrong_temperature Supply_Hot_Water 1 K | 0 null");
                text = with(&text, &as_read, &fits);
            }
            _ => {
                assert_eq!(its, None);
                text = with(&text, wrong, right);
            }
        }
    }
    Run::of(&text);
}

/// The line of fault `number` as it stands in the file.
fn fault_row(text: &str, number: usize) -> String {
    let id = format!("\"id\": \"f{number}\"");
    text.lines()
        .find(|line| line.contains(&id))
        .unwrap()
        .to_owned()
}
