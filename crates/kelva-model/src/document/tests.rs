//! What can be the content of a section, and what cannot.

use serde_json::json;

use super::*;
use crate::tests::declared;

/// What `text` says in `section`, with digests that are right, also when no node would make it so. When it is not made of
/// rows, it is the one part `_` as it stands.
pub(crate) fn of_text(section: Section, text: &str) -> SectionDocument {
    let parts = canonical::read(text).map(|document| SectionParts::cut(&document));
    match parts {
        Ok(Ok(parts)) => SectionDocument::with(section, parts),
        _ => of_parts(section, [("_", text)]),
    }
}

/// The section with these parts, whatever stands in them and however much that is.
pub(crate) fn of_parts<'a>(
    section: Section,
    parts: impl IntoIterator<Item = (&'a str, impl Into<String>)>,
) -> SectionDocument {
    let parts = parts.into_iter().map(|(name, text)| {
        let part = SectionPart::of(text.into());
        (name.parse().unwrap(), part)
    });
    SectionDocument::with(section, SectionParts::of(parts.collect()))
}

/// The names and the texts of its parts.
pub(crate) fn texts(document: &SectionDocument) -> Vec<(String, &str)> {
    let parts = document.parts().parts().iter();
    parts
        .map(|(name, part)| (name.to_string(), part.text()))
        .collect()
}

/// The digest is that of another program: `printf '%s' '{"_":"<digest>"}' | shasum -a 256`, in which the digest is that of
/// the text, made in the same way.
#[test]
fn the_digest_is_that_of_the_list_of_the_digests_of_the_parts() {
    let grant = json!({ "right": "publish", "principal": "us_1", "ends_utc_us": 1.0e6 });
    let document = json!({ "role": { "r2": { "rights": [] } }, "grant": { "gt_1": grant } });
    let document = SectionDocument::new(Section::Access, &document).unwrap();
    let text = r#"{"grant":{"gt_1":{"ends_utc_us":1000000,"principal":"us_1","right":"publish"}},"role":{"r2":{"rights":[]}}}"#;
    assert_eq!(texts(&document), [("_".to_owned(), text)]);
    let digest = "2e3ccdf1d9f8862d4bde42b5eec0a506b11b18e5713b81af80645b54440533a2";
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
fn a_section_with_nothing_in_it_has_no_part() {
    for section in Section::ALL {
        let empty = SectionDocument::new(section, &json!({}));
        let empty = empty.unwrap();
        assert_eq!(empty, SectionDocument::empty(section));
        assert_eq!((texts(&empty).len(), empty.weight()), (0, 0));
        let of_nothing = "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a";
        assert_eq!(empty.digest().to_string(), of_nothing);
    }
}
