//! That the rows of a revision are what its documents say, and that the documents of changed rows say the change.

use kelva_base::store::{Store, Writer};
use serde_json::json;

use super::*;
use crate::draft::tests::fields;
use crate::revision::tests::{Folder, by_hand, publish_on};
use crate::tests::declared;

/// A document of a section with the records of the tests.
fn section(section: Section, says: &Value) -> SectionDocument {
    SectionDocument::of(declared::RECORDS, section, says).unwrap()
}

/// A site with a revision in which two sections say something.
fn site(folder: &Folder) -> Writer {
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&revision::SHAPES).unwrap();
    let drivers = json!({
        "device": { "dev_1": { "name": "Controller" } },
        "point": { "pt_1": { "name": "Fan" }, "pt_2": { "name": "Pump" } },
    });
    let model = json!({ "point_meaning": { "pt_1": { "source": "a person" } } });
    let sections = [
        section(Section::Drivers, &drivers),
        section(Section::Model, &model),
    ];
    publish_on(&mut writer, None, &sections).unwrap();
    writer
}

/// Every section of the head, after `change` has changed the rows.
fn all(
    writer: &mut Writer,
    change: impl FnOnce(&mut Rows<'_, '_>),
) -> Result<BTreeMap<Section, Records>, Unreadable> {
    writer.read(|moment| {
        let head = revision::head_record(moment)?.map(|head| head.digests);
        let mut rows = Rows::of(moment, head.as_ref());
        change(&mut rows);
        rows.all()
    })
}

#[test]
fn every_section_is_there_and_what_was_changed_here_is_changed_in_it() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    let before = all(&mut writer, |_| ()).unwrap();
    assert!(before.keys().eq(Section::ALL.iter()));
    let names = before[&Section::Drivers].keys().collect::<Vec<_>>();
    assert_eq!(names, ["device", "point"]);
    assert_eq!(
        before[&Section::Model]["point_meaning"]["pt_1"],
        fields(json!({ "source": "a person" }))
    );
    assert!(before[&Section::Access].is_empty());

    let after = all(&mut writer, |rows| {
        let drivers = rows.section(Section::Drivers).unwrap();
        let points = drivers.get_mut("point").unwrap();
        points.remove("pt_1");
        points.insert("pt_3".to_owned(), fields(json!({ "name": "Damper" })));
    });
    let after = after.unwrap();
    let points = after[&Section::Drivers]["point"].keys();
    assert_eq!(points.collect::<Vec<_>>(), ["pt_2", "pt_3"]);
    assert_eq!(after[&Section::Model], before[&Section::Model]);
    // Only what somebody holds in the hand was changed.
    assert_eq!(all(&mut writer, |_| ()).unwrap(), before);
}

#[test]
fn a_site_without_a_revision_has_every_section_and_no_row() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&revision::SHAPES).unwrap();
    let all = all(&mut writer, |_| ()).unwrap();
    assert!(all.keys().eq(Section::ALL.iter()));
    assert!(all.values().all(BTreeMap::is_empty));
}

/// A check of the whole site that left out a section which cannot be read would call the site right.
#[test]
fn a_section_that_somebody_has_altered_is_no_empty_one() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    assert!(all(&mut writer, |_| ()).is_ok());
    by_hand(
        &folder,
        "UPDATE model_section_document SET document = replace(document, 'a person', 'somebody')",
    );
    let all = all(&mut writer, |_| ());
    assert!(all.is_err(), "{all:?}");
}

#[test]
fn the_document_of_the_rows_is_the_one_that_they_came_from() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    let published = writer.read(revision::head).unwrap().unwrap();
    for (section, records) in all(&mut writer, |_| ()).unwrap() {
        let again = document(declared::RECORDS, section, records).unwrap();
        assert_eq!(again.text(), published.document(section).text());
    }
}

/// A document with a record that has no row is refused, and so nobody could take the last row away.
#[test]
fn a_record_whose_last_row_is_gone_is_not_in_the_document() {
    let rows = |rows: Value| records(rows).unwrap();
    let of = |records| document(declared::RECORDS, Section::Drivers, records).unwrap();
    let device = json!({ "device": { "dev_1": { "name": "Controller" } } });
    let with_none = json!({ "device": { "dev_1": { "name": "Controller" } }, "point": {} });
    assert_eq!(of(rows(with_none)).digest(), of(rows(device)).digest());
}

#[test]
fn a_row_that_no_revision_can_hold_has_no_document() {
    let row = json!({ "point": { "pt_1": { "name": "Fan", "held_value": "on" } } });
    let refused = document(declared::RECORDS, Section::Drivers, records(row).unwrap());
    assert!(refused.is_err(), "{refused:?}");
}
