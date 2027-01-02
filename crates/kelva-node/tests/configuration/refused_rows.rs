//! Rows that do not fit together, as somebody can have left them in a store: each is refused by its name.

use std::sync::LazyLock;

use kelva_base::id::kind;
use kelva_base::text::is_unsafe;
use kelva_model::rows::SiteRows;
use kelva_node::configuration::{At, Configuration, MAX_POINTS, rows_of};
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::{Value, json};

use crate::fixture::{COMMAND, RULE, STATUS, accepted, edit, good, id, line_of, name_of};
use crate::rows::{as_json, from_json, read, through_a_revision};

static GOOD: LazyLock<Configuration> = LazyLock::new(|| accepted(&good()));

fn rows() -> SiteRows {
    rows_of(GOOD.site()).unwrap()
}

/// The same rows, but that the unit of the temperature is stated.
static STATED: LazyLock<SiteRows> = LazyLock::new(|| {
    let text = edit(&good(), "\nunit = \"DEG_C\"", "\nstated_unit = \"DEG_C\"");
    rows_of(accepted(&text).site()).unwrap()
});

/// What is wrong with the rows of the good file after `alter` has changed them: the record and the field, or the line of
/// the file, and the name of the problem.
fn found(alter: impl FnOnce(&mut Value)) -> Vec<String> {
    let mut records = as_json(&rows(), |_| true);
    alter(&mut records);
    let Err(refused) = read(&from_json(&records), &GOOD) else {
        return Vec::new();
    };
    let findings = refused.findings.iter().map(|it| {
        assert!(!it.to_string().contains(is_unsafe), "{it}");
        let place = match &it.place {
            At::Row(place) => match &place.field {
                Some(field) => format!("{} {field}", place.row.record),
                None => place.row.record.clone(),
            },
            place => place.to_string(),
        };
        format!("{place}: {}", name_of(&it.problem))
    });
    findings.collect()
}

/// The same after these fields of a point were set.
pub fn found_at_a_point(number: u16, fields: Value) -> Vec<String> {
    found(set("point", &point(number), fields))
}

fn point(number: u16) -> String {
    id::<kind::Point>(number).to_string()
}

/// The row of a point with these fields set. A `null` takes the field out.
fn set(record: &'static str, key: &str, fields: Value) -> impl FnOnce(&mut Value) {
    let key = key.to_owned();
    move |records| {
        let row = records[record][&key].as_object_mut().unwrap();
        for (field, value) in fields.as_object().unwrap() {
            if value.is_null() {
                row.remove(field).unwrap();
            } else {
                row.insert(field.clone(), value.clone());
            }
        }
    }
}

#[test]
fn a_point_whose_fields_do_not_go_together_is_refused() {
    // The points of the good file: 1 and 2 are booleans, 3 has a unit, 4 none, 5 states and 6 text.
    for (number, fields, expected) in [
        (1, json!({ "unit": "none" }), &["unit: NotWith"][..]),
        (
            2,
            json!({ "lowest": 0, "highest": 1 }),
            &["lowest: NotWith", "highest: NotWith"],
        ),
        (
            6,
            json!({ "unit": "DEG_C", "scale": "absolute" }),
            &["unit: NotWith", "scale: NotWith"],
        ),
        (
            5,
            json!({ "unit": "none", "scale": "absolute" }),
            &["unit: NotWith", "scale: NotWith"],
        ),
        (4, json!({ "scale": "absolute" }), &["scale: NotWith"]),
        (3, json!({ "scale": null }), &["scale: NeededBy"]),
        (3, json!({ "unit": null }), &["unit: Missing"]),
        (3, json!({ "unit": "NO_SUCH_UNIT" }), &["unit: NotOneOf"]),
        (3, json!({ "scale": "relative" }), &["scale: NotOneOf"]),
        (3, json!({ "lowest": null }), &["lowest: Missing"]),
        (
            3,
            json!({ "lowest": 90, "highest": -40 }),
            &["lowest: NotARange"],
        ),
        (5, json!({ "lowest": 4 }), &["lowest: NotARange"]),
        (5, json!({ "lowest": 0 }), &["lowest: OutOfRange"]),
        (5, json!({ "lowest": 1.5 }), &["lowest: OutOfRange"]),
        (
            5,
            json!({ "highest": 4_294_967_296_u64 }),
            &["highest: OutOfRange"],
        ),
        (
            4,
            json!({ "object_type": "binary-output" }),
            &["kind: KindOfObject"],
        ),
        (
            4,
            json!({ "object_type": "trend-log" }),
            &["object_type: NotOneOf"],
        ),
        (
            4,
            json!({ "property": "status-flags" }),
            &["property: NotOneOf"],
        ),
        (4, json!({ "kind": "numbers" }), &["kind: NotOneOf"]),
        (
            4,
            json!({ "object_instance": 4_194_303 }),
            &["object_instance: OutOfRange"],
        ),
        (
            4,
            json!({ "stale_after_seconds": 901 }),
            &["stale_after_seconds: OutOfRange"],
        ),
        (
            4,
            json!({ "stale_after_seconds": 12 }),
            &["stale_after_seconds: NoRoomForAMissedRead"],
        ),
        (4, json!({ "name": "..." }), &["name: UnusableText"]),
        (4, json!({ "name": "\u{3164}" }), &["name: NotARow"]),
        (4, json!({ "name": "a\u{202e}b" }), &["name: NotARow"]),
        (4, json!({ "name": null }), &["name: NotARow"]),
        (4, json!({ "lowest": 3.4e38 }), &["lowest: NotARow"]),
        (
            4,
            json!({ "device": id::<kind::Device>(2).to_string() }),
            &["device: NotARow"],
        ),
        (4, json!({ "a\nb\u{202e}": 1 }), &["a\nb\u{202e}: NotARow"]),
        // Two points on one object.
        (
            3,
            json!({ "object_type": "analog-output", "object_instance": 4 }),
            &["object_instance: DuplicateAddress"],
        ),
    ] {
        let found = found(set("point", &point(number), fields.clone()));
        let expected = expected.iter().map(|it| format!("point {it}"));
        assert_eq!(found, expected.collect::<Vec<_>>(), "{number}: {fields}");
    }
}

#[test]
fn a_network_a_device_and_a_rule_are_there_once_and_as_the_node_can_use_them() {
    let network = id::<kind::Network>(1).to_string();
    let device = id::<kind::Device>(1).to_string();
    let other = |record: &'static str, key: String| {
        move |records: &mut Value| {
            let row = records[record].as_object().unwrap().values().next();
            records[record][key] = row.unwrap().clone();
        }
    };
    assert_eq!(found(|_| ()), [""; 0]);
    let of_network = |broadcast| found(set("network", &network, json!({ "broadcast": broadcast })));
    let of_device = |address| found(set("device", &device, json!({ "address": address })));
    for (found, expected) in [
        (
            found(other("network", id::<kind::Network>(2).to_string())),
            &["network: OnlyOne"][..],
        ),
        (
            found(other("device", id::<kind::Device>(2).to_string())),
            &["device: OnlyOne"],
        ),
        (
            found(other("fault_rule", "AHU-0001".to_owned())),
            &["fault_rule: OnlyOne"],
        ),
        (of_network("0.0.0.0"), &["network broadcast: WrongForm"]),
        (
            of_network("192.0.2.10"),
            &["network broadcast: SameAddress"],
        ),
        (
            of_network("127.0.0.1"),
            &["network broadcast: OnlySomeLoopback"],
        ),
        (of_device("192.0.2.20:047808"), &["device address: NotARow"]),
        (of_device("192.0.2.20:0"), &["device address: WrongForm"]),
        (of_device("224.0.0.1:47808"), &["device address: WrongForm"]),
        (
            of_device("127.0.0.1:47809"),
            &["device address: OnlySomeLoopback"],
        ),
        (
            found(set("device", &device, json!({ "instance": 4_194_303 }))),
            &["device instance: OutOfRange"],
        ),
        (
            found(set("fault_rule", RULE, json!({ "program_key": "00" }))),
            &["fault_rule program_key: OtherProgram"],
        ),
        (
            found(|records| records["setting"]["site.name"] = json!({ "value": "A" })),
            &["setting: NoSuchSetting"],
        ),
        (
            found(set(
                "setting",
                "site.time_zone",
                json!({ "value": "right/UTC" }),
            )),
            &["setting value: NotAZoneName"],
        ),
        (
            found(|records| records["pump"] = json!({ "P\n1": {} })),
            &["pump: NotARow"],
        ),
        // Two records that there are, and that say nothing of what the node runs.
        (
            found(|records| records["allow_list_entry"] = json!({ point(1): {} })),
            &["allow_list_entry: NotOfASite"],
        ),
        (
            found(|records| records["role"] = json!({ "night": { "rights": [] } })),
            &["role: NotOfASite"],
        ),
    ] {
        assert_eq!(found, expected);
    }
    // Without any row, what the file lets a person command is not there either.
    let line = line_of(&good(), "[allow_list]");
    let (first, second) = (line + 2, line + 3);
    let nothing = found(|records| *records = json!({}));
    let expected = [
        "network: Missing".to_owned(),
        "device: Missing".to_owned(),
        "fault_rule: Missing".to_owned(),
        format!("line {first}, allow_list.points[0]: NoSuchPoint"),
        format!("line {second}, allow_list.points[1]: NoSuchPoint"),
    ];
    assert_eq!(nothing, expected);
}

#[test]
fn an_input_without_its_rule_and_a_rule_without_an_input_are_refused() {
    let status = format!("{RULE}/{STATUS}");
    let command = format!("{RULE}/{COMMAND}");
    let of_status = |fields| found(set("rule_input", &status, fields));
    let of_command = |fields| found(set("rule_input", &command, fields));
    let under = |key: &'static str, from: String| {
        found(move |records| {
            let row = records["rule_input"][from].clone();
            records["rule_input"][key] = row;
        })
    };
    let gone = |record: &'static str, key: String| {
        found(move |records| {
            drop(
                records[record]
                    .as_object_mut()
                    .unwrap()
                    .remove(&key)
                    .unwrap(),
            )
        })
    };
    // The rule and both its inputs, all of them sound, under the name of another rule.
    let named = |rule: &str| {
        found(|records| {
            let row = records["fault_rule"][RULE].take();
            records["fault_rule"] = json!({ rule: row });
            let inputs = [COMMAND, STATUS].map(|input| {
                let mut row = records["rule_input"][format!("{RULE}/{input}")].take();
                row["rule"] = json!(rule);
                (format!("{rule}/{input}"), row)
            });
            records["rule_input"] = inputs.into_iter().collect();
        })
    };
    for (found, expected) in [
        // The library has the first, and this node does not run it.
        (named("AHU-0001"), &["fault_rule: RuleNotOffered"][..]),
        (named("NOPE"), &["fault_rule: NoSuchRule"]),
        (
            gone("fault_rule", RULE.to_owned()),
            &["rule_input rule: NotARow"; 2],
        ),
        (
            gone("rule_input", status.clone()),
            &["fault_rule: InputNotBound"],
        ),
        // The same input a second time, and one that the rule does not have.
        (
            under("AHU-0039/Again", status.clone()),
            &["rule_input: NotARow"],
        ),
        (
            found(|records| {
                let mut row = records["rule_input"][&status].clone();
                row["input"] = json!("Again");
                records["rule_input"]["AHU-0039/Again"] = row;
            }),
            &["rule_input input: NoSuchInput"],
        ),
        (gone("point", point(2)), &["rule_input point: NotARow"]),
        (
            of_status(json!({ "point": point(3) })),
            &["rule_input point: NotBindable"],
        ),
        (
            of_status(json!({ "device_fault": "pass" })),
            &["rule_input device_fault_reason: NeededBy"],
        ),
        (
            of_status(json!({ "device_fault": "Pass" })),
            &["rule_input device_fault: NotARow"],
        ),
        (
            of_status(json!({ "device_fault": "wait" })),
            &["rule_input device_fault: NotOneOf"],
        ),
        (
            of_status(json!({ "out_of_service": "wait" })),
            &["rule_input out_of_service: NotOneOf"],
        ),
        // Nothing is left to a default: a later build could have another one.
        (
            of_status(json!({ "out_of_service": null })),
            &["rule_input out_of_service: NotARow"],
        ),
        (
            of_command(json!({ "device_fault": "hold" })),
            &["rule_input device_fault_reason: NotWith"],
        ),
        (
            of_command(json!({ "device_fault_reason": "!" })),
            &["rule_input device_fault_reason: UnusableText"],
        ),
        (
            found(set(
                "point",
                &point(2),
                json!({ "stale_after_seconds": 15 }),
            )),
            &["point stale_after_seconds: RefreshedTooSlowly"],
        ),
    ] {
        assert_eq!(found, expected);
    }
}

/// The allow list is the file's, and what may be commanded is asked of the rows.
#[test]
fn a_point_of_the_allow_list_can_be_commanded_as_the_rows_have_it() {
    let line = line_of(&good(), "[allow_list]") + 3;
    let place = format!("line {line}, allow_list.points[1]");
    let damper = |fields| found(set("point", &point(4), fields));
    let input = damper(json!({ "object_type": "analog-input" }));
    assert_eq!(input, [format!("{place}: TakesNoCommand")]);
    let text = json!({
        "object_type": "characterstring-value", "kind": "text", "unit": null, "lowest": null, "highest": null,
    });
    assert_eq!(damper(text), [format!("{place}: TextTakesNoCommand")]);
}

#[test]
fn more_points_or_inputs_than_a_file_can_have_are_refused_before_they_are_read() {
    for (record, key) in [
        ("point", point(6)),
        ("rule_input", format!("{RULE}/{STATUS}")),
    ] {
        let found = found(|records| {
            let row = records[record][key].clone();
            for number in 0..MAX_POINTS {
                records[record][format!("{number}")] = row.clone();
            }
        });
        assert_eq!(found, [format!("{record}: TooMany")]);
    }
}

#[test]
fn rows_with_more_mistakes_than_a_person_reads_say_how_many_there_are() {
    let mut records = as_json(&rows(), |_| true);
    for number in 0..150 {
        records["pump"][format!("{number}")] = json!({});
    }
    let refused = read(&from_json(&records), &GOOD).unwrap_err();
    assert_eq!((refused.findings.len(), refused.more), (100, 50));
}

/// A person finds the row in a plan by the same words.
#[test]
fn a_finding_names_the_row_as_a_plan_does() {
    let says = |alter: &dyn Fn(&mut Value)| {
        let mut records = as_json(&rows(), |_| true);
        alter(&mut records);
        let refused = read(&from_json(&records), &GOOD).unwrap_err();
        refused.findings[0].to_string()
    };
    let (three, four) = (point(3), point(4));
    let unit = says(&|records| records["point"][&three]["unit"] = json!("K\u{202e}"));
    assert_eq!(
        unit,
        format!("point \"{three}\", unit: this is no value for it (wrong_type)")
    );
    let address = says(&|records| {
        records["point"][&four]["object_type"] = json!("analog-input");
        records["point"][&four]["object_instance"] = json!(3);
    });
    assert_eq!(
        address,
        format!("point \"{four}\", object_instance: point \"{three}\" has the same address")
    );
    let networks = says(&|records| {
        let (one, two) = (id::<kind::Network>(1), id::<kind::Network>(2));
        records["network"][two.to_string()] = records["network"][one.to_string()].clone();
    });
    let [one, two] = [1, 2].map(id::<kind::Network>);
    let expected =
        format!("network \"{two}\": the node runs one, and network \"{one}\" is there too");
    assert_eq!(networks, expected);
    // The file has the point, and the rows do not.
    let allowed = says(&|records| drop(records["point"].as_object_mut().unwrap().remove(&four)));
    let line = line_of(&good(), "[allow_list]") + 3;
    let expected =
        format!("line {line}, allow_list.points[1]: the site configuration has no point {four}");
    assert_eq!(allowed, expected);
}

/// A value that somebody may have put into a row.
fn value() -> impl Strategy<Value = Value> {
    let values = [
        json!(null),
        json!(true),
        json!(-1),
        json!(0),
        json!(1),
        json!(13),
        json!(0.5),
        json!(1e300),
        json!(4_194_303),
        json!(u64::MAX),
        json!(""),
        json!("none"),
        json!("pass"),
        json!("a\nb"),
        json!("192.0.2.20:047808"),
        json!("DEG_C"),
        json!([]),
        json!({ "a": [1] }),
        json!("x".repeat(70_000)),
    ];
    proptest::sample::select(values.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        max_shrink_time: 10_000,
        ..ProptestConfig::default()
    })]

    /// Rows are refused, or the site says all that they say. So nothing in a row is passed over in silence, and what no
    /// revision can hold is no site.
    #[test]
    fn altered_rows_are_refused_or_say_what_the_site_does(
        changes in proptest::collection::vec((any::<Index>(), any::<Index>(), any::<Index>(), value(), 0..4), 1..4),
    ) {
        let mut rows = STATED.clone();
        for (row, field, other, value, how) in changes {
            let ids: Vec<_> = rows.keys().cloned().collect();
            let (row, other) = (&ids[row.index(ids.len())], &ids[other.index(ids.len())]);
            let names: Vec<_> = rows[row].keys().cloned().collect();
            let name = if names.is_empty() { "name" } else { names[field.index(names.len())].as_str() };
            // What stands in the same field of another row fits more often than anything else.
            let taken = rows[other].get(name).cloned();
            let fields = rows.get_mut(row).unwrap();
            match (how, taken) {
                (0, _) => drop(fields.remove(name)),
                (1, _) => drop(fields.insert(name.to_owned(), value)),
                (_, Some(taken)) => drop(fields.insert(name.to_owned(), taken)),
                (_, None) => drop(rows.remove(row)),
            }
        }
        match (read(&rows, &GOOD), through_a_revision(&rows)) {
            (Ok(site), Some(stored)) => prop_assert_eq!(rows_of(&site).unwrap(), stored),
            (Ok(_), None) => prop_assert!(false, "no revision can hold what was taken"),
            (Err(refused), _) => prop_assert!(!refused.to_string().contains("could not finish"), "{}", refused),
        }
    }
}
