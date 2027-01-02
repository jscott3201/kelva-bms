//! What is refused, by its name and both of its places. The faults have a table of their own.

use std::collections::HashSet;

use serde_json::Value;

use super::faults::KINDS;
use super::{PLAIN, RECORDED, place, refused, rows, taken, with};
use crate::ErrorName;

/// Each row changes one thing in `PLAIN`: the line, the name and the pointer of the error, what is replaced, and by what.
const OF_A_SIMULATED_CASE: &str = r#"
 2 wrong-schema /schema | fault-case/v1 | fault-case/v2
 2 wrong-schema /schema | "ocl/fault-case/v1" | 1
 1 wrong-schema /schema | "schema": "ocl/fault-case/v1", |
 2 unknown-field /expected_alarms | "schema" | "expected_alarms": [], "schema"
 2 unknown-field / | "schema" | "": 1, "schema"
12 unknown-field /a~1b~0c | }, | }, "a/b~c": 1,

 3 bad-value /id | cold-office | Cold-office
 3 bad-value /id | cold-office | cold--office
 3 bad-value /id | cold-office | -cold
 3 bad-value /id | cold-office | cold_office
 3 bad-value /id | cold-office |
 3 bad-value /id | "cold-office" | 7
 4 bad-value /title | "The outdoor air damper stays shut" | null
 4 bad-value /title | The outdoor air damper stays shut |
 4 bad-value /title | The outdoor | one\ntwo
 4 bad-value /title | The outdoor | The\u200boutdoor
 4 bad-value /title | The outdoor | The\u202eoutdoor
 4 bad-value /title | The outdoor | The\udb40\udd00outdoor
 4 bad-value /title | The outdoor air damper stays shut | \u00a0\u00a0
 4 bad-value /title | The outdoor air damper stays shut | \u00ad

 5 missing-field /source/kind | "kind": "simulated", |
 6 bad-value /source/kind | "simulated" | "guessed"
 5 unknown-field /source/note | "source": { | "source": { "note": "",
 6 not-allowed /source/dataset | "kind" | "dataset": "10.1234/5", "kind"
 5 missing-field /source/plant | "plant": "kelva/gate-plant", |
 7 bad-value /source/plant | kelva/gate-plant | /opt/plant
 7 bad-value /source/plant | kelva/gate-plant | ~plant
 7 bad-value /source/plant | kelva/gate-plant | c:/plant
 7 bad-value /source/plant | kelva/gate-plant | a\\b
 7 bad-value /source/plant | kelva/gate-plant | a//b
 7 bad-value /source/plant | kelva/gate-plant | a/./b
 7 bad-value /source/plant | kelva/gate-plant | a/../b
 7 bad-value /source/plant | kelva/gate-plant | a/
 5 plant-identity /source | "plant_version": "0123456789abcdef", |
 5 plant-identity /source | "warmup_s": 86400 | "plant_digest": "sha256:"
 8 bad-value /source/plant_version | "0123456789abcdef" | 7
 8 bad-value /source/plant_digest | "plant_version": "0123456789abcdef" | "plant_digest": "0123"
 9 bad-value /source/weather | winter | ../winter
10 bad-value /source/weather_digest | "warmup_s": 86400 | "weather_digest": "SHA256:00"
10 bad-value /source/warmup_s | 86400 | 60.0
10 bad-value /source/warmup_s | 86400 | null
11 bad-value /source/seed | "seed": 7 | "seed": "7"

14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-01-12T00:00:00Z
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-1-12T00:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-01-12 00:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | +027-01-12T00:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-02-29T00:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-01-12T24:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-01-12T00:00:60
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-03-14T02:30:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 2027-11-07T01:30:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 0001-01-01T00:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 0000-06-01T00:00:00
14 bad-value /clock/start | 2027-01-12T00:00:00 | 9999-12-31T00:00:00
15 bad-value /clock/timezone | America/Chicago | America/Nowhere
15 bad-value /clock/timezone | America/Chicago | america/chicago
15 bad-value /clock/timezone | America/Chicago | ../zoneinfo/UTC
15 bad-value /clock/timezone | America/Chicago | localtime
16 bad-value /clock/duration_s | "duration_s": 86400 | "duration_s": 86401
17 bad-value /clock/step_s | "step_s": 60 | "step_s": 6e1
13 unknown-field /clock/end | "clock": { | "clock": { "end": null,

20 missing-field /equipment/0/id | "id": "ahu1", |
21 bad-value /equipment/0/id | "ahu1" | "AHU1"
36 duplicate-id /equipment/1/id | "vav1" | "ahu1"
22 bad-value /equipment/0/class | brick:Air_Handling_Unit | Air_Handling_Unit
22 bad-value /equipment/0/class | brick:Air_Handling_Unit | other:Air_Handling_Unit
22 bad-value /equipment/0/class | brick:Air_Handling_Unit | brick:air_Handling_Unit
22 bad-value /equipment/0/class | brick:Air_Handling_Unit | brick:Air__Handling
23 bad-value /equipment/0/serves/0 | "floor-2" | 2
24 unknown-field /equipment/0/tags | "facts": { | "tags": [], "facts": {
25 bad-value /equipment/0/facts/Share | "share" | "Share"
25 bad-value /equipment/0/facts/share__1 | "share" | "share__1"
25 bad-value /equipment/0/facts/share | {"value": 0.3, "unit": "1"} | 0.3
25 missing-field /equipment/0/facts/share/value | "value": 0.3, |
25 missing-unit /equipment/0/facts/share/unit | "value": 0.3, "unit": "1" | "value": 0.3
25 unknown-unit /equipment/0/facts/share/unit | "unit": "1" | "unit": "parsec"
25 unknown-unit /equipment/0/facts/share/unit | "unit": "1" | "unit": "degC"
25 unknown-unit /equipment/0/facts/share/unit | "unit": "1" | "unit": 1
25 unknown-field /equipment/0/facts/share/of | "value": 0.3 | "of": "", "value": 0.3
26 bad-value /equipment/0/facts/has_coil/value | true | 1
25 bad-value /equipment/0/facts/share/value | 0.3 | true
25 bad-value /equipment/0/facts/share/value | 0.3 | 1e999
27 missing-field /equipment/0/facts/least/by | "by": "Speed_Sensor__Supply_Fan", |
28 bad-value /equipment/0/facts/least/by | Speed_Sensor__Supply_Fan | speed
27 missing-unit /equipment/0/facts/least/by_unit | "by_unit": "%", |
29 unknown-unit /equipment/0/facts/least/by_unit | "by_unit": "%" | "by_unit": "varies"
29 bad-value /equipment/0/facts/least/by_unit | "by_unit": "%" | "by_unit": "bool"
31 bad-value /equipment/0/facts/least/unit | "L/s" | "bool"
30 not-allowed /equipment/0/facts/least/value | "table" | "value": 1, "table"
30 bad-value /equipment/0/facts/least/table | [[10, 15], [50, 10.5]] | 3
30 bad-value /equipment/0/facts/least/table/1 | [50, 10.5] | [50]
30 too-many /equipment/0/facts/least/table/1 | [50, 10.5] | [50, 10, 5]
30 bad-value /equipment/0/facts/least/table/1/0 | [50, 10.5] | [10, 10.5]
30 bad-value /equipment/0/facts/least/table/1/0 | [50, 10.5] | [9.5, 10.5]
30 bad-value /equipment/0/facts/least/table/1/1 | [50, 10.5] | [50, "10"]
33 bad-value /equipment/0/facts/most/point | Supply_Air_Flow_Sensor | supply_flow
33 not-allowed /equipment/0/facts/most/unit | {"point" | {"unit": "L/s", "point"
33 not-allowed /equipment/0/facts/most/by | {"point" | {"by": "Speed_Sensor", "point"

38 bad-value /faults/0 | "faults": [ | "faults": [ 3,

50 bad-value /readings/seed | "seed": 9, |
51 bad-value /readings/seed | "seed": 9 | "seed": -9
53 bad-value /readings/changes/0/point | Mixed_Air_Temperature_Sensor | Fan_On_Off_Status__Supply_Fan
53 bad-value /readings/changes/0/point | "Mixed_Air_Temperature_Sensor" | 7
53 duplicate-id /readings/changes/1/point | "changes": [ | "changes": [{"point": "Mixed_Air_Temperature_Sensor", "unit": "K", "offset": 1},
53 missing-unit /readings/changes/0/unit | "unit": "K", |
53 unknown-unit /readings/changes/0/unit | "K" | "varies"
53 bad-value /readings/changes/0/unit | "K" | "°C"
53 bad-value /readings/changes/0/unit | "K" | "Pa"
53 missing-field /readings/changes/0/offset | , "offset": 0.3, "noise_sd": 0.1 |
53 bad-value /readings/changes/0/offset | "offset": 0.3 | "offset": "0.3"
53 bad-value /readings/changes/0/noise_sd | 0.1 | -0.1
53 unknown-field /readings/changes/0/kind | "offset" | "kind": "", "offset"

57 missing-field /context/0/kind | "kind": "note", |
57 bad-value /context/0/kind | "note" | "email"
57 missing-field /context/0/says | "says": "A team stays late.", |
57 missing-field /context/0/known_from_s | , "known_from_s": 90 |
57 not-allowed /context/0/area | "says" | "area": "floor-2", "says"
57 unknown-field /context/0/mood | "says" | "mood": "", "says"
57 names-a-person /context/0/by | tenant_contact | jane_doe
57 names-a-person /context/0/by | tenant_contact | person
57 names-a-person /context/0/by | tenant_contact | person-01
57 names-a-person /context/0/by | tenant_contact | person-1-2
57 names-a-person /context/0/by | tenant_contact | model-1
57 bad-value /context/0/known_from_s | 90 | 90.5
58 missing-field /context/1/by | "by": "operator", |
59 duplicate-id /context/1/id | "c2" | "c1"
60 not-allowed /context/1/occupied | "kind": "hold" | "occupied": true, "kind": "booking"
58 missing-field /context/1/occupied | "hold" | "calendar_exception"
60 bad-value /context/1/occupied | "kind": "hold" | "occupied": 1, "kind": "hold"
62 bad-value /context/1/from_s | -7200 | null
63 bad-interval /context/1/to_s | "to_s": null | "to_s": -7200
66 bad-value /context/1/replaces | "replaces": "c1" | "replaces": 1
66 bad-value /context/1/replaces | "replaces": "c1" | "replaces": ["c1"]
66 bad-value /context/1/replaces | "replaces": "c1" | "replaces": "c 1"

69 missing-field /offered_fix/point | "point": "Start_Stop_Command__Supply_Fan", |
69 unknown-field /offered_fix/why | "offered_fix": { | "offered_fix": { "why": "",
71 bad-value /offered_fix/point | Start_Stop_Command__Supply_Fan | Start_Stop_Command__
72 missing-unit /offered_fix/to/unit | {"value": false, "unit": "bool"} | {"value": false}
72 unknown-unit /offered_fix/to/unit | {"value": false, "unit": "bool"} | {"value": 1, "unit": 1}
72 bad-value /offered_fix/to/value | {"value": false | {"value": "release"
72 bad-value /offered_fix/to/value | {"value": false | {"value": 0
72 bad-value /offered_fix/to/value | {"value": false, "unit": "bool"} | {"value": false, "unit": "%"}
73 bad-interval /offered_fix/offered_from_s | 12000 | -1
73 bad-value /offered_fix/offered_from_s | 12000 | null
74 bad-interval /offered_fix/until_s | 100000 | 12000
75 bad-interval /offered_fix/ends_s | 200000 | 12000
"#;

/// Each row changes one thing in `RECORDED`.
const OF_A_RECORDED_CASE: &str = r#"
 6 not-allowed /source/seed | "kind" | "seed": 1, "kind"
 6 not-allowed /source/warmup_s | "kind" | "warmup_s": 0, "kind"
 5 missing-field /source/licence | "licence": "CC BY 4.0", |
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | file:///data
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | https://
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | https://a b
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | 10.123/5678
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | 10.1234567890/5678
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | 10.1234/
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | 10.1234/a\\b
 7 bad-value /source/dataset | https://doi.org/10.1234/5678 | 10.1234/a\u200bb
 8 bad-value /source/version | "2" | 2
 9 bad-value /source/file_digest | 0000ff | 0000f
 9 bad-value /source/file_digest | 0000ff | 0000fF
11 bad-value /source/measured | true | "yes"
14 not-allowed /readings | "equipment" | "readings": {"changes": []}, "equipment"
"#;

#[test]
fn each_mistake_is_refused_by_its_name_and_both_places() {
    for (base, table) in [(PLAIN, OF_A_SIMULATED_CASE), (RECORDED, OF_A_RECORDED_CASE)] {
        for [expected, old, new] in rows(table) {
            assert_eq!(place(&with(base, old, new)), expected, "{old} -> {new}");
        }
    }
}

/// Each field of a case is taken away, and then put to a value of no use, in a file of one line.
#[test]
fn a_part_of_a_case_that_is_missing_or_of_another_type_is_refused() {
    let whole: Value = serde_json::from_str(PLAIN).unwrap();
    for field in whole.as_object().unwrap().keys() {
        let mut case = whole.clone();
        case.as_object_mut().unwrap().remove(field);
        let missing = match field.as_str() {
            "readings" | "context" | "offered_fix" => taken(&case.to_string()).id,
            _ => place(&case.to_string()),
        };
        case[field] = Value::Null;
        let (if_missing, if_null) = match field.as_str() {
            "schema" => ("1 wrong-schema /schema".to_owned(), "wrong-schema"),
            "readings" | "context" | "offered_fix" => ("cold-office".to_owned(), "bad-value"),
            _ => (format!("1 missing-field /{field}"), "bad-value"),
        };
        assert_eq!(missing, if_missing);
        assert_eq!(place(&case.to_string()), format!("1 {if_null} /{field}"));
    }
    let parts =
        "/equipment/0 /equipment/0/serves /equipment/0/facts /readings/changes /readings/changes/0";
    for part in parts.split(' ').chain(["/context/1", "/offered_fix/to"]) {
        let mut case = whole.clone();
        *case.pointer_mut(part).unwrap() = Value::from(1);
        assert_eq!(place(&case.to_string()), format!("1 bad-value {part}"));
    }
}

/// Each row puts something else for the note that the first line of context has, or for the name of the first fact.
const ANSWERS: &str = r#"
57 names-a-rule /context/0/says | A team stays late. | Expect AHU-0021.
57 names-a-rule /context/0/says | A team stays late. | AHU 1021
57 names-a-rule /context/0/says | A team stays late. | tower_0008 opens
57 names-a-rule /context/0/says | A team stays late. | VaV\u20110101
57 names-a-rule /context/0/says | A team stays late. | VAV\u22120101
57 names-a-rule /context/0/says | A team stays late. | an HW-0002a
 3 names-a-rule /id | cold-office | day-for-ahu-0021
 4 names-a-rule /title | The outdoor air | HX-0001
 6 names-a-rule /source/HP-0001 | "kind" | "HP-0001": 1, "kind"
25 names-a-rule /equipment/0/facts/vfd_0004 | "share" | "vfd_0004"
23 names-a-rule /equipment/0/serves/1 | "floor-2" | "floor-2", "SYS-0001"
25 names-a-rule /equipment/0/facts/share/unit | "unit": "1" | "unit": "RTU-0001"
72 names-a-rule /offered_fix/to/value | false | "ERV-0001"
 2 label-in-case /fault | "schema" | "fault": [], "schema"
40 label-in-case /faults/0/state | "id": "f1" | "state": "present", "id": "f1"
45 label-in-case /faults/0/size/symptom | {"value": 20 | {"symptom": 1, "value": 20
25 label-in-case /equipment/0/facts/basis | "share" | "basis"
57 label-in-case /context/0/judgements | "says" | "judgements": 1, "says"
"#;

#[test]
fn a_case_that_gives_the_answer_away_is_refused_wherever_it_does() {
    for [expected, old, new] in rows(ANSWERS) {
        assert_eq!(place(&with(PLAIN, old, new)), expected, "{old} -> {new}");
    }
    // A unit's name, another family, a longer word, a longer and a shorter number, and no or two hyphens are no rules.
    let text = "vav-2101 ABC-0001 xAHU-0001 AHU-00011 AHU-001 AHU0001 AHU--0001";
    taken(&with(PLAIN, "A team stays late.", text));
    // `ſ` is an S in small letters.
    let families = "AHU CHW ERV FCU FPB HP HW HX PMP RTU SYS TOWER VAV VFD \u{17F}y\u{17F}";
    let dashes =
        "\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2015}\u{2043}\u{2212}\u{FE58}\u{FE63}\u{FF0D}";
    for family in families.split(' ') {
        for mark in " _-".chars().chain(dashes.chars()) {
            let text = format!("{family}{mark}0001");
            let text = place(&with(PLAIN, "A team stays late.", &text));
            assert_eq!(text, "57 names-a-rule /context/0/says", "{family}{mark:?}");
        }
    }
}

#[test]
fn what_gives_the_answer_away_is_told_before_a_mistake_that_stands_above_it() {
    let text = with(PLAIN, "\"kelva/gate-plant\"", "7");
    assert_eq!(place(&text), "7 bad-value /source/plant");
    let text = with(&text, "\"ends_s\"", "\"state\"");
    assert_eq!(place(&text), "75 label-in-case /offered_fix/state");
    let text = with(&text, "fault-case/v1", "fault-case/v2");
    assert_eq!(place(&text), "2 wrong-schema /schema");
}

#[test]
fn a_key_that_is_too_long_is_told_by_its_line_and_the_object_that_has_it() {
    let at_most = "k".repeat(64);
    let text = |key: &str| with(PLAIN, "\"share\": {", &format!("\"{key}\": {{"));
    taken(&text(&at_most));
    assert_eq!(
        place(&text(&format!("{at_most}k"))),
        "25 unknown-field /equipment/0/facts"
    );
    // The keys of an object are measured before the first of them is judged.
    let (label, long) = (with(PLAIN, "\"share\"", "\"state\""), "k".repeat(65));
    assert_eq!(place(&label), "25 label-in-case /equipment/0/facts/state");
    let both = with(&label, "has_coil", &long);
    assert_eq!(place(&both), "26 unknown-field /equipment/0/facts");
    let of_two_bytes = "é".repeat(64);
    let error = refused(&text(&of_two_bytes));
    assert_eq!(error.pointer, format!("/equipment/0/facts/{of_two_bytes}"));
}

#[test]
fn an_error_shows_no_value_and_cleans_a_key() {
    let error = refused(&with(
        PLAIN,
        "\"kind\"",
        "\"a\\u202eb\\n\": \"secret\", \"kind\"",
    ));
    assert_eq!(error.pointer, "/source/a\u{202e}b\n");
    let text = error.to_string();
    assert!(text.starts_with("line 6, /source/a\\u{202e}b\\u{a}: unknown-field: expected one of"));
    assert!(!text.contains("secret") && !format!("{error:?}").contains("secret"));
    let again = refused(&with(
        PLAIN,
        "\"kind\"",
        "\"\\u202e\": 1, \"\\u202e\": 2, \"kind\"",
    ));
    assert_eq!(
        again.to_string(),
        "line 6: not-json: expected each key once, and \"\\u{202e}\" is there twice"
    );
}

#[test]
fn an_error_cuts_a_long_key_and_a_long_place() {
    let twice = format!("\"{0}\": 1, \"{0}\": 2, \"kind\"", "k".repeat(300));
    let error = refused(&with(PLAIN, "\"kind\"", &twice));
    let cut = "k".repeat(200);
    assert!(
        error
            .expected
            .ends_with(&format!("\"{cut}\" is there twice"))
    );
    let key = "k".repeat(64);
    let deep =
        format!(r#""{key}": {{"{key}": {{"{key}": {{"{key}": {{"state": 1}}}}}}}}, "schema""#);
    let error = refused(&with(PLAIN, "\"schema\"", &deep));
    assert_eq!(
        error.pointer,
        format!("{}/state", format!("/{key}").repeat(4))
    );
    let cut = format!("line 2, {}: label-in-case", &error.pointer[..200]);
    assert!(error.to_string().starts_with(&cut));
}

#[test]
fn an_offered_fix_is_for_an_item_that_the_case_lists() {
    let (before, fix) = PLAIN.split_once("\"offered_fix\"").unwrap();
    let of = |item| format!("{before}\"offered_fix\"{}", with(fix, "ahu1", item));
    let expected = "70 no-place-to-act /offered_fix/equipment";
    assert_eq!(place(&of("ahu9")), expected);
    let fix = taken(&of("vav1")).offered_fix.unwrap();
    assert_eq!(fix.equipment, "vav1");
}

/// So that no name is only in the list. The last four have a test of their own in another file.
#[test]
fn every_name_of_an_error_is_met_by_a_test() {
    let met = [
        OF_A_SIMULATED_CASE,
        OF_A_RECORDED_CASE,
        ANSWERS,
        KINDS,
        "cannot-read file-too-large not-json overlapping-faults",
    ];
    let met: HashSet<_> = met
        .iter()
        .flat_map(|text| text.split_whitespace())
        .collect();
    for name in ErrorName::ALL {
        assert!(met.contains(name.word()), "{name}");
    }
}
