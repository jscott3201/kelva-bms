//! What can be the content of a section, and what cannot.

use serde_json::json;

use super::*;
use crate::tests::declared;

/// The digest is that of another program: `printf '%s' '<the text>' | shasum -a 256`.
#[test]
fn the_digest_is_that_of_the_canonical_text() {
    let grant = json!({ "right": "publish", "principal": "us_1", "ends_utc_us": 1.0e6 });
    let document = json!({ "role": { "r2": { "rights": [] } }, "grant": { "gt_1": grant } });
    let document = SectionDocument::new(Section::Access, &document).unwrap();
    let text = r#"{"grant":{"gt_1":{"ends_utc_us":1000000,"principal":"us_1","right":"publish"}},"role":{"r2":{"rights":[]}}}"#;
    assert_eq!(document.text(), text);
    let digest = "34a6d5ea81d8c7fb02ee3f8824d232e3840ab709ec3d966baec464d9ed62ec35";
    assert_eq!(document.digest().to_string(), digest);
    assert_eq!(document.section(), Section::Access);
}

#[test]
fn a_section_holds_only_rows_of_its_own_records() {
    for no_rows in [
        json!([]),
        json!("grant"),
        json!({ "grant": [] }),
        json!({ "grant": {} }),
        json!({ "grant": { "gt_1": "publish" } }),
    ] {
        let refused = SectionDocument::new(Section::Access, &no_rows);
        assert_eq!(refused, Err(DocumentRefused::NotRows), "{no_rows}");
    }
    for (section, name) in [
        (Section::Command, "grant"),
        (Section::Access, "allow_list_entry"),
        (Section::Access, "Grant"),
        (Section::Model, "point\u{200b}"),
    ] {
        let refused = SectionDocument::new(section, &json!({ name: { "1": {} } })).unwrap_err();
        let record = name.replace('\u{200b}', "\\u{200b}");
        assert_eq!(refused, DocumentRefused::NoSuchRecord { section, record });
    }
}

/// Also when it is the last field of the last row of the last record, and everything before it is right.
#[test]
fn a_field_that_is_operated_or_not_declared_is_in_no_content() {
    let of = |field: &str| {
        let bad = json!({ "address": 1, field: 1 });
        let good = json!({ "address": 1 });
        let device = json!({ "dv_1": { "name": "AHU" } });
        [
            json!({ "point": { "pt_1": &bad } }),
            json!({ "point": { "pt_1": &good, "pt_2": &bad } }),
            json!({ "device": device, "point": { "pt_1": &good, "pt_2": &bad } }),
        ]
        .map(|document| SectionDocument::of(declared::RECORDS, Section::Drivers, &document))
    };
    assert!(of("poll_class").iter().all(Result::is_ok));
    let (record, field) = ("point", "held_value");
    let operated = FieldRefused::Operated { record, field };
    for refused in of(field) {
        assert_eq!(refused, Err(DocumentRefused::Field(operated.clone())));
    }
    let field = "color".to_owned();
    let unknown = FieldRefused::NotDeclared { record, field };
    for refused in of("color") {
        assert_eq!(refused, Err(DocumentRefused::Field(unknown.clone())));
    }
}

/// Whoever checks a draft has to look at the value, because nothing here does.
#[test]
fn the_value_of_a_field_can_have_a_name_that_nobody_declared() {
    let point = json!({ "point": { "pt_1": { "address": { "held_value": 1, "color": {} } } } });
    let document = SectionDocument::of(declared::RECORDS, Section::Drivers, &point);
    assert!(document.is_ok());
}

#[test]
fn a_refusal_says_what_is_wrong_and_where() {
    let of = |document| {
        SectionDocument::new(Section::Access, &document)
            .unwrap_err()
            .to_string()
    };
    for (document, said) in [
        (json!({ "grant": null }), "the document has a null"),
        (
            json!({ "grant": {} }),
            "a record an object of at least one row",
        ),
        (
            json!({ "point": {} }),
            "the section access has no record with the name \"point\"",
        ),
        (
            json!({ "role": { "r": { "color": 1 } } }),
            "role has no field with the name \"color\"",
        ),
    ] {
        assert!(of(document).contains(said), "{said}");
    }
}

#[test]
fn a_section_with_nothing_in_it_is_an_empty_object() {
    for section in Section::ALL {
        let empty = SectionDocument::new(section, &json!({}));
        assert_eq!(empty, Ok(SectionDocument::empty(section)));
    }
}
