//! That the rows of a revision are what its documents say, and that the documents of changed rows say the change.

mod difference;
mod of_a_head;

use kelva_base::store::{Store, Writer};
use serde_json::json;

use super::*;
use crate::document::tests::of_text;
use crate::draft::tests::fields;
use crate::revision;
use crate::revision::tests::{Folder, by_hand, publish_on};
use crate::tests::declared;

/// The rows of these records, each by its own name.
pub(crate) fn rows_of(records: &Value) -> SiteRows {
    let mut all = SiteRows::new();
    for (record, rows) in super::records(records.clone()).unwrap() {
        for (key, row) in rows {
            let record = record.clone();
            all.insert(RowId { record, key }, row);
        }
    }
    all
}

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

/// Every section of the head.
fn all(writer: &mut Writer) -> Result<BTreeMap<Section, Records>, Unreadable> {
    writer.read(|moment| {
        let head = revision::head_record(moment)?.map(|head| head.digests);
        Rows::of(moment, head.as_ref()).all()
    })
}

#[test]
fn every_section_is_there_with_the_rows_that_the_revision_has() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    let before = all(&mut writer).unwrap();
    assert!(before.keys().eq(Section::ALL.iter()));
    let names = before[&Section::Drivers].keys().collect::<Vec<_>>();
    assert_eq!(names, ["device", "point"]);
    assert_eq!(
        before[&Section::Model]["point_meaning"]["pt_1"],
        fields(json!({ "source": "a person" }))
    );
    assert!(before[&Section::Access].is_empty());
}

#[test]
fn a_site_without_a_revision_has_every_section_and_no_row() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&revision::SHAPES).unwrap();
    let all = all(&mut writer).unwrap();
    assert!(all.keys().eq(Section::ALL.iter()));
    assert!(all.values().all(BTreeMap::is_empty));
}

/// A check of the whole site that left out a section which cannot be read would call the site right.
#[test]
fn a_section_that_somebody_has_altered_is_no_empty_one() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    assert!(all(&mut writer).is_ok());
    by_hand(
        &folder,
        "UPDATE model_section_part SET document = replace(document, 'a person', 'somebody')",
    );
    let all = all(&mut writer);
    assert!(all.is_err(), "{all:?}");
}

#[test]
fn the_document_of_the_rows_is_the_one_that_they_came_from() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    let published = writer.read(revision::head).unwrap().unwrap();
    for (section, records) in all(&mut writer).unwrap() {
        let again = document(declared::RECORDS, section, records).unwrap();
        assert_eq!(&again, published.document(section));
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

/// By their digests, so it holds only while nobody can change the rows of a revision that was read.
#[test]
fn two_revisions_have_the_same_section_while_nobody_has_published_another_one() {
    let folder = Folder::new();
    let mut writer = site(&folder);
    let drivers = json!({ "point": { "pt_1": { "name": "Fan" } } });
    publish_on(&mut writer, Some(1), &[section(Section::Drivers, &drivers)]).unwrap();
    let is_same = writer.read(|moment| {
        let [one, two] = [1, 2].map(|number| revision::read_record(moment, number));
        let (one, two) = (one?.digests, two?.digests);
        let (mut old, mut new) = (Rows::of(moment, Some(&one)), Rows::of(moment, Some(&two)));
        let mut is_same = Vec::new();
        for (record, key) in [(&declared::POINT, "pt_2"), (&declared::MEANING, "pt_1")] {
            let of_rows = old.row(record, key)? == new.row(record, key)?;
            // Also after both were read.
            is_same.push([of_rows, old.has_the_same(&new, record.section)]);
        }
        Ok::<_, Unreadable>(is_same)
    });
    assert_eq!(is_same.unwrap(), [[false, false], [true, true]]);
}
