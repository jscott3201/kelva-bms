//! Each bound on both sides: the last thing that is taken, and the first that is not.

use super::{PLAIN, RECORDED, place, rows, taken, with, written_out};

/// Each row: the line, the name and the pointer of the error past the bound, what is replaced, and by what at the bound
/// and past it. `<x*3>` stands for `xxx`.
const SIMULATED: &str = r#"
 3 bad-value /id | cold-office | <a*64> | <a*65>
 4 bad-value /title | The outdoor air damper stays shut | <a*200> | <a*201>
 4 bad-value /title | The outdoor air damper stays shut | <é*200> | <é*201>
 7 bad-value /source/plant | kelva/gate-plant | <é*64> | <é*65>
 8 bad-value /source/plant_version | 0123456789abcdef | <é*200> | <é*201>
 9 bad-value /source/weather | winter | <é*64> | <é*65>
10 bad-value /source/warmup_s | 86400 | 31622400 | 31622401
10 bad-value /source/warmup_s | 86400 | 0 | -1
11 bad-value /source/seed | "seed": 7 | "seed": 4294967295 | "seed": 4294967296
11 bad-value /source/seed | "seed": 7 | "seed": -0 | "seed": -1
11 bad-value /source/seed | "seed": 7 | "seed": 1 | "seed": 4294967297
11 bad-value /source/seed | "seed": 7 | "seed": 1 | "seed": 18446744073709551617
14 bad-value /clock/start | 2027-01-12 | 0010-12-30 | 0010-12-29
14 bad-value /clock/start | 2027-01-12T00:00:00 | 9990-01-02T23:59:59 | 9990-01-03T00:00:00
17 bad-value /clock/step_s | "step_s": 60 | "step_s": 1 | "step_s": 0
17 bad-value /clock/step_s | "step_s": 60 | "step_s": 3600 | "step_s": 3601
36 bad-value /equipment/1/id | vav1 | <a*64> | <a*65>
22 bad-value /equipment/0/class | Air_Handling_Unit | <A*58> | <A*59>
23 bad-value /equipment/0/serves/0 | floor-2 | <é*64> | <é*65>
25 bad-value /equipment/0/facts/share/value | 0.3 | 1000000000 | 1000000000.0001
25 bad-value /equipment/0/facts/share/value | 0.3 | -1e9 | -1000000000.0001
28 bad-value /equipment/0/facts/least/by | Speed_Sensor__Supply_Fan | <A*64> | <A*65>
30 bad-value /equipment/0/facts/least/table/0/0 | [10, 15] | [-1e9, 15] | [-1000000000.0001, 15]
30 bad-value /equipment/0/facts/least/table/1/1 | 10.5 | 1e9 | 1000000000.0001
45 bad-value /faults/0/size/value | "value": 20 | "value": 100 | "value": 100.0001
45 bad-value /faults/0/size/value | "value": 20 | "value": 0 | "value": -0.0001
46 bad-interval /faults/0/from_s | "from_s": 600 | "from_s": 0 | "from_s": -1
47 bad-interval /faults/0/to_s | "to_s": 1200 | "to_s": 601 | "to_s": 600
47 bad-interval /faults/0/to_s | "to_s": 1200 | "to_s": 86400 | "to_s": 86401
46 bad-value /faults/0/from_s | "from_s": 600 | "from_s": 601 | "from_s": 315360001
51 bad-value /readings/seed | "seed": 9 | "seed": 4294967295 | "seed": 4294967296
53 bad-value /readings/changes/0/noise_sd | 0.1 | 0 | -1e-9
53 bad-value /readings/changes/0/offset | "offset": 0.3 | "offset": 1e9 | "offset": 1000000000.0001
57 bad-value /context/0/says | A team stays late. | <é*500> | <é*501>
57 bad-value /context/0/known_from_s | 90 | 315360000 | 315360001
57 bad-value /context/0/known_from_s | 90 | -315360000 | -315360001
57 names-a-person /context/0/by | tenant_contact | person-<1*57> | person-<1*58>
59 bad-value /context/1/id | c2 | <a*64> | <a*65>
61 bad-value /context/1/area | "area": "floor-2" | "area": "<é*64>" | "area": "<é*65>"
62 bad-value /context/1/from_s | -7200 | -315360000 | -315360001
62 bad-interval /context/1/from_s | -7200 | 315359999 | 315360000
63 bad-value /context/1/to_s | "to_s": null | "to_s": 315360000 | "to_s": 315360001
66 bad-value /context/1/replaces | "replaces": "c1" | "replaces": "<a*64>" | "replaces": "<a*65>"
72 bad-value /offered_fix/to/value | false, "unit": "bool" | 1e9, "unit": "%" | 1000000000.0001, "unit": "%"
72 unknown-unit /offered_fix/to/unit | false, "unit": "bool" | 1, "unit": "<é*64>" | 1, "unit": "<é*65>"
73 bad-interval /offered_fix/offered_from_s | 12000 | 0 | -1
73 bad-interval /offered_fix/offered_from_s | 12000 | 86399 | 86400
74 bad-interval /offered_fix/until_s | 100000 | 12001 | 12000
74 bad-value /offered_fix/until_s | 100000 | 315360000 | 315360001
75 bad-value /offered_fix/ends_s | 200000 | 315360000 | 315360001
"#;

const OF_A_RECORDING: &str = r#"
 7 bad-value /source/dataset | 10.1234/5678 | 10.1234/<a*176> | 10.1234/<a*177>
 8 bad-value /source/version | "2" | "<é*200>" | "<é*201>"
10 bad-value /source/licence | CC BY 4.0 | <é*200> | <é*201>
13 bad-value /clock/duration_s | 86400, "step_s": 60 | 31622400, "step_s": 60 | 31622401, "step_s": 23
13 bad-value /clock/duration_s | 86400, "step_s": 60 | 1, "step_s": 1 | 0, "step_s": 1
13 too-many /clock/duration_s | 86400, "step_s": 60 | 600000, "step_s": 1 | 600001, "step_s": 1
"#;

#[test]
fn a_value_is_taken_at_its_bound_and_refused_past_it() {
    for (base, table) in [(PLAIN, SIMULATED), (RECORDED, OF_A_RECORDING)] {
        for [expected, old, at, past] in rows(table) {
            taken(&with(base, old, &written_out(at)));
            assert_eq!(
                place(&with(base, old, &written_out(past))),
                expected,
                "{old} -> {past}"
            );
        }
    }
    // A fault begins at the last second at the latest, and then goes on to the end.
    let to_the_end = with(PLAIN, "\"to_s\": 1200", "\"to_s\": null");
    let from = |second: &str| {
        with(
            &to_the_end,
            "\"from_s\": 600",
            &format!("\"from_s\": {second}"),
        )
    };
    taken(&from("86399"));
    assert_eq!(place(&from("86400")), "46 bad-interval /faults/0/from_s");
}

/// Each row: the line, the name and the pointer of the error for one item too many, where the list begins, how many items
/// can come to those that it has in `PLAIN`, and such an item, in which `#` stands for a number of its own.
const LISTS: &str = r##"
19 too-many /equipment | "equipment": [ | 62 | {"id": "e#", "class": "brick:Pump"}
23 too-many /equipment/0/serves | "serves": [ | 63 | "#"
24 too-many /equipment/0/facts | "facts": { | 60 | "f#": {"value": 1, "unit": "1"}
30 too-many /equipment/0/facts/least/table | "table": [ | 62 | [0.#, 1]
38 too-many /faults | "faults": [ | 63 | {"id": "g#", "equipment": "ahu1", "part": "Fan_#", ~}
52 too-many /readings/changes | "changes": [ | 255 | {"point": "P#", "unit": "K", "offset": 1}
56 too-many /context | "context": [ | 998 | {"id": "d#", "kind": "note", "says": "-", "known_from_s": #}
"##;

#[test]
fn a_list_is_taken_with_as_many_items_as_it_can_have_and_refused_with_one_more() {
    let stopped = r#""acts_on": "component", "kind": "stopped", "from_s": 0, "to_s": null"#;
    for [expected, list, most, item] in rows(LISTS) {
        let item = item.replace('~', stopped);
        let text = |count: usize| {
            // Numbers of four digits, so that they also go up as decimals.
            let items = (1000..1000 + count).map(|n| item.replace('#', &n.to_string()));
            with(
                PLAIN,
                list,
                &format!("{list}{},", items.collect::<Vec<_>>().join(",")),
            )
        };
        let most = most.parse().unwrap();
        taken(&text(most));
        assert_eq!(place(&text(most + 1)), expected);
    }
}

#[test]
fn a_list_is_taken_with_as_few_items_as_it_can_have_and_refused_with_one_less() {
    let bare = with(
        RECORDED,
        "\"faults\": [\n  ]",
        "\"faults\": [], \"context\": []",
    );
    assert!(taken(&bare).context.is_empty());
    let item = "{\"id\": \"ahu1\", \"class\": \"brick:Air_Handling_Unit\"}";
    assert_eq!(place(&with(&bare, item, "")), "14 bad-value /equipment");
    let place_of_the_table = "30 bad-value /equipment/0/facts/least/table";
    assert_eq!(place(&with(PLAIN, "[10, 15], ", "")), place_of_the_table);
    let empty = "Handling_Unit\", \"serves\": [], \"facts\": {}";
    let nothing = with(&bare, "Handling_Unit\"", empty);
    let item = &taken(&nothing).equipment[0];
    assert!(item.serves.is_empty() && item.facts.is_empty());
}
