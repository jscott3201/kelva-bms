//! What can be the content of a section, and what cannot.

use serde_json::json;

use super::*;
use crate::declared;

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
    assert_eq!(SectionDocument::read(Section::Access, text), Ok(document));
}

#[test]
fn a_text_that_is_not_the_canonical_one_is_no_content() {
    for (text, reason) in [
        (r#"{ "role":{"r":{}}}"#, canonical::Reason::OtherSpelling),
        (r#"{"role":{"r":{},"r":{}}}"#, canonical::Reason::KeyTwice),
        ("{", canonical::Reason::NotJson),
    ] {
        let refused = SectionDocument::read(Section::Access, text);
        assert!(
            matches!(refused, Err(DocumentRefused::Form(form)) if form.reason == reason),
            "{text}: {refused:?}"
        );
    }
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

#[test]
fn a_field_that_is_operated_or_not_declared_is_in_no_content() {
    let point = |field: &str| json!({ "point": { "pt_1": { "name": "Fan" , field: 1 } } });
    let of = |field| SectionDocument::of(declared::RECORDS, Section::Drivers, &point(field));
    assert!(of("poll_class").is_ok());
    let (record, field) = ("point", "held_value");
    let operated = FieldRefused::Operated { record, field };
    assert_eq!(of(field), Err(DocumentRefused::Field(operated)));
    let field = "color".to_owned();
    let unknown = FieldRefused::NotDeclared { record, field };
    assert_eq!(of("color"), Err(DocumentRefused::Field(unknown)));
}

#[test]
fn a_section_with_nothing_in_it_is_an_empty_object() {
    for section in Section::ALL {
        let empty = SectionDocument::new(section, &json!({}));
        assert_eq!(empty, Ok(SectionDocument::empty(section)));
    }
}
