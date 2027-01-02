//! What a file says of the site, as rows, and the site that rows say.

use std::collections::BTreeSet;

use kelva_base::digest::Digest;
use kelva_base::id::{EntityKind, kind};
use kelva_model::canonical;
use kelva_model::document::SectionDocument;
use kelva_model::record::ChangeClass::{
    Additive, Authority, BindingBasis, Control, Label, ReadBehaviour,
};
use kelva_model::record::Presence::{Needed, Optional};
use kelva_model::record::{Change, ChangeClass, Field, Presence, RECORDS};
use kelva_model::revision::LastChange;
use kelva_model::rows::{RowId, SiteRows};
use kelva_model::section::Section;
use kelva_model::value::ValueType::{
    Id, Ipv4, Ipv4WithPort, KeyOf, Number, RegisterName, Text, Whole, Word,
};
use kelva_model::value::{KeyType, ValueType};
use kelva_node::configuration::{
    Configuration, Refused, Site, Wanted, from_rows, rows_of, time_zone_row,
};
use kelva_runtime::author::Author;
use kelva_runtime::binding::DeviceFault;
use serde_json::{Value, json};

use crate::fixture::{
    COMMAND, Folder, RULE, STATUS, accepted, edit, good, id, program_key, set, set_in,
};
use crate::site_store::SiteStore;

/// The rows of the site that a file says. Asserts that they are read back as this site.
#[track_caller]
fn rows(text: &str) -> SiteRows {
    let file = accepted(text);
    let rows = rows_of(file.site()).unwrap();
    assert_same(&read(&rows, &file).unwrap(), file.site());
    rows
}

/// The site that `rows` say beside this file, which has published them.
pub fn read(rows: &SiteRows, file: &Configuration) -> Result<Site, Refused> {
    let approved_by = |_: &RowId| Author::NodeFile(file.file());
    from_rows(rows, file.beside_the_rows(), approved_by)
}

/// Asserts that the two say the same. The points and the inputs of a file are in its order, and those of rows are in
/// theirs, which says nothing.
#[track_caller]
pub fn assert_same(one: &Site, other: &Site) {
    let points = |site: &Site| {
        let mut points = site.points().to_vec();
        points.sort_by_key(|it| it.point.id);
        points
    };
    let inputs = |site: &Site| {
        let mut inputs = site.inputs().to_vec();
        inputs.sort_by(|one, other| one.input.cmp(&other.input));
        inputs
    };
    assert_eq!(one.port(), other.port());
    assert_eq!(one.network(), other.network());
    assert_eq!(points(one), points(other));
    assert_eq!(one.rule().id(), other.rule().id());
    assert_eq!(one.rule().identity(), other.rule().identity());
    assert_eq!(one.equipment(), other.equipment());
    assert_eq!(inputs(one), inputs(other));
    assert_eq!(one.time_zone(), other.time_zone());
}

/// `rows` as records by their names and rows by what they are found by, for these sections.
pub fn as_json(rows: &SiteRows, is_in: impl Fn(Section) -> bool) -> Value {
    let mut records = json!({});
    for (row, fields) in rows {
        let record = RECORDS.iter().find(|it| it.name() == row.record);
        if record.is_none_or(|it| is_in(it.section())) {
            records[&row.record][&row.key] = Value::Object(fields.clone());
        }
    }
    records
}

pub fn from_json(records: &Value) -> SiteRows {
    let mut all = SiteRows::new();
    for (record, rows) in records.as_object().unwrap() {
        for (key, fields) in rows.as_object().unwrap() {
            let (record, key) = (record.clone(), key.clone());
            all.insert(RowId { record, key }, fields.as_object().unwrap().clone());
        }
    }
    all
}

/// The rows after a revision has held them: as the texts of the parts of each section, read again. `None` when none can.
pub fn through_a_revision(rows: &SiteRows) -> Option<SiteRows> {
    let mut all = SiteRows::new();
    for section in Section::ALL {
        let document = as_json(rows, |it| it == section);
        let document = SectionDocument::new(section, &document).ok()?;
        for part in document.parts().parts().values() {
            all.append(&mut from_json(&canonical::read(part.text()).unwrap()));
        }
    }
    Some(all)
}

/// Word for word, so that a name or an end of a range that the writer and the reader both have wrong is seen.
#[test]
fn a_file_gives_one_row_for_each_thing_that_it_names() {
    let (network, device) = (id::<kind::Network>(1), id::<kind::Device>(1));
    let equipment = id::<kind::Equipment>(1);
    let point = |number| id::<kind::Point>(number).to_string();
    let of_device = |name: &str, object: &str, number: u16, kind: &str, stale_after: u16| {
        json!({
            "name": name, "device": device.to_string(), "object_type": object, "object_instance": number,
            "property": "present-value", "kind": kind, "stale_after_seconds": stale_after,
        })
    };
    let with = |mut row: Value, more: Value| {
        row.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        row
    };
    let input = |input: &str, number, more: Value| {
        let point = point(number);
        with(
            json!({ "rule": RULE, "input": input, "point": point }),
            more,
        )
    };
    let expected = json!({
        "network": { network.to_string(): { "broadcast": "192.0.2.255" } },
        "device": { device.to_string(): {
            "network": network.to_string(), "instance": 1001, "address": "192.0.2.20:47808",
        } },
        "point": {
            point(1): of_device("Supply fan command", "binary-output", 1, "boolean", 14),
            point(2): of_device("Supply fan status", "binary-input", 2, "boolean", 13),
            point(3): with(
                of_device("Supply air temperature", "analog-input", 3, "number", 60),
                json!({ "unit": "DEG_C", "scale": "absolute", "lowest": -40, "highest": 85.5 }),
            ),
            point(4): with(
                of_device("Outdoor air damper", "analog-output", 4, "number", 900),
                json!({ "unit": "none", "lowest": 0, "highest": 100 }),
            ),
            point(5): with(
                of_device("Operating mode", "multi-state-value", 5, "multistate", 61),
                json!({ "lowest": 1, "highest": 4 }),
            ),
            point(6): of_device("Nöte of the site", "characterstring-value", 6, "text", 62),
        },
        "fault_rule": { RULE: { "program_key": program_key(), "equipment": equipment.to_string() } },
        "rule_input": {
            format!("{RULE}/{COMMAND}"): input(COMMAND, 1, json!({
                "device_fault": "pass", "out_of_service": "hold",
                "device_fault_reason": "The board reports a fault that it does not have",
            })),
            // Its two defaults stand in the row.
            format!("{RULE}/{STATUS}"): input(STATUS, 2, json!({
                "device_fault": "hold", "out_of_service": "pass",
            })),
        },
        "setting": { "site.time_zone": { "value": "America/Chicago" } },
    });
    let rows = rows(&good());
    assert_eq!(rows, from_json(&expected));
    assert_eq!(through_a_revision(&rows).unwrap(), rows);
}

/// A record, its section, what its rows are found by, the classes of a new one and of one that goes away, and its fields: the
/// name, the type, whether it has to be there, and the class of an edit.
type Declared = (
    &'static str,
    Section,
    KeyType,
    [ChangeClass; 2],
    &'static [(&'static str, ValueType, Presence, ChangeClass)],
);

/// The table of the configuration note, "Sections of the site configuration".
const TABLE: &[Declared] = &[
    (
        "network",
        Section::Drivers,
        KeyType::Own(EntityKind::Network),
        [Additive, BindingBasis],
        &[("broadcast", Ipv4, Needed, ReadBehaviour)],
    ),
    (
        "device",
        Section::Drivers,
        KeyType::Own(EntityKind::Device),
        [Additive, BindingBasis],
        &[
            ("network", Id(&[EntityKind::Network]), Needed, BindingBasis),
            ("instance", Whole, Needed, BindingBasis),
            ("address", Ipv4WithPort, Needed, ReadBehaviour),
        ],
    ),
    (
        "point",
        Section::Drivers,
        KeyType::Own(EntityKind::Point),
        [Additive, BindingBasis],
        &[
            ("name", Text, Needed, Label),
            ("device", Id(&[EntityKind::Device]), Needed, BindingBasis),
            ("object_type", RegisterName, Needed, BindingBasis),
            ("object_instance", Whole, Needed, BindingBasis),
            ("property", RegisterName, Needed, BindingBasis),
            ("kind", Word, Needed, BindingBasis),
            ("unit", RegisterName, Optional, ReadBehaviour),
            ("stated_unit", RegisterName, Optional, ReadBehaviour),
            ("scale", Word, Optional, ReadBehaviour),
            ("lowest", Number, Optional, ReadBehaviour),
            ("highest", Number, Optional, ReadBehaviour),
            ("stale_after_seconds", Whole, Needed, ReadBehaviour),
        ],
    ),
    (
        "fault_rule",
        Section::Control,
        KeyType::Name,
        [Control, Control],
        &[
            ("program_key", Text, Needed, Control),
            ("equipment", Id(&[EntityKind::Equipment]), Needed, Control),
        ],
    ),
    (
        "rule_input",
        Section::Control,
        KeyType::Name,
        [Control, Control],
        &[
            ("rule", KeyOf("fault_rule"), Needed, Control),
            ("input", Text, Needed, Control),
            ("point", Id(&[EntityKind::Point]), Needed, Control),
            ("device_fault", Word, Needed, Control),
            ("device_fault_reason", Text, Optional, Control),
            ("out_of_service", Word, Needed, Control),
        ],
    ),
    (
        "setting",
        Section::Settings,
        KeyType::Name,
        [Authority, Authority],
        &[("value", Text, Needed, Authority)],
    ),
];

#[test]
fn the_records_of_a_site_are_those_of_the_table() {
    let sections = [Section::Drivers, Section::Control, Section::Settings];
    let declared = RECORDS.iter().filter(|it| sections.contains(&it.section()));
    assert_eq!(declared.clone().count(), TABLE.len());
    for record in declared {
        let line = TABLE.iter().find(|(name, ..)| *name == record.name());
        let (name, section, key, classes, fields) = line.unwrap();
        assert_eq!(record.section(), *section, "{name}");
        assert_eq!(record.key(), *key, "{name}");
        let of = |change| record.class_of(change).unwrap();
        assert_eq!([of(Change::Added), of(Change::Removed)], *classes, "{name}");
        let edited = |it: &Field| (it.name, it.value, it.presence, of(Change::Edited(it.name)));
        let declared: Vec<_> = record.fields().iter().map(edited).collect();
        assert_eq!(declared, *fields, "{name}");
    }
    // What a person has to see on a new row too.
    let all = RECORDS
        .iter()
        .flat_map(|it| it.fields().iter().map(|field| (it.name(), field)));
    let counts = all.filter(|(_, field)| field.counts_on_a_new_row);
    let counts: Vec<_> = counts.map(|(record, field)| (record, field.name)).collect();
    assert_eq!(counts, [("point", "stated_unit")]);
}

/// A store whose head a node has published from this file, and who has changed the time zone in it.
fn published(folder: &Folder, text: &str) -> (SiteStore, Option<LastChange>) {
    let mut store = SiteStore::at(&folder.at("node.db"));
    let file = accepted(text);
    let wanted = Wanted::of(&file, store.head(&Section::ALL), None).unwrap();
    let planned = store.plan(&wanted.difference);
    store.publish(&planned, file.file());
    let zone_changed = store.last_change(&time_zone_row());
    (store, zone_changed)
}

/// Each edit is of one table of the file: the record, its fields that differ then, the table, and the keys with their new
/// values. A field stands alone but where the file has no other value without a second one.
#[test]
fn each_field_that_is_edited_is_one_row_of_the_plan_with_the_class_of_the_table() {
    let equipment = format!("{:?}", id::<kind::Equipment>(2).to_string());
    type Edit<'a> = (&'a str, &'a [&'a str], &'a str, &'a [(&'a str, &'a str)]);
    let edits: &[Edit<'_>] = &[
        (
            "network",
            &["broadcast"],
            "[network]",
            &[("broadcast", "\"192.0.2.127\"")],
        ),
        ("device", &["instance"], "[device]", &[("instance", "1002")]),
        (
            "device",
            &["address"],
            "[device]",
            &[("address", "\"192.0.2.20:47809\"")],
        ),
        ("point", &["name"], "# mode", &[("name", "\"Mode\"")]),
        (
            "point",
            &["object_type"],
            "# damper",
            &[("object_type", "\"analog-value\"")],
        ),
        (
            "point",
            &["object_instance"],
            "# mode",
            &[("object_instance", "0")],
        ),
        (
            "point",
            &["kind", "object_type"],
            "# note",
            &[("object_type", "\"binary-value\""), ("kind", "\"boolean\"")],
        ),
        (
            "point",
            &["scale", "unit"],
            "# damper",
            &[("unit", "\"DEG_C\"\nscale = \"absolute\"")],
        ),
        (
            "point",
            &["stated_unit", "unit"],
            "# temperature",
            &[
                ("scale", "\"absolute\"\nstated_unit = \"DEG_C\""),
                ("unit", ""),
            ],
        ),
        (
            "point",
            &["scale"],
            "# temperature",
            &[("scale", "\"difference\"")],
        ),
        (
            "point",
            &["lowest"],
            "# damper",
            &[("range", "[-0.5, 100.0]")],
        ),
        ("point", &["highest"], "# mode", &[("range", "[1, 5]")]),
        (
            "point",
            &["stale_after_seconds"],
            "# note",
            &[("stale_after_seconds", "63")],
        ),
        (
            "fault_rule",
            &["equipment"],
            "[rule]",
            &[("equipment", &equipment)],
        ),
        (
            "rule_input",
            &["device_fault", "device_fault_reason"],
            "# of command",
            &[("device_fault", "\"hold\""), ("device_fault_reason", "")],
        ),
        (
            "rule_input",
            &["device_fault_reason"],
            "# of command",
            &[("device_fault_reason", "\"An old board\"")],
        ),
        (
            "rule_input",
            &["out_of_service"],
            "# of command",
            &[("out_of_service", "\"pass\"")],
        ),
        (
            "setting",
            &["value"],
            "[site]",
            &[("time_zone", "\"America/Denver\"")],
        ),
    ];
    let folder = Folder::new();
    let (mut store, zone_changed) = published(&folder, &good());
    for (record, fields, table, keys) in edits {
        let text = keys.iter().fold(good(), |text, (key, value)| {
            let line = if value.is_empty() {
                String::new()
            } else {
                format!("{key} = {value}")
            };
            set_in(&text, table, key, &line)
        });
        rows(&text);
        let head = store.head(&Section::ALL);
        let wanted = Wanted::of(&accepted(&text), head, zone_changed).unwrap();
        let plan = store.plan(&wanted.difference).plan;
        assert!(plan.findings.is_empty(), "{plan}");
        let [row] = &plan.rows[..] else {
            panic!("{plan}");
        };
        let names: Vec<_> = row.fields().map(|it| it.name).collect();
        assert_eq!((&*row.row.record, &names[..]), (*record, *fields));
        let (.., of_the_table) = TABLE.iter().find(|it| it.0 == *record).unwrap();
        let classes = of_the_table.iter().filter(|it| fields.contains(&it.0));
        let classes: BTreeSet<_> = classes.map(|it| it.3.code()).collect();
        let found: BTreeSet<_> = row.classes.iter().map(ChangeClass::code).collect();
        assert_eq!(found, classes, "{keys:?}");
    }
    let is_edited = |record: &str, field: &str| {
        edits
            .iter()
            .any(|it| it.0 == record && it.1.contains(&field))
    };
    let all = TABLE
        .iter()
        .flat_map(|(record, .., fields)| fields.iter().map(move |it| (*record, it.0)));
    // By most of these a row is found or leads to another. This build has one property and one program of the rule, and
    // the file no third point that is on or off.
    let never = [
        ("device", "network"),
        ("point", "device"),
        ("point", "property"),
        ("fault_rule", "program_key"),
        ("rule_input", "rule"),
        ("rule_input", "input"),
        ("rule_input", "point"),
    ];
    assert!(
        all.filter(|(record, field)| !is_edited(record, field))
            .eq(never)
    );
}

#[test]
fn what_the_checks_need_beside_the_rows_is_shown_without_its_lines() {
    let [command, damper] = [1, 4].map(id::<kind::Point>);
    let shown = format!("{:?}", accepted(&good()).beside_the_rows());
    let expected = format!(
        "BesideTheRows {{ interface: 192.0.2.10, port: 47808, allow_list: [{command:?}, {damper:?}] }}"
    );
    assert_eq!(shown, expected);
}

/// The good file with the block that begins with `block`, up to the empty line, moved before the one with `before`.
fn moved(block: &str, before: &str) -> String {
    let text = good();
    let begin = text.find(block).unwrap();
    let end = begin + text[begin..].find("\n\n").unwrap() + 2;
    let rest = format!("{}{}", &text[..begin], &text[end..]);
    edit(&rest, before, &format!("{}{before}", &text[begin..end]))
}

#[test]
fn a_file_that_says_the_same_in_another_way_has_the_same_rows_and_changes_nothing() {
    let text = good();
    let status = "[[rule.inputs]] # of status\n";
    let defaults = format!("{status}device_fault = \"hold\"\nout_of_service = \"pass\"\n");
    let edits = [
        ("[device]", "# The unit on the roof\n[device]"),
        (
            "port = 47808\nbroadcast = \"192.0.2.255\"",
            "broadcast = \"192.0.2.255\"\nport = 47808",
        ),
        ("range = [-40, 85.5]", "range = [-40.0, 8.55e1]"),
        ("range = [0.0, 100.0]", "range = [-0.0, 1e2]"),
        ("192.0.2.20:47808", "192.0.2.20:047808"),
        ("instance = 1001", "instance = 0x3E9"),
        ("Nöte", "N\\u00f6te"),
        (status, &defaults),
        // It belongs to the box and not to the site.
        ("port = 47808\n", "port = 47809\n"),
    ];
    let edited = edits.map(|(old, new)| edit(&text, old, new));
    let points = moved("[[points]] # note", "[[points]] # command");
    let inputs = moved(
        "[[rule.inputs]] # of status",
        "[[rule.inputs]] # of command",
    );
    let folder = Folder::new();
    let (mut store, zone_changed) = published(&folder, &text);
    for same in edited.iter().chain([&points, &inputs]) {
        assert_eq!(rows(&text), rows(same), "{same}");
        let head = store.head(&Section::ALL);
        let wanted = Wanted::of(&accepted(same), head, zone_changed).unwrap();
        assert_eq!(wanted.difference.rows(), [], "{same}");
    }
}

/// A file that names no zone does not say that the site has none.
#[test]
fn a_zone_that_the_file_does_not_name_has_no_row() {
    let zone = time_zone_row();
    assert_eq!(rows(&set("[site]", "time_zone", "")).get(&zone), None);
    let named = set("[site]", "time_zone", "time_zone = \"Etc/UTC\"");
    assert_eq!(rows(&named)[&zone]["value"], "Etc/UTC");
}

#[test]
fn an_input_that_passes_a_fault_was_approved_by_whoever_published_its_row() {
    let status = "[[rule.inputs]] # of status";
    let passes = format!("{status}\ndevice_fault = \"pass\"\ndevice_fault_reason = \"Known\"");
    let file = accepted(&edit(&good(), status, &passes));
    let author = |row: &RowId| Author::NodeFile(Digest::of(row.to_string().as_bytes()));
    let rows = rows_of(file.site()).unwrap();
    let site = from_rows(&rows, file.beside_the_rows(), author).unwrap();
    for input in site.inputs() {
        let DeviceFault::Pass { approved_by, .. } = &input.device_fault else {
            panic!("{input:?}");
        };
        let row = format!("rule_input \"{RULE}/{}\"", input.input);
        assert_eq!(*approved_by, Author::NodeFile(Digest::of(row.as_bytes())));
    }
}
