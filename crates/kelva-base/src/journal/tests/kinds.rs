//! That the schemas that are checked in are those of the kinds of a list, and no others.

use std::collections::BTreeMap;

use super::super::schemas::{differences, hold, texts, write};
use super::*;

/// The files of these kinds of the crate `kelva-base`, each with a body of this one field.
fn of_kinds(kinds: &[(&'static str, &str)]) -> BTreeMap<String, String> {
    let schema = |field: &str| json!({ "title": "Seen", "required": [field] });
    let schemas = kinds.iter().map(|(kind, field)| (*kind, schema(field)));
    texts("kelva-base", schemas).unwrap()
}

#[test]
fn a_schema_that_is_missing_another_one_or_of_no_kind_is_a_difference_until_it_is_written_anew() {
    let folder = Folder::new();
    let folder = folder.file().with_file_name("journal");
    let before = of_kinds(&[("base.note.made", "words"), ("base.note.gone", "words")]);
    let all = ["base.note.gone.json", "base.note.made.json"];
    assert_eq!(differences(&folder, &before), all);
    write(&folder, &before).unwrap();
    assert_eq!(differences(&folder, &before), Vec::<String>::new());

    for (now, differs) in [
        // Another body, and a new kind.
        (
            of_kinds(&[("base.note.made", "text"), ("base.note.gone", "words")]),
            "base.note.made.json",
        ),
        (
            of_kinds(&[
                ("base.note.made", "words"),
                ("base.note.gone", "words"),
                ("base.note.new", "words"),
            ]),
            "base.note.new.json",
        ),
        // A file whose kind is gone.
        (
            of_kinds(&[("base.note.made", "words")]),
            "base.note.gone.json",
        ),
    ] {
        write(&folder, &before).unwrap();
        assert_eq!(differences(&folder, &now), [differs]);
        write(&folder, &now).unwrap();
        assert_eq!(differences(&folder, &now), Vec::<String>::new());
    }
}

#[test]
fn a_schema_has_the_name_of_its_kind_and_the_list_has_each_kind_of_its_crate_once() {
    let made = &of_kinds(&[("base.note.made", "words")])["base.note.made.json"];
    let expected = json!({ "title": "base.note.made", "required": ["words"] });
    assert_eq!(serde_json::from_str::<Json>(made).unwrap(), expected);
    assert!(made.ends_with("}\n"));

    let plain = || json!({});
    let linked = json!({ "description": "How [many](super::Many)." });
    for (kinds, words) in [
        (
            vec![("model.note.made", plain())],
            "the first word of model.note.made is not base",
        ),
        (
            vec![("base.note.made", plain()); 2],
            "base.note.made is there twice",
        ),
        (vec![("base.note.made", linked)], "has a link"),
    ] {
        let refused = texts("kelva-base", kinds).unwrap_err();
        assert!(refused.contains(words), "{refused}");
    }
}

/// This is all that the test of a crate reports.
#[test]
fn a_list_that_is_not_the_one_that_is_checked_in_says_which_file_and_how_to_write_it_anew() {
    let folder = Folder::new();
    let folder = folder.file().parent().unwrap().display().to_string();
    let refused = hold("kelva-base", &folder, [("base.note.made", json!({}))]).unwrap_err();
    for words in [
        "out of date: base.note.made.json.",
        "KELVA_WRITE_JOURNAL_SCHEMAS=1 cargo nextest run -p kelva-base each_kind_of_an_entry",
    ] {
        assert!(refused.contains(words), "{refused}");
    }
}
