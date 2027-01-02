//! Who may change a field, and what a change of it counts as.

use std::collections::BTreeSet;

use super::*;
use crate::tests::declared::POINT;

/// Every change that there can be to one of these.
fn changes(record: &Record) -> Vec<Change<'static>> {
    let edits = record.fields.iter().map(|field| Change::Edited(field.name));
    [Change::Added, Change::Removed]
        .into_iter()
        .chain(edits)
        .collect()
}

/// Amendment 1 of the configuration and identity note: only a person publishes one of these.
#[test]
fn every_change_to_a_grant_a_role_or_an_allow_list_entry_is_authority() {
    for name in ["grant", "role", "allow_list_entry"] {
        let record = RECORDS.iter().find(|record| record.name == name).unwrap();
        for change in changes(record) {
            let class = record.class_of(change);
            assert_eq!(class, Ok(ChangeClass::Authority), "{name}: {change:?}");
        }
    }
    assert_eq!(
        GRANT.class_of(Change::Edited("scope")),
        Ok(ChangeClass::Authority)
    );
}

/// So that the next record of these sections does not come in as something that an agent may publish.
#[test]
fn nothing_that_says_who_may_do_what_is_a_label_or_an_addition() {
    let sections = [Section::Access, Section::Command];
    for record in RECORDS.iter().filter(|it| sections.contains(&it.section)) {
        for change in changes(record) {
            let class = record.class_of(change).unwrap();
            let is_right = matches!(class, ChangeClass::Authority | ChangeClass::Reachability);
            assert!(is_right, "{}: {change:?} is {class:?}", record.name);
        }
    }
}

#[test]
fn only_an_operated_field_is_given_to_whoever_changes_it_directly() {
    let field = POINT.operated("held_value").unwrap();
    assert_eq!((field.record(), field.name()), ("point", "held_value"));
    for configured in ["name", "poll_class", "enabled"] {
        let refused = POINT.operated(configured).unwrap_err();
        let (record, field) = ("point", configured);
        assert_eq!(refused, FieldRefused::Configured { record, field });
        assert!(refused.to_string().contains("published site revision"));
    }
    for record in RECORDS {
        for field in record.fields {
            assert!(record.operated(field.name).is_err(), "{}", field.name);
        }
    }
}

#[test]
fn an_edit_of_an_operated_field_is_no_change_to_a_revision() {
    let (record, field) = ("point", "held_value");
    let refused = POINT.class_of(Change::Edited(field));
    assert_eq!(refused, Err(FieldRefused::Operated { record, field }));
    let class = POINT.class_of(Change::Edited("poll_class"));
    assert_eq!(class, Ok(ChangeClass::ReadBehaviour));
}

#[test]
fn a_field_that_nobody_declared_is_refused_and_shown_without_what_it_hides() {
    let hostile = format!("na\u{202e}me\n{}", "x".repeat(10_000));
    for refused in [
        POINT.operated(&hostile).unwrap_err(),
        POINT.class_of(Change::Edited(&hostile)).unwrap_err(),
    ] {
        let FieldRefused::NotDeclared { record, field } = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(record, "point");
        assert!(field.starts_with("na\\u{202e}me\\nxxx"), "{field}");
        assert!(field.len() < 200);
    }
    // Another spelling is another field.
    assert!(POINT.operated("Held_Value").is_err());
}

#[test]
fn a_name_is_declared_once() {
    let names: BTreeSet<_> = RECORDS.iter().map(|record| record.name).collect();
    assert_eq!(names.len(), RECORDS.len());
    for record in RECORDS {
        let fields: BTreeSet<_> = record.fields.iter().map(|field| field.name).collect();
        assert_eq!(fields.len(), record.fields.len(), "{}", record.name);
    }
}

/// It goes by the field being there, and every field of a record can say it, each with the class that it has.
#[test]
fn a_new_row_has_the_class_of_each_field_that_counts_there_whatever_stands_in_it() {
    const fn counting(name: &'static str, class: ChangeClass) -> Field {
        Field {
            counts_on_a_new_row: true,
            ..configured(name, ValueType::Text, Presence::Optional, class)
        }
    }
    const WITH_TWO: Record = Record {
        fields: &[
            counting("stated", ChangeClass::ReadBehaviour),
            counting("reason", ChangeClass::Authority),
        ],
        ..super::POINT
    };
    let of = |record: &Record, before: Option<&serde_json::Value>, after: serde_json::Value| {
        let before = before.and_then(serde_json::Value::as_object);
        let classes = Classes::of(Some(record), before, after.as_object());
        format!("{classes:?}")
    };
    let point = &super::POINT;
    let both = r#"{"additive", "read_behaviour"}"#;
    for stated in [
        "DEG_C".into(),
        "none".into(),
        "".into(),
        62.into(),
        serde_json::Value::Null,
    ] {
        let row = serde_json::json!({ "name": "Supply air", "stated_unit": stated });
        assert_eq!(of(point, None, row.clone()), both, "{row}");
        let mut with_both_keys = row.clone();
        with_both_keys["unit"] = "K".into();
        assert_eq!(of(point, None, with_both_keys), both);
        // On a row that is there it is an edit like any other.
        let before = serde_json::json!({ "name": "Supply air" });
        assert_eq!(of(point, Some(&before), row), r#"{"read_behaviour"}"#);
    }
    let named = serde_json::json!({ "name": "Supply air", "unit": "K" });
    assert_eq!(of(point, None, named), r#"{"additive"}"#);
    for (row, codes) in [
        (
            serde_json::json!({ "reason": "", "stated": "K" }),
            r#"{"additive", "read_behaviour", "authority"}"#,
        ),
        (
            serde_json::json!({ "reason": "An old gateway" }),
            r#"{"additive", "authority"}"#,
        ),
    ] {
        assert_eq!(of(&WITH_TWO, None, row), codes);
    }
}

/// From the rows alone, also for a record and a field that an older node has published and this one does not know.
#[test]
fn the_classes_of_a_row_are_those_of_what_changes_in_it() {
    let row = |row: serde_json::Value| row.as_object().unwrap().clone();
    let fan = row(serde_json::json!({ "name": "Fan", "unit": "K", "colour": "red" }));
    let (mut renamed, mut both, mut unknown) = (fan.clone(), fan.clone(), fan.clone());
    renamed["name"] = "Blower".into();
    both.remove("unit");
    both["name"] = "Blower".into();
    unknown["colour"] = "blue".into();
    let of = |record, before, after| {
        let classes = Classes::of(record, before, after);
        format!("{classes:?}")
    };
    for (after, codes) in [
        (Some(&fan), "{}"),
        (Some(&renamed), r#"{"label"}"#),
        (Some(&both), r#"{"label", "read_behaviour"}"#),
        (Some(&unknown), r#"{"authority"}"#),
        (None, r#"{"binding_basis"}"#),
    ] {
        assert_eq!(of(Some(&POINT), Some(&fan), after), codes);
    }
    assert_eq!(of(Some(&POINT), None, Some(&fan)), r#"{"additive"}"#);
    assert_eq!(of(Some(&POINT), None, None), "{}");
    assert_eq!(of(None, None, Some(&fan)), r#"{"authority"}"#);
    let rows = [&renamed, &both].map(|after| Classes::of(Some(&POINT), Some(&fan), Some(after)));
    let counts: Vec<_> = rows.into_iter().collect::<ClassCounts>().iter().collect();
    assert_eq!(
        counts,
        [(ChangeClass::Label, 2), (ChangeClass::ReadBehaviour, 1)]
    );
    for (rows, text) in [
        (&[][..], "[]"),
        (&rows, r#"[["label"],["label","read_behaviour"]]"#),
        (
            &[rows[1], Classes::default()],
            r#"[["label","read_behaviour"],[]]"#,
        ),
    ] {
        let digest = digest_of_classes(rows.iter().copied());
        assert_eq!(digest, kelva_base::digest::Digest::of(text.as_bytes()));
    }
}
