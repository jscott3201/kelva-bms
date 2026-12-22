//! What is a finding, and in which row.

use kelva_base::id::kind;
use serde_json::{Value, json};

use super::*;
use crate::draft::tests::{fields, text_id};
use crate::record::RECORDS;
use crate::tests::declared;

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
    let findings = check(RECORDS, &access(rows), &|row| row.record == "grant");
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

/// Who may hold access and who may give it is what a wrong type would let through first.
#[test]
fn each_field_of_a_grant_takes_only_what_belongs_there() {
    let (person, agent) = (text_id::<kind::Person>(3), text_id::<kind::Agent>(3));
    let (application, service) = (text_id::<kind::Application>(3), text_id::<kind::Service>(3));
    let (point, equipment) = (text_id::<kind::Point>(3), text_id::<kind::Equipment>(3));
    for (field, right, wrong) in [
        (
            "principal",
            vec![
                json!(person),
                json!(agent),
                json!(application),
                json!(service),
            ],
            vec![(json!(point), "wrong_kind"), (json!("Ada"), "wrong_type")],
        ),
        (
            "given_by",
            vec![json!(person), json!(service)],
            vec![
                (json!(agent), "wrong_kind"),
                (json!(application), "wrong_kind"),
            ],
        ),
        (
            "scope",
            vec![json!(equipment)],
            vec![(json!(person), "wrong_kind")],
        ),
        (
            "level_ceiling",
            vec![json!("operator")],
            vec![
                (json!("Operator level"), "wrong_type"),
                (json!(8), "wrong_type"),
            ],
        ),
        (
            "ends_utc_us",
            vec![json!(1_766_400_000_000_000_u64)],
            vec![(json!("tomorrow"), "wrong_type"), (json!(-1), "wrong_type")],
        ),
    ] {
        let set = |value| found(grant(|row| drop(row.insert(field.to_owned(), value))));
        for value in right {
            assert_eq!(set(value.clone()), [""; 0], "{field}: {value}");
        }
        for (value, code) in wrong {
            assert_eq!(set(value.clone()), [format!("{field} {code}")], "{value}");
        }
    }
    let of_a_right = |right: Value| {
        found(grant(|row| {
            row.remove("role");
            row.insert("right".to_owned(), right);
        }))
    };
    assert_eq!(of_a_right(json!("end_access")), [""; 0]);
    assert_eq!(of_a_right(json!("End access")), ["right wrong_type"]);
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
        (text_id::<kind::Point>(1), None),
        (text_id::<kind::Device>(1), Some("wrong_kind")),
        (String::new(), Some("wrong_type")),
    ] {
        let rows = json!({ "allow_list_entry": { key: {} } });
        let mut sections = access(rows);
        let entries = sections.remove(&Section::Access).unwrap();
        let findings = check(RECORDS, &[(Section::Command, entries)].into(), &|_| true);
        let codes = findings.first().iter().map(|it| it.problem.code());
        assert!(codes.eq(expected), "{findings}");
    }
}

/// It has the right name and the right key, and stands where nobody looks for it.
#[test]
fn a_role_in_another_section_is_none() {
    let mut sections = access(grant(|_| ()));
    let rows = sections.get_mut(&Section::Access).unwrap();
    let role = rows.remove("role").unwrap();
    sections.insert(Section::Model, [("role".to_owned(), role)].into());
    let findings = check(RECORDS, &sections, &|row| row.record == "grant");
    let says = findings.first().iter().map(ToString::to_string);
    let grant = text_id::<kind::Grant>(1);
    let expected = [
        format!("grant {grant}, role: what it names is not there (leads_nowhere)"),
        "role operator: there is no such record (no_such_record), in a row of the head that the draft does not change"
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
    let findings = check(RECORDS, &access(rows), &|row| row.record == "grant");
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
        let findings = check(declared::RECORDS, &sections.into(), &|_| true);
        let findings = findings.first().iter();
        let findings = findings.map(|it| {
            let field = it.place.field.as_deref().unwrap_or("-");
            format!("{} {field} {}", it.place.row.record, it.problem.code())
        });
        findings.collect()
    }
}

/// Also when the row that names it is one that nobody has touched.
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
        let finding = Finding {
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
    ] {
        assert_eq!(say(problem), format!("grant gt_1, role: {words}"));
    }
}

/// What a finding names is the text of somebody else. It must not turn round the line that says what is wrong with it.
#[test]
fn a_character_that_would_change_the_line_is_spelled_out() {
    let role = json!({ "rights": [], "col\u{202e}our": 1 });
    let rows = json!({ "ro\u{202e}le": { "a\nb": {} }, "role": { "guest": role } });
    let findings = check(RECORDS, &access(rows), &|_| true);
    let expected = "  role guest, col\\u{202e}our: a revision has no such field (no_such_field)\n  \
                    ro\\u{202e}le a\\u{a}b: there is no such record (no_such_record)\n";
    assert_eq!(findings.to_string(), expected);
}
