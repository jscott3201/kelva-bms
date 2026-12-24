//! What a file says of the site, as rows, and the site that rows say.

use std::collections::BTreeSet;

use kelva_base::digest::Digest;
use kelva_base::id::kind;
use kelva_model::canonical;
use kelva_model::document::SectionDocument;
use kelva_model::record::ChangeClass::{
    Additive, Authority, BindingBasis, Control, Label, ReadBehaviour,
};
use kelva_model::record::{Change, ChangeClass, RECORDS};
use kelva_model::rows::{Fields, RowId, SiteRows};
use kelva_model::section::Section;
use kelva_node::configuration::{Configuration, Refused, Site, from_rows, rows_of};
use kelva_runtime::author::Author;
use kelva_runtime::binding::DeviceFault;
use serde_json::{Value, json};

use crate::fixture::{COMMAND, RULE, STATUS, accepted, edit, good, id, program_key, set};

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

/// The rows after a revision has held them: as the text of each section, read again. `None` when none can.
pub fn through_a_revision(rows: &SiteRows) -> Option<SiteRows> {
    let mut all = SiteRows::new();
    for section in Section::ALL {
        let document = as_json(rows, |it| it == section);
        let document = SectionDocument::new(section, &document).ok()?;
        all.append(&mut from_json(&canonical::read(document.text()).unwrap()));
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

/// What a file has to say to change one field and nothing else: the table, the key and the line.
type Edit = Option<(&'static str, &'static str, &'static str)>;

/// A record, the classes of a new one and of one that goes away, and each field with the class of an edit.
type Line = (
    &'static str,
    [ChangeClass; 2],
    &'static [(&'static str, ChangeClass, Edit)],
);

/// The table of the configuration note, "Sections of the site configuration".
///
/// `None` is for a field that no file changes alone: the ids and the name of the rule and its input are what other rows
/// are found by, this build has one property and one program of the rule, a kind goes with a type of object, a unit
/// brings a scale, and a pass a reason.
const TABLE: &[Line] = &[
    (
        "network",
        [Additive, BindingBasis],
        &[(
            "broadcast",
            ReadBehaviour,
            Some(("[network]", "broadcast", "broadcast = \"192.0.2.127\"")),
        )],
    ),
    (
        "device",
        [Additive, BindingBasis],
        &[
            ("network", BindingBasis, None),
            (
                "instance",
                BindingBasis,
                Some(("[device]", "instance", "instance = 1002")),
            ),
            (
                "address",
                ReadBehaviour,
                Some(("[device]", "address", "address = \"192.0.2.20:47809\"")),
            ),
        ],
    ),
    (
        "point",
        [Additive, BindingBasis],
        &[
            ("name", Label, Some(("# mode", "name", "name = \"Mode\""))),
            ("device", BindingBasis, None),
            (
                "object_type",
                BindingBasis,
                Some(("# damper", "object_type", "object_type = \"analog-value\"")),
            ),
            (
                "object_instance",
                BindingBasis,
                Some(("# mode", "object_instance", "object_instance = 0")),
            ),
            ("property", BindingBasis, None),
            ("kind", BindingBasis, None),
            ("unit", ReadBehaviour, None),
            (
                "scale",
                ReadBehaviour,
                Some(("# temperature", "scale", "scale = \"difference\"")),
            ),
            (
                "lowest",
                ReadBehaviour,
                Some(("# damper", "range", "range = [-0.5, 100.0]")),
            ),
            (
                "highest",
                ReadBehaviour,
                Some(("# mode", "range", "range = [1, 5]")),
            ),
            (
                "stale_after_seconds",
                ReadBehaviour,
                Some(("# note", "stale_after_seconds", "stale_after_seconds = 63")),
            ),
        ],
    ),
    (
        "fault_rule",
        [Control, Control],
        &[("program_key", Control, None), ("equipment", Control, None)],
    ),
    (
        "rule_input",
        [Control, Control],
        &[
            ("rule", Control, None),
            ("input", Control, None),
            ("point", Control, None),
            ("device_fault", Control, None),
            (
                "device_fault_reason",
                Control,
                Some((
                    "# of command",
                    "device_fault_reason",
                    "device_fault_reason = \"It is an old board\"",
                )),
            ),
            (
                "out_of_service",
                Control,
                Some((
                    "# of command",
                    "out_of_service",
                    "out_of_service = \"pass\"",
                )),
            ),
        ],
    ),
    (
        "setting",
        [Authority, Authority],
        &[(
            "value",
            Authority,
            Some(("[site]", "time_zone", "time_zone = \"America/Denver\"")),
        )],
    ),
];

/// Every row that is not the same here and there, with the names of the fields that differ.
fn changed(before: &SiteRows, after: &SiteRows) -> Vec<(RowId, Vec<String>)> {
    let rows: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let nothing = Fields::new();
    let of = |rows: &SiteRows, row| rows.get(row).unwrap_or(&nothing).clone();
    let changes = rows.into_iter().map(|row| {
        let (before, after) = (of(before, row), of(after, row));
        let names: BTreeSet<_> = before.keys().chain(after.keys()).cloned().collect();
        let names = names.into_iter();
        let names = names.filter(|name| before.get(name) != after.get(name));
        (row.clone(), names.collect())
    });
    changes
        .filter(|(_, names): &(_, Vec<_>)| !names.is_empty())
        .collect()
}

#[test]
fn each_field_that_is_edited_changes_one_row_with_the_class_of_the_table() {
    let sections = [Section::Drivers, Section::Control, Section::Settings];
    let declared = RECORDS.iter().filter(|it| sections.contains(&it.section()));
    let fields = |record: &str| {
        let line = TABLE.iter().find(|(name, ..)| *name == record);
        line.unwrap_or_else(|| panic!("{record} has no line in the table"))
    };
    let before = rows(&good());
    assert_eq!(declared.clone().count(), TABLE.len());
    for record in declared {
        let (name, [added, removed], fields) = fields(record.name());
        assert_eq!(record.class_of(Change::Added), Ok(*added), "{name}");
        assert_eq!(record.class_of(Change::Removed), Ok(*removed), "{name}");
        let names = record.fields().iter().map(|field| field.name);
        assert!(names.eq(fields.iter().map(|it| it.0)), "{name}");
        for (field, class, line) in *fields {
            let edited = record.class_of(Change::Edited(field));
            assert_eq!(edited, Ok(*class), "{name}.{field}");
            let Some((table, key, line)) = line else {
                continue;
            };
            let changed = changed(&before, &rows(&set(table, key, line)));
            let [(row, names)] = &changed[..] else {
                panic!("{name}.{field}: {changed:?}");
            };
            assert_eq!(
                (&*row.record, &names[..]),
                (*name, &[(*field).to_owned()][..])
            );
        }
    }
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
fn a_file_that_says_the_same_in_another_way_has_the_same_rows() {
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
    for same in edited.iter().chain([&points, &inputs]) {
        assert_eq!(changed(&rows(&text), &rows(same)), [], "{same}");
    }
}

/// A file that names no zone does not say that the site has none.
#[test]
fn a_zone_that_the_file_does_not_name_has_no_row() {
    let [record, key] = ["setting", "site.time_zone"].map(str::to_owned);
    let zone = RowId { record, key };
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
