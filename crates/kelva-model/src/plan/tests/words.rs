//! That the lines for the log say what changes, the strongest first and each row once, and that nobody is named in them.

use std::cell::Cell;

use kelva_base::text::is_unsafe;
use proptest::prelude::*;
use proptest::test_runner::TestRunner;

use super::*;
use crate::plan::words::in_words;
use crate::record::{ChangeClass, FAULT_RULE, NETWORK, RULE_INPUT, SETTING};
use crate::rows::RowId;
use crate::value::{KeyType, ValueType};

/// The most bytes of a line about a record of the node, whatever stands in its rows.
const LONGEST_LINE: usize = 4_096;

const ADA: &str = "Ada Example";

/// A row of this record that is so now and is to be so. `null` is for none.
fn planned(record: &Record, key: &str, [before, after]: [&Value; 2]) -> PlannedRow {
    let [before, after] = [before, after].map(|it| it.as_object().cloned());
    let (record_name, key) = (record.name.to_owned(), key.to_owned());
    PlannedRow {
        classes: Classes::of(Some(record), before.as_ref(), after.as_ref()),
        row: RowId {
            record: record_name,
            key,
        },
        read_in: Some(1),
        read: before.clone(),
        before,
        after,
    }
}

fn lines(rows: &[PlannedRow]) -> Vec<String> {
    in_words(RECORDS, false, rows)
}

fn line(record: &Record, key: &str, both: [&Value; 2]) -> String {
    let [line] = &lines(&[planned(record, key, both)])[..] else {
        panic!("one row has one line");
    };
    line.clone()
}

/// A key as the node makes one.
fn key_of(record: &Record) -> String {
    match record.key {
        KeyType::Own(kind) | KeyType::Of(kind) => format!("{}_{}", kind.prefix(), "0".repeat(26)),
        KeyType::Name => "AHU-0039/supply_fan".to_owned(),
    }
}

/// Of every record of the file one row that is edited, and what stands in the log for it.
#[test]
fn a_row_is_one_line_with_what_each_field_of_it_was_and_is() {
    let (one, two) = (text_id::<kind::Point>(1), text_id::<kind::Point>(2));
    let device = text_id::<kind::Device>(1);
    let network = text_id::<kind::Network>(1);
    for (record, key, before, after, expected) in [
        (
            NETWORK,
            &*network,
            json!({ "broadcast": "192.0.2.255" }),
            json!({ "broadcast": "192.0.2.127" }),
            r#": broadcast "192.0.2.255" -> "192.0.2.127""#,
        ),
        (
            crate::record::DEVICE,
            &device,
            json!({ "network": network, "instance": 5, "address": "192.0.2.20:47808" }),
            json!({ "network": network, "instance": 6, "address": "192.0.2.21:47808" }),
            r#": address "192.0.2.20:47808" -> "192.0.2.21:47808"; instance 5 -> 6"#,
        ),
        (
            crate::record::POINT,
            &one,
            json!({ "name": "Fan", "lowest": 0, "highest": 1.5, "unit": "K" }),
            json!({ "name": "Pump", "lowest": -5, "highest": 1.5, "scale": "ratio" }),
            r#": lowest 0 -> -5; name changed; scale nothing -> "ratio"; unit "K" -> nothing"#,
        ),
        (
            FAULT_RULE,
            "AHU-0039",
            json!({ "program_key": "ab12" }),
            json!({ "program_key": "ab13" }),
            r#": program_key "ab12" -> "ab13""#,
        ),
        (
            RULE_INPUT,
            "AHU-0039/supply_fan",
            json!({ "point": one, "device_fault": "hold" }),
            json!({ "point": two, "device_fault": "pass", "device_fault_reason": "Ada knows it" }),
            &*format!(
                r#": device_fault "hold" -> "pass"; device_fault_reason changed; point "{one}" -> "{two}""#
            ),
        ),
        (
            SETTING,
            "site.time_zone",
            json!({ "value": "Etc/UTC" }),
            json!({ "value": "America/Denver" }),
            r#": value "Etc/UTC" -> "America/Denver""#,
        ),
        (
            ROLE,
            "operator",
            json!({ "rights": ["read"] }),
            json!({ "rights": ["read", "command"] }),
            r#": rights ["read"] -> ["read","command"] (added "command")"#,
        ),
    ] {
        let name = record.name;
        let says = line(&record, key, [&before, &after]);
        assert_eq!(says, format!("changed {name} \"{key}\"{expected}"));
        let says = line(&record, key, [&Value::Null, &after]);
        assert_eq!(says, format!("new {name} \"{key}\""));
        let says = line(&record, key, [&before, &Value::Null]);
        assert_eq!(says, format!("removed {name} \"{key}\""));
    }
}

/// Also when somebody has altered the store, and in every field that a record gets one day.
#[test]
fn no_line_has_the_name_or_the_reason_of_a_person_wherever_it_stands() {
    let (mut hidden, mut shown) = (Vec::new(), Vec::new());
    for record in RECORDS {
        let key = key_of(record);
        for field in record.fields {
            let row = |says: &str| json!({ field.name: says, ADA: says });
            let (one, other) = (row(ADA), row("Ada Example, again"));
            for both in [[&one, &other], [&one, &Value::Null], [&Value::Null, &other]] {
                let says = line(record, &key, both);
                if says.contains("Ada") {
                    shown.push((record.name, field.name));
                }
                // And in the place of the key.
                let says = line(record, ADA, both);
                assert!(!says.contains(&format!("{} \"Ada", record.name)), "{says}");
            }
            if field.value == ValueType::Text {
                hidden.push((record.name, field.name));
            }
        }
    }
    // These say what something is, and no person fills them. The other texts are only said to have changed.
    let codes = [("fault_rule", "program_key"), ("rule_input", "input")];
    assert_eq!(shown, codes);
    hidden.retain(|it| !codes.contains(it));
    assert_eq!(
        hidden,
        [
            ("point", "name"),
            ("rule_input", "device_fault_reason"),
            ("setting", "value")
        ]
    );
}

/// Also one that is declared tomorrow. The time zone is the only one so far.
#[test]
fn of_a_setting_only_the_time_zone_is_told_and_any_other_one_has_only_changed() {
    let value = |value: &str| json!({ "value": value });
    let (one, other) = (value("Etc/UTC"), value("Asia/Tokyo"));
    for key in ["site.contact", "site.time_zone.by", "time_zone", "site"] {
        let says = line(&SETTING, key, [&one, &other]);
        assert_eq!(says, format!("changed setting \"{key}\": value changed"));
    }
    let says = line(&SETTING, "site.time_zone", [&one, &other]);
    let zone = r#"changed setting "site.time_zone": value "Etc/UTC" -> "Asia/Tokyo""#;
    assert_eq!(says, zone);
}

#[test]
fn what_is_not_told_is_said_to_have_changed() {
    let point = |row: Value| {
        let was = json!({ "device": text_id::<kind::Device>(1), "lowest": 1 });
        line(&crate::record::POINT, ADA, [&was, &row])
    };
    let begins = "changed point with a key that is no id or code: ";
    let one = point(json!({ "device": ADA, "lowest": "1", ADA: 1 }));
    assert_eq!(
        one,
        format!("{begins}device changed; lowest changed; 1 field that nobody has declared")
    );
    let two =
        point(json!({ "device": text_id::<kind::Device>(1), "lowest": 1, ADA: 1, "by": ADA }));
    let says = "2 fields that nobody has declared";
    assert_eq!(two, format!("{begins}{says}"));
}

/// The one before is somebody's as well, when a start replaces what they have written.
#[test]
fn a_value_is_told_only_when_the_one_before_and_the_one_after_may_be() {
    let grant = crate::record::GRANT;
    let key = text_id::<kind::Grant>(1);
    let role = |role: &str| json!({ "role": role });
    let (theirs, code) = (role(ADA), role("operator"));
    for both in [[&theirs, &code], [&code, &theirs]] {
        let says = format!("changed grant \"{key}\": role changed");
        assert_eq!(line(&grant, &key, both), says);
    }
}

/// Of the longest list, which has no bound where it is compared, and of what is shown of a short text.
#[test]
fn a_side_that_is_cut_says_how_many_bytes_are_left_out() {
    let rights = json!({ "rights": (0..200).map(|it| format!("right_{it}")).collect::<Vec<_>>() });
    let says = line(&ROLE, "operator", [&json!({}), &rights]);
    let whole = rights["rights"].to_string();
    let (shown, left_out) = (&whole[..1_200], whole.len() - 1_200);
    let ends = format!("rights nothing -> {shown}... ({left_out} bytes left out)");
    assert!(says.ends_with(&ends), "{says}");

    let marks = |last: &str| json!({ "value": "\u{202e}".repeat(160) + last });
    let says = line(&SETTING, "site.time_zone", [&marks("a"), &marks("b")]);
    // The quotation marks, the marks with eight bytes each, and the letter.
    let ends = format!("... ({} bytes left out)", 2 + 160 * 8 + 1 - 1_200);
    let [left, right] = says.split(" -> ").collect::<Vec<_>>()[..] else {
        panic!("{says}");
    };
    assert!(left.ends_with(&ends) && right.ends_with(&ends), "{says}");
}

/// Anybody who can write to the store can call a record as they like.
#[test]
fn a_record_that_nobody_has_declared_is_counted_without_its_name() {
    let unknown = |name: &'static str| Record { name, ..SETTING };
    let row = |name| planned(&unknown(name), "a", [&Value::Null, &json!({})]);
    let mut rows = vec![row("Ada\nExample"), of_kind(5, 1), row("ada")];
    let says = "the first site revision, with 1 of point, 2 of records that nobody has declared";
    assert_eq!(in_words(RECORDS, true, &rows), [says]);
    assert_eq!(
        lines(&rows)[1],
        "a row of a record that nobody has declared"
    );
    // They have no class of their own here, so the points come first.
    rows.iter_mut()
        .for_each(|it| it.classes = Classes::default());
    let points = (0..100).map(|it| of_kind(5, it));
    let lines = lines(&points.chain(rows).collect::<Vec<_>>());
    let says = "and 3 more: 1 of point, 2 of records that nobody has declared";
    assert_eq!(lines[100], says);
}

/// How people reach the node. No record of the node has a field of this class yet.
const PROVIDER: Record = Record {
    name: "provider",
    added: ChangeClass::Reachability,
    ..SETTING
};

/// A row of each class, the strongest first, and at the end one that has two of them.
const KINDS: usize = 8;

fn of_kind(kind: usize, number: usize) -> PlannedRow {
    let bytes = std::array::from_fn(|at| number.to_be_bytes().get(at).copied().unwrap_or_default());
    let point = kelva_base::id::PointId::mint(std::time::UNIX_EPOCH, bytes).unwrap();
    let (point, name) = (point.to_string(), format!("n{number}"));
    let (none, named) = (
        Value::Null,
        |name: &str| json!({ "name": name, "lowest": 0 }),
    );
    let point = |before, after| planned(&crate::record::POINT, &point, [&before, &after]);
    match kind {
        0 => planned(&PROVIDER, &name, [&none, &json!({})]),
        1 => planned(&ROLE, &name, [&none, &json!({})]),
        2 => planned(&FAULT_RULE, &name, [&none, &json!({})]),
        3 => point(named("Fan"), none),
        4 => point(named("Fan"), json!({ "name": "Fan", "lowest": 1 })),
        5 => point(none, named("Fan")),
        6 => point(named("Fan"), named("Pump")),
        // The name changes, and what the binding was decided on.
        _ => point(
            named("Fan"),
            json!({ "name": "Pump", "lowest": 0, "kind": "text" }),
        ),
    }
}

/// Where a row of this kind stands among the classes.
const fn place(kind: usize) -> usize {
    if kind == 7 { 3 } else { kind }
}

/// Holds the lines of these kinds of rows against the order and the counts that are worked out here.
fn one_run(kinds: &[usize], ends: &Cell<[u32; 2]>) -> Result<(), TestCaseError> {
    let declared: Vec<_> = RECORDS.iter().copied().chain([PROVIDER]).collect();
    let mut rows: Vec<_> = kinds.iter().enumerate().collect();
    let rows_of = |kinds: &[(usize, &usize)]| -> Vec<_> {
        kinds
            .iter()
            .map(|(number, kind)| of_kind(**kind, *number))
            .collect()
    };
    let found = in_words(&declared, false, &rows_of(&rows));
    let mut expected = Vec::new();
    for strength in 0..KINDS {
        expected.extend(rows.extract_if(.., |(_, kind)| place(**kind) == strength));
    }
    let rest = expected.split_off(expected.len().min(100));
    let alone = |row: PlannedRow| in_words(&declared, false, &[row]).remove(0);
    let mut lines: Vec<_> = rows_of(&expected).into_iter().map(alone).collect();
    let mut counts = std::collections::BTreeMap::<_, usize>::new();
    for (_, kind) in &rest {
        let record = ["provider", "role", "fault_rule"]
            .get(**kind)
            .unwrap_or(&"point");
        *counts.entry(*record).or_default() += 1;
    }
    let counts: Vec<_> = counts
        .iter()
        .map(|(record, count)| format!("{count} of {record}"))
        .collect();
    let [mut whole, mut cut] = ends.get();
    if rest.is_empty() {
        whole += 1;
    } else {
        cut += 1;
        lines.push(format!("and {} more: {}", rest.len(), counts.join(", ")));
    }
    ends.set([whole, cut]);
    prop_assert_eq!(found, lines);
    Ok(())
}

/// The strongest class first, in the order of the rows within one, and what has no line is counted by its record.
#[test]
fn every_row_has_a_line_or_is_counted_and_no_weaker_one_comes_before_a_stronger_one() {
    let ends = Cell::new([0; 2]);
    for count in [0, 1, 99, 100, 101, 102, 1_000] {
        let kinds: Vec<_> = (0..count).map(|it| KINDS - 1 - it % KINDS).collect();
        one_run(&kinds, &ends).unwrap();
    }
    assert_eq!(ends.get(), [4, 3]);
    let config = ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let kinds = prop::collection::vec(0..KINDS, 0..250);
    TestRunner::new(config)
        .run(&kinds, |kinds| one_run(&kinds, &ends))
        .unwrap();
}

/// A thousand renamed points, and somewhere behind them the one change of what runs.
#[test]
fn a_change_of_what_runs_is_not_lost_behind_a_thousand_names() {
    let mut rows: Vec<_> = (0..1_000).map(|it| of_kind(6, it)).collect();
    let hold = json!({ "device_fault": "hold" });
    let pass = json!({ "device_fault": "pass", "device_fault_reason": "Ada knows it" });
    rows.push(planned(&RULE_INPUT, "AHU-0039/supply_fan", [&hold, &pass]));
    let lines = lines(&rows);
    let says = r#"changed rule_input "AHU-0039/supply_fan": device_fault "hold" -> "pass"; device_fault_reason changed"#;
    assert_eq!((lines.len(), &*lines[0]), (101, says));
    assert_eq!(lines[100], "and 901 more: 901 of point");
}

#[test]
fn the_first_revision_of_a_site_is_one_line_with_its_counts() {
    let kinds = [5, 2, 5, 1, 5].into_iter().enumerate();
    let rows: Vec<_> = kinds.map(|(number, kind)| of_kind(kind, number)).collect();
    let says = "the first site revision, with 1 of fault_rule, 3 of point, 1 of role";
    assert_eq!(in_words(RECORDS, true, &rows), [says]);
    assert!(in_words(RECORDS, true, &[]).is_empty());
}

/// The store can have been altered, and nobody has looked at the file but the check.
#[test]
fn whatever_stands_in_a_row_its_line_is_one_line_that_ends_and_shows_the_difference() {
    let hostile = [
        "a\nb",
        "\u{1b}[2Jx",
        "\u{202e}x",
        "\u{200b}",
        "\"; value \"x",
    ];
    let long = ["\u{10fffd}", "\u{202e}", "x", "\n"].map(|it| it.repeat(30_000 / it.len()));
    let rights = |count| {
        (0..count)
            .map(|it| format!("right_{it}"))
            .collect::<Vec<_>>()
    };
    let texts = hostile.into_iter().map(str::to_owned).chain(long);
    // The two differ at the very end.
    let mut both: Vec<_> = texts.map(|it| [json!(it), json!(it + "y")]).collect();
    both.push([json!(rights(3_000)), json!(rights(3_001))]);
    both.push([json!([[["a"]]]), json!({ "a\n": 5 })]);
    both.push([Value::Null, json!(rights(3_000))]);
    let mut longest = 0;
    for record in RECORDS {
        for [before, after] in &both {
            let row = |value: &Value| {
                let fields = record
                    .fields
                    .iter()
                    .map(|it| (it.name.to_owned(), value.clone()));
                Value::Object(fields.filter(|(_, value)| !value.is_null()).collect())
            };
            let time_zone = "site.time_zone".to_owned();
            for key in [
                key_of(record),
                before.to_string(),
                "k".repeat(256),
                time_zone,
            ] {
                let says = line(record, &key, [&row(before), &row(after)]);
                assert!(!says.contains(is_unsafe), "{says}");
                longest = longest.max(says.len());
                // The one row with nothing but a text that is shown.
                if record.name == SETTING.name && key == "site.time_zone" && before.is_string() {
                    let (left, right) = says.split_once(" -> ").unwrap();
                    assert!(right.ends_with("y\"") && !left.ends_with("y\""), "{says}");
                }
                if record.name == ROLE.name && before.is_array() && after.is_array() {
                    let added = r#" -> 3001 values (added "right_3000")"#;
                    assert!(says.ends_with(added), "{says}");
                }
            }
        }
    }
    assert!((1_000..=LONGEST_LINE).contains(&longest), "{longest}");
    let zone = |zone: &str| json!({ "value": zone });
    let says = line(
        &SETTING,
        "site.time_zone",
        [&zone("Etc/UTC"), &zone("a\u{202e}\n")],
    );
    assert!(
        says.ends_with(r#": value "Etc/UTC" -> "a\u{202e}\n""#),
        "{says}"
    );
}
