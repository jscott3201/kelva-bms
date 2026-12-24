//! What is a finding, and in which row.

use kelva_base::id::{EntityKind, kind};
use serde_json::{Value, json};

use super::*;
use crate::draft::tests::{fields, text_id};
use crate::record::{ALLOW_LIST_ENTRY, POINT, RECORDS};
use crate::tests::declared;
use crate::value::LONGEST_TEXT;

/// The rows of a section.
fn section(rows: Value) -> Records {
    let records = fields(rows).into_iter();
    let records = records.map(|(name, rows)| {
        let rows = fields(rows).into_iter();
        (name, rows.map(|(key, row)| (key, fields(row))).collect())
    });
    records.collect()
}

/// The rows of the `access` section, of which a draft changes the grants.
fn access(rows: Value) -> BTreeMap<Section, Records> {
    [(Section::Access, section(rows))].into()
}

/// The field, or `-` for the row, and the code of everything that is wrong, the grants' first.
fn found(rows: Value) -> Vec<String> {
    let findings = check(RECORDS, &access(rows), &|record, _| record == "grant");
    assert_eq!(findings.more(), 0);
    let findings = findings.first().iter().map(|it| {
        assert_eq!(it.is_drafted, it.place.row.record == "grant");
        let field = it.place.field.as_deref().unwrap_or("-");
        format!("{field} {}", it.problem.code())
    });
    findings.collect()
}

/// A grant of the role `operator` with nothing wrong, after `alter` has changed it.
fn grant(alter: impl FnOnce(&mut Fields)) -> Value {
    let mut row = fields(json!({
        "principal": text_id::<kind::Person>(1),
        "role": "operator",
        "scope": text_id::<kind::Site>(1),
        "given_by": text_id::<kind::Person>(2),
    }));
    alter(&mut row);
    let grants = json!({ text_id::<kind::Grant>(1): row });
    json!({ "grant": grants, "role": { "operator": { "rights": ["read"] } } })
}

#[test]
fn a_grant_needs_a_principal_a_scope_who_gave_it_and_a_role_or_a_right() {
    assert_eq!(found(grant(|_| ())), [""; 0]);
    let right = |row: &mut Fields| {
        row.remove("role");
        row.insert("right".to_owned(), json!("read"));
    };
    assert_eq!(found(grant(right)), [""; 0]);
    for needed in ["principal", "scope", "given_by"] {
        let missing = [format!("{needed} missing")];
        assert_eq!(found(grant(|row| drop(row.remove(needed)))), missing);
        // A `null` says no more than nothing.
        let null = |row: &mut Fields| drop(row.insert(needed.to_owned(), Value::Null));
        assert_eq!(found(grant(null)), missing);
    }
    let set = |field: &'static str, value: Value| {
        found(grant(|row| drop(row.insert(field.to_owned(), value))))
    };
    assert_eq!(set("right", json!("read")), ["- role_and_right"]);
    let null = set("role", Value::Null);
    assert_eq!(null, ["role wrong_type", "- no_role_or_right"]);
    assert_eq!(
        found(grant(|row| drop(row.remove("role")))),
        ["- no_role_or_right"]
    );
    assert_eq!(
        set("scope", json!("Air_Handling_Unit")),
        ["scope scope_not_known_yet"]
    );
    assert_eq!(
        set("scope", json!(text_id::<kind::Point>(1))),
        ["scope wrong_kind"]
    );
    assert_eq!(
        set("principal", json!("somebody")),
        ["principal wrong_type"]
    );
    assert_eq!(set("role", json!("engineer")), ["role leads_nowhere"]);
    assert_eq!(set("colour", json!("red")), ["colour no_such_field"]);
}

/// Who may hold access, who may give it and for what is the first thing that a wrong type would let through.
#[test]
fn a_grant_takes_ids_of_the_kinds_that_belong_there_and_of_no_other() {
    let person = text_id::<kind::Person>(3);
    let (_, rest) = person.split_once('_').unwrap();
    for (field, expected) in [
        (
            "principal",
            [
                EntityKind::Person,
                EntityKind::Agent,
                EntityKind::Application,
                EntityKind::Service,
            ]
            .as_slice(),
        ),
        ("given_by", &[EntityKind::Person, EntityKind::Service]),
        (
            "scope",
            &[
                EntityKind::Site,
                EntityKind::Building,
                EntityKind::Space,
                EntityKind::Equipment,
            ],
        ),
    ] {
        let mut taken = Vec::new();
        for kind in EntityKind::ALL {
            let id = json!(format!("{}_{rest}", kind.prefix()));
            let found = found(grant(|row| drop(row.insert(field.to_owned(), id))));
            if found.is_empty() {
                taken.push(*kind);
            } else {
                assert_eq!(found, [format!("{field} wrong_kind")], "{kind:?}");
            }
        }
        let mut expected = expected.to_vec();
        expected.sort_unstable();
        taken.sort_unstable();
        assert_eq!(taken, expected, "{field}");
    }
}

#[test]
fn a_grant_takes_only_a_word_as_right_and_ceiling_and_only_a_time_as_its_end() {
    let set = |field: &'static str, value: Value| {
        found(grant(|row| {
            if field == "right" {
                row.remove("role");
            }
            row.insert(field.to_owned(), value);
        }))
    };
    for (field, right, wrong) in [
        ("right", json!("end_access"), json!("End access")),
        ("level_ceiling", json!("operator"), json!("Operator level")),
        (
            "ends_utc_us",
            json!(1_766_400_000_000_000_u64),
            json!("tomorrow"),
        ),
    ] {
        assert_eq!(set(field, right), [""; 0]);
        assert_eq!(set(field, wrong), [format!("{field} wrong_type")]);
    }
}

#[test]
fn a_grant_that_is_found_by_the_id_of_something_else_is_a_finding() {
    let mut rows = grant(|_| ());
    let row = rows["grant"][text_id::<kind::Grant>(1)].take();
    for (key, code) in [
        (text_id::<kind::Person>(1), "- wrong_kind"),
        ("Night shift".to_owned(), "- wrong_type"),
    ] {
        rows["grant"] = json!({ key: row });
        assert_eq!(found(rows.clone()), [code]);
    }
}

#[test]
fn a_role_needs_its_rights_and_an_allow_list_entry_is_of_a_point() {
    let role = |row: Value| found(json!({ "role": { "operator": row } }));
    assert_eq!(role(json!({ "rights": [] })), [""; 0]);
    assert_eq!(role(json!({})), ["rights missing"]);
    assert_eq!(role(json!({ "rights": null })), ["rights missing"]);
    for (key, expected) in [
        (text_id::<kind::Point>(1), "leads_nowhere"),
        (text_id::<kind::Device>(1), "wrong_kind"),
        (String::new(), "wrong_type"),
    ] {
        let rows = json!({ "allow_list_entry": { key: {} } });
        let mut sections = access(rows);
        let entries = sections.remove(&Section::Access).unwrap();
        let findings = check(RECORDS, &[(Section::Command, entries)].into(), &|_, _| true);
        let codes = findings.first().iter().map(|it| it.problem.code());
        assert!(codes.eq([expected]), "{findings}");
    }
}

/// It has the right name and the right key, and stands where nobody looks for it.
#[test]
fn a_role_in_another_section_is_none() {
    let mut sections = access(grant(|_| ()));
    let rows = sections.get_mut(&Section::Access).unwrap();
    let role = rows.remove("role").unwrap();
    sections.insert(Section::Model, [("role".to_owned(), role)].into());
    let findings = check(RECORDS, &sections, &|record, _| record == "grant");
    let says = findings.first().iter().map(ToString::to_string);
    let grant = text_id::<kind::Grant>(1);
    let expected = [
        format!("grant \"{grant}\", role: what it names is not there (leads_nowhere)"),
        "role \"operator\": there is no such record (no_such_record), in a row of the head that the draft does not change"
            .to_owned(),
    ];
    assert_eq!(says.collect::<Vec<_>>(), expected);
}

/// Those of the draft come first, however many there are in the other rows.
#[test]
fn a_hundred_findings_are_listed_and_the_others_counted() {
    let roles = (0..250).map(|at| (format!("role {at:03}"), json!({})));
    let mut rows = grant(|row| drop(row.remove("scope")));
    rows["role"] = Value::Object(roles.collect());
    let findings = check(RECORDS, &access(rows), &|record, _| record == "grant");
    assert_eq!((findings.first().len(), findings.more()), (100, 152));
    let drafted = findings.first().iter().map(|it| it.is_drafted);
    assert!(drafted.eq((0..100).map(|at| at < 2)));
    assert!(findings.to_string().ends_with("\n  and 152 more\n"));
}

/// A site with a controller, a point of it and what that point means. The equipment is in no revision yet.
struct Building {
    device: String,
    point: String,
    equipment: String,
}

impl Building {
    fn new() -> Self {
        Self {
            device: text_id::<kind::Device>(1),
            point: text_id::<kind::Point>(1),
            equipment: text_id::<kind::Equipment>(1),
        }
    }

    /// What is wrong after `alter` has changed the rows of `drivers`.
    fn found(&self, alter: impl FnOnce(&mut Records)) -> Vec<String> {
        let mut drivers = section(json!({
            "device": { &self.device: { "name": "Controller" } },
            "point": { &self.point: { "name": "Fan", "device": self.device, "poll_class": "fast" } },
        }));
        alter(&mut drivers);
        let model = json!({ "point_meaning": { &self.point: { "owner": self.equipment } } });
        let sections = [
            (Section::Drivers, drivers),
            (Section::Model, section(model)),
        ];
        let findings = check(declared::RECORDS, &sections.into(), &|_, _| true);
        let findings = findings.first().iter();
        let findings = findings.map(|it| {
            let field = it.place.field.as_deref().unwrap_or("-");
            format!("{} {field} {}", it.place.row.record, it.problem.code())
        });
        findings.collect()
    }
}

#[test]
fn whatever_leads_to_a_row_that_is_gone_is_a_finding() {
    let it = Building::new();
    assert_eq!(it.found(|_| ()), [""; 0]);
    let gone = |record: &'static str| it.found(|rows| drop(rows.remove(record)));
    assert_eq!(gone("device"), ["point device leads_nowhere"]);
    assert_eq!(gone("point"), ["point_meaning - leads_nowhere"]);
    // There are others, and this one is not among them.
    let another = it.found(|rows| {
        let device = json!({ text_id::<kind::Device>(2): { "name": "Another" } });
        rows.extend(section(json!({ "device": device })));
    });
    assert_eq!(another, ["point device leads_nowhere"]);
}

#[test]
fn a_field_that_is_changed_directly_is_in_no_revision_and_no_revision_misses_it() {
    let it = Building::new();
    let held = it.found(|rows| {
        let point = rows.get_mut("point").unwrap().get_mut(&it.point).unwrap();
        point.insert("held_value".to_owned(), json!("on"));
    });
    assert_eq!(held, ["point held_value no_such_field"]);
}

#[test]
fn what_nobody_can_check_yet_is_named_and_what_is_wrong_is_not() {
    let it = Building::new();
    let places = |record: &Record, key: &str, row: Value| -> Vec<_> {
        let row = fields(row);
        let places = not_checked(declared::RECORDS, record, key, &row);
        places.map(|it| it.field).collect()
    };
    let field = |name: &str| Some(name.to_owned());
    let row = json!({ "name": "Fan", "device": it.device, "poll_class": "fast" });
    let point = places(&declared::POINT, &it.point, row);
    assert_eq!(point, [field("poll_class")]);
    let row = json!({ "owner": it.equipment, "source": "a person" });
    assert_eq!(places(&declared::MEANING, &it.point, row), [field("owner")]);
    let wrong = json!({ "device": it.equipment, "poll_class": "Fast", "colour": "red" });
    assert_eq!(places(&declared::POINT, "pt_1", wrong), []);
    // A grant is of somebody, for a part of the site, and neither has a record here.
    let row = &grant(|_| ())["grant"][text_id::<kind::Grant>(1)];
    let grant = places(&GRANT, &text_id::<kind::Grant>(1), row.clone());
    assert_eq!(grant, ["given_by", "principal", "scope"].map(field));
}

#[test]
fn each_problem_has_words_and_a_code_of_its_own() {
    let row = RowId {
        record: "grant".to_owned(),
        key: "gt_1".to_owned(),
    };
    let say = |problem| {
        let place = Place {
            row: row.clone(),
            field: Some("role".to_owned()),
        };
        let is_drafted = true;
        let finding = RowFinding {
            place,
            problem,
            is_drafted,
        };
        finding.to_string()
    };
    for (problem, words) in [
        (
            Problem::NoSuchRecord,
            "there is no such record (no_such_record)",
        ),
        (
            Problem::NoSuchField,
            "a revision has no such field (no_such_field)",
        ),
        (Problem::Missing, "it has to be there and is not (missing)"),
        (Problem::WrongType, "this is no value for it (wrong_type)"),
        (
            Problem::WrongKind,
            "this is the id of another kind of thing (wrong_kind)",
        ),
        (
            Problem::ScopeNotKnown,
            "a class of equipment, or a role within one, is not known yet as a scope (scope_not_known_yet)",
        ),
        (
            Problem::LeadsNowhere,
            "what it names is not there (leads_nowhere)",
        ),
        (
            Problem::RoleAndRight,
            "it names a role and a right, and gives only one of them (role_and_right)",
        ),
        (
            Problem::NoRoleOrRight,
            "it names neither a role nor a right (no_role_or_right)",
        ),
        (
            Problem::KeyNotOfItsFields,
            "it has to be found by its rule, a slash and its input (key_not_of_its_fields)",
        ),
    ] {
        assert_eq!(say(problem), format!("grant \"gt_1\", role: {words}"));
    }
}

/// What a finding names is the text of somebody else. It must not read as a finding of its own, turn round the line or
/// hide in it.
#[test]
fn a_name_in_a_finding_is_never_taken_for_a_part_of_the_sentence() {
    let role = json!({ "rights": [], "col\u{ad}our": 1 });
    let rows = json!({
        "role": { "guest": role, "is right\", rights: it is right": { "rights": 1 } },
        "ro\u{202e}le": { "a\nb\u{3164}": {} },
    });
    let findings = check(RECORDS, &access(rows), &|_, _| true);
    let expected = [
        r#"  role "guest", "col\u{ad}our": a revision has no such field (no_such_field)"#,
        r#"  role "is right\", rights: it is right", rights: this is no value for it (wrong_type)"#,
        r#"  "ro\u{202e}le" "a\nb\u{3164}": there is no such record (no_such_record)"#,
    ];
    assert_eq!(findings.to_string().lines().collect::<Vec<_>>(), expected);
}

/// Nobody has touched the grant. It is wrong because of what the draft has done to the roles.
#[test]
fn a_rule_looks_at_the_rows_that_the_draft_leaves_alone_as_well() {
    let grants = |row: Value| {
        let grants = json!({ text_id::<kind::Grant>(1): row });
        json!({ "grant": grants, "role": { "engineer": { "rights": [] } } })
    };
    let row = grant(|_| ())["grant"][text_id::<kind::Grant>(1)].clone();
    let mut both = row.clone();
    both["role"] = json!("engineer");
    both["right"] = json!("read");
    for (row, field, problem) in [
        (row, Some("role"), Problem::LeadsNowhere),
        (both, None, Problem::RoleAndRight),
    ] {
        let findings = check(RECORDS, &access(grants(row)), &|record, _| record == "role");
        let place = place(("grant", &text_id::<kind::Grant>(1), field));
        let is_drafted = false;
        let expected = RowFinding {
            place,
            problem,
            is_drafted,
        };
        assert_eq!(findings.first(), [expected]);
    }
}

/// Whoever mends one of them is not to be told of the next one only then.
#[test]
fn a_row_and_a_rule_go_on_after_their_first_finding() {
    let mut rows = grant(|row| {
        row.remove("principal");
        row.insert("scope".to_owned(), json!("Air_Handling_Unit"));
        row.insert("right".to_owned(), json!("read"));
        row.insert("colour".to_owned(), json!("red"));
        row.insert("role".to_owned(), json!("engineer"));
    });
    let row = rows["grant"][text_id::<kind::Grant>(1)].take();
    rows["grant"] = json!({ "Night shift": row, "Weekend": {} });
    let expected = [
        "- wrong_type",
        "principal missing",
        "colour no_such_field",
        "scope scope_not_known_yet",
        "- wrong_type",
        "principal missing",
        "scope missing",
        "given_by missing",
        "- role_and_right",
        "- no_role_or_right",
        "role leads_nowhere",
    ];
    assert_eq!(found(rows), expected);
    // Two that lead nowhere, in two sections.
    let gone = Building::new().found(|rows| {
        let points = rows.remove("point").unwrap();
        let points = points.into_values().next().unwrap();
        rows.clear();
        let another = [(text_id::<kind::Point>(2), points)];
        rows.insert("point".to_owned(), another.into());
    });
    let expected = [
        "point_meaning - leads_nowhere",
        "point device leads_nowhere",
    ];
    assert_eq!(gone, expected);
}

/// The rows of a site with one device, one point and a rule that reads it, after `alter` has changed them.
fn site(alter: impl FnOnce(&mut Value)) -> SiteRows {
    let [network, device, point, equipment] = [
        text_id::<kind::Network>(1),
        text_id::<kind::Device>(1),
        text_id::<kind::Point>(1),
        text_id::<kind::Equipment>(1),
    ];
    let mut rows = json!({
        "allow_list_entry": { &point: {} },
        "network": { &network: { "broadcast": "192.0.2.255" } },
        "device": { &device: { "network": network, "instance": 7, "address": "192.0.2.20:47808" } },
        "point": { &point: {
            "name": "Fan", "device": device, "object_type": "analog-value", "object_instance": 1,
            "property": "present-value", "kind": "number", "unit": "DEG_C", "stale_after_seconds": 14,
        } },
        "fault_rule": { "FAN-1": { "program_key": "00ff", "equipment": equipment } },
        "rule_input": { "FAN-1/Status": {
            "rule": "FAN-1", "input": "Status", "point": point,
            "device_fault": "hold", "out_of_service": "pass",
        } },
    });
    alter(&mut rows);
    let records = section(rows).into_iter();
    let rows = records.flat_map(|(record, rows)| {
        let id = move |key| RowId {
            record: record.clone(),
            key,
        };
        rows.into_iter().map(move |(key, row)| (id(key), row))
    });
    rows.collect()
}

/// With the records of the node, each in its own section.
#[test]
fn the_rows_of_a_site_lead_to_each_other_or_one_of_them_is_named() {
    let found = |rows: &SiteRows| -> Vec<_> {
        let findings = of_rows(rows);
        let findings = findings.first().iter().map(|it| {
            let field = it.place.field.as_deref().unwrap_or("-");
            format!("{} {field} {}", it.place.row.record, it.problem.code())
        });
        findings.collect()
    };
    assert_eq!(found(&site(|_| ())), [""; 0]);
    for (gone, expected) in [
        ("network", &["device network leads_nowhere"][..]),
        ("device", &["point device leads_nowhere"]),
        (
            "point",
            &[
                "allow_list_entry - leads_nowhere",
                "rule_input point leads_nowhere",
            ],
        ),
        ("fault_rule", &["rule_input rule leads_nowhere"]),
        ("rule_input", &[]),
    ] {
        let rows = site(|rows| drop(rows.as_object_mut().unwrap().remove(gone)));
        assert_eq!(found(&rows), expected, "without the {gone}");
    }
    for key in [
        "FAN-1/status",
        "FAN-1/Status/2",
        "FAN-1Status",
        "Status",
        // Of another rule.
        "FAN-2/Status",
    ] {
        let rows = site(|rows| {
            let row = rows["rule_input"]["FAN-1/Status"].take();
            rows["rule_input"] = json!({ key: row });
        });
        assert_eq!(found(&rows), ["rule_input - key_not_of_its_fields"]);
    }
    let rows = site(|rows| rows["pump"] = json!({ "P-1": {} }));
    assert_eq!(found(&rows), ["pump - no_such_record"]);
    // There is no head and no draft here, so no finding speaks of one.
    let words = of_rows(&rows).first()[0].to_string();
    let expected = "pump \"P-1\": there is no such record (no_such_record)";
    assert_eq!(words, expected);
}

/// A unit and a type of object are names of other registers, and an id of a kind that has a record is looked up.
#[test]
fn what_nobody_can_check_of_a_point_is_its_names() {
    let (rows, point) = (site(|_| ()), text_id::<kind::Point>(1));
    let places = |record: &Record| -> Vec<_> {
        let row = RowId {
            record: record.name.to_owned(),
            key: point.clone(),
        };
        let places = not_checked(RECORDS, record, &point, &rows[&row]);
        places.map(|it| it.field.unwrap_or_default()).collect()
    };
    assert_eq!(places(&ALLOW_LIST_ENTRY), [""; 0]);
    assert_eq!(places(&POINT), ["kind", "object_type", "property", "unit"]);
}

/// Most of the rows of a site can have the same thing wrong with them.
#[test]
fn nothing_is_made_of_a_finding_that_is_only_counted() {
    let (mut listed, mut made) = (Listed::default(), 0);
    for _ in 0..250 {
        listed.add(|| made += 1);
    }
    assert_eq!((listed.first().len(), listed.more(), made), (100, 150, 100));
}

/// One row with as many fields as fit beside a key that takes half of the section. To copy the key for each of them took
/// half a minute.
#[test]
fn a_row_with_a_long_key_and_many_fields_has_short_findings() {
    let bytes = 3_500_001;
    // The place to cut is in the middle of a character.
    let key = format!("k{}", "\u{e4}".repeat(bytes / 2));
    let long = "f".repeat(LONGEST_TEXT + 1);
    let mut row: Fields = (0..440_000)
        .map(|at| (format!("f{at}"), json!(0)))
        .collect();
    row.insert(long.clone(), json!(0));
    let count = row.len();
    let rows = [("role".to_owned(), [(key, row)].into())].into();
    let is_drafted = |record: &str, asked: &str| record == "role" && asked.len() == bytes;
    let findings = check(RECORDS, &[(Section::Access, rows)].into(), &is_drafted);
    // Beside the fields, the key is too long and the rights are missing.
    let all = findings.first().len() + findings.more();
    assert_eq!(all, count + 2);
    let start = format!("k{}", "\u{e4}".repeat((LONGEST_TEXT - 1) / 2));
    for finding in findings.first() {
        let shown = format!("{start}... ({bytes} bytes)");
        assert_eq!(finding.place.row.key, shown);
        assert!(finding.is_drafted);
    }
    let row = [(long.clone(), json!(0))].into_iter().collect();
    let guest = |row: Fields| [("guest".to_owned(), row)].into();
    let rows = [
        ("role".to_owned(), guest(row)),
        (long.clone(), guest(Fields::new())),
    ];
    let findings = check(
        RECORDS,
        &[(Section::Access, rows.into())].into(),
        &|_, _| true,
    );
    let cut = format!("{}... (257 bytes)", &long[1..]);
    let places = findings.first().iter().map(|it| it.place.clone());
    let expected = [
        (&*cut, None),
        ("role", Some("rights")),
        ("role", Some(&*cut)),
    ];
    let expected = expected.map(|(record, field)| Place {
        row: RowId {
            record: record.to_owned(),
            key: "guest".to_owned(),
        },
        field: field.map(str::to_owned),
    });
    assert_eq!(places.collect::<Vec<_>>(), expected);
}
