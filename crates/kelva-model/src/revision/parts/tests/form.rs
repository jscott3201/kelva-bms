//! What is stored of a revision, to the byte.

use kelva_base::store::Store;
use rusqlite::Connection;

use super::*;
use crate::plan::tests::size;
use crate::revision::tests::{Folder, by_hand, publish_at, writer};
use crate::revision::{Revision, SHAPES};

/// Every statement that has made something in the store.
fn schema(folder: &Folder) -> Vec<String> {
    let other = Connection::open(folder.file()).unwrap();
    let sql = "SELECT sql FROM sqlite_schema WHERE name LIKE 'model%' ORDER BY name";
    let mut all = other.prepare(sql).unwrap();
    let all = all.query_map([], |row| row.get(0)).unwrap();
    all.map(Result::unwrap).collect()
}

/// A store with another text has another shape, and no node starts with it. So nothing of this changes without a word to
/// everybody who has a store.
#[test]
fn the_tables_and_their_indexes_are_made_by_exactly_these_statements() {
    let folder = Folder::new();
    drop(writer(&folder));
    let revisions = "\
CREATE TABLE model_revision (
    number INTEGER PRIMARY KEY AUTOINCREMENT CHECK (number > 0),
    published_utc_us INTEGER NOT NULL,
    publisher TEXT NOT NULL,
    summary TEXT NOT NULL,
    node_version TEXT NOT NULL,
    pins TEXT NOT NULL,
    sections TEXT NOT NULL,
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    changed_parts BLOB NOT NULL CHECK (length(changed_parts) = 32),
    record_digest BLOB NOT NULL CHECK (length(record_digest) = 32)
) STRICT";
    let changes = "\
CREATE TABLE model_revision_part (
    revision INTEGER NOT NULL CHECK (revision > 0),
    section TEXT NOT NULL CHECK (octet_length(section) <= 32),
    part TEXT NOT NULL CHECK (octet_length(part) <= 2),
    digest BLOB CHECK (length(digest) = 32)
) STRICT";
    let parts = "\
CREATE TABLE model_section_part (
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    document TEXT NOT NULL
) STRICT";
    let expected = [
        revisions,
        changes,
        "CREATE INDEX model_revision_part_by_digest ON model_revision_part (digest)",
        "CREATE UNIQUE INDEX model_revision_part_by_part ON model_revision_part (section, part, revision)",
        "CREATE INDEX model_revision_part_by_revision ON model_revision_part (revision)",
        parts,
        "CREATE UNIQUE INDEX model_section_part_by_digest ON model_section_part (digest)",
    ];
    assert_eq!(schema(&folder), expected);
}

/// The tables of a store that has each section whole. They are those of v0.2.0, as its tag has them.
const WITH_WHOLE_SECTIONS: [Shape; 2] = [
    Shape {
        name: "model_section_document",
        table: "\
CREATE TABLE model_section_document (
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    document TEXT NOT NULL
) STRICT",
        indexes: &[(
            "model_section_document_by_digest",
            "CREATE UNIQUE INDEX model_section_document_by_digest ON model_section_document (digest)",
        )],
    },
    Shape {
        name: "model_revision",
        table: "\
CREATE TABLE model_revision (
    number INTEGER PRIMARY KEY AUTOINCREMENT CHECK (number > 0),
    published_utc_us INTEGER NOT NULL,
    publisher TEXT NOT NULL,
    summary TEXT NOT NULL,
    node_version TEXT NOT NULL,
    pins TEXT NOT NULL,
    sections TEXT NOT NULL,
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    record_digest BLOB NOT NULL CHECK (length(record_digest) = 32)
) STRICT",
        indexes: &[],
    },
];

/// Or this build would find all of its own tables and no part in them, and call every revision altered.
#[test]
fn a_store_with_whole_sections_and_one_with_parts_refuse_each_other_and_stay_as_they_are() {
    for (makes, opens) in [
        (&WITH_WHOLE_SECTIONS[..], &SHAPES[..]),
        (&SHAPES, &WITH_WHOLE_SECTIONS),
    ] {
        let folder = Folder::new();
        drop(Store::open(&folder.file()).unwrap().writer(makes).unwrap());
        let before = schema(&folder);
        let store = Store::open(&folder.file()).unwrap();
        let other = Err(StoreError::OtherShape("model_revision"));
        assert_eq!(store.check(opens), other);
        assert_eq!(store.writer(opens).map(drop), other);
        assert_eq!(schema(&folder), before);
    }
}

fn count(site: &Site, table: &str) -> i64 {
    let other = Connection::open(site.folder.file()).unwrap();
    let sql = format!("SELECT count(*) FROM {table}");
    other.query_row(&sql, [], |row| row.get(0)).unwrap()
}

/// At any size of the site: the other parts are not stored again, and neither is the name of one.
#[test]
fn a_change_of_one_record_stores_one_part_and_changes_one_section() {
    let many = |changed: Option<usize>| {
        size::rows(Section::Drivers, "point", 1_000, size::KEY, |at| {
            let is_changed = changed == Some(at);
            if is_changed {
                r#"{"name":"Pump"}"#
            } else {
                r#"{"name":"Fan"}"#
            }
        })
    };
    let mut site = Site::empty();
    let sections = [many(None), access(Some(&gt(1)))];
    let first = publish_on(&mut site.writer, None, &sections).unwrap();
    let tables = ["model_section_part", "model_revision_part"];
    let before = tables.map(|it| count(&site, it));
    assert_eq!(before, [102, 102]);
    let second = publish_on(&mut site.writer, Some(1), &[many(Some(417))]).unwrap();
    assert_eq!(tables.map(|it| count(&site, it)), [103, 103]);
    for section in Section::ALL {
        let is_same = first.cite(section).section_digest == second.cite(section).section_digest;
        assert_eq!(is_same, section != Section::Drivers);
    }
    assert_ne!(first.digest(), second.digest());
    // The same text again, and the same section again: a new revision, and no part.
    publish_on(&mut site.writer, Some(2), &[many(None)]).unwrap();
    assert_eq!(tables.map(|it| count(&site, it)), [103, 104]);
    publish_on(
        &mut site.writer,
        Some(3),
        &[many(None), access(Some(&gt(1)))],
    )
    .unwrap();
    assert_eq!(tables.map(|it| count(&site, it)), [103, 104]);
    let last = read(&mut site.writer, 4).unwrap();
    assert_eq!(last.digests.digest(), first.digest());
    assert_eq!(last.document(Section::Drivers), &many(None));
}

/// Two sites that come to the same records in different ways have the same digests, and two that go the same way the same
/// store.
#[test]
fn the_same_records_have_the_same_digests_and_the_same_publications_the_same_store() {
    let points = |names: &[(u8, &'static str)]| {
        let points = names.iter().map(|(number, name)| (pt(*number), *name));
        drivers(points.collect::<Vec<_>>())
    };
    let ends = points(&[(1, "Fan"), (2, "Pump"), (3, "Valve")]);
    let at_once = vec![vec![ends.clone(), access(Some(&gt(1)))]];
    let in_steps = vec![
        vec![points(&[(3, "Fan"), (4, "Fan")])],
        vec![access(Some(&gt(2)))],
        vec![points(&[(3, "Valve"), (2, "Pump")]), access(None)],
        vec![access(Some(&gt(1))), ends],
    ];
    let site = |revisions: &[Vec<SectionDocument>]| {
        let mut site = Site::empty();
        for (at, sections) in revisions.iter().enumerate() {
            let base = Some(at as u64).filter(|it| *it > 0);
            publish_at(at as i64, &mut site.writer, base, sections).unwrap();
        }
        let head = site.writer.read(revision::head_record).unwrap().unwrap();
        let sections = Section::ALL.map(|it| head.digests.cite(it).section_digest);
        ((head.digests.digest(), sections), everything(&site.folder))
    };
    let [(one, _), (other, stored)] = [&at_once, &in_steps].map(|it| site(it));
    assert_eq!(one, other);
    assert!(site(&in_steps).1 == stored);
}

/// The digest is that of another program: `printf '%s' '<the text>' | shasum -a 256`.
#[test]
fn a_revision_has_the_digest_of_what_it_has_changed_and_emptied() {
    let mut site = site();
    let digest = |text: &str| Digest::of(text.as_bytes());
    let [emptied, renamed] = [
        format!(
            r#"{{"access":{{"{}":null}},"drivers":{{"{}":null}}}}"#,
            part_of(&gt(1)),
            part_of(&pt(3)),
        ),
        format!(
            r#"{{"drivers":{{"{}":"{}"}}}}"#,
            part_of(&pt(1)),
            digest(&point(&pt(1), "Blower")),
        ),
    ];
    assert_eq!(emptied, r#"{"access":{"81":null},"drivers":{"r3":null}}"#);
    for (revision, text, is) in [
        (
            2,
            emptied,
            "e893b6e7f07d3f63e75ad79babbbfcc6599acbbfd8276cfffdeafb5d1fe8208f",
        ),
        (
            3,
            renamed,
            "8d6c005c604372f50bc5fd68c97a766d19b930f2ec706b1e2cff5f8dca5bdc41",
        ),
    ] {
        let of = read(&mut site.writer, revision)
            .unwrap()
            .digests
            .changed_parts;
        assert_eq!(of, digest(&text), "{text}");
        assert_eq!(of.to_string(), is, "{text}");
    }
    // A revision that changes nothing says so.
    let none = publish_on(&mut site.writer, Some(4), &[]).unwrap();
    assert_eq!(none.changed_parts, digest("{}"));
}

/// The rows that stand under the number of each revision are what the other way of working them out gives.
#[test]
fn whoever_works_the_digests_out_in_another_way_gets_the_same() {
    let site = site();
    let stored = everything(&site.folder);
    let hand = Hand::of(&site.folder);
    (1..=4).for_each(|number| hand.fits(number));
    assert!(everything(&site.folder) == stored);
}

fn grants(revision: &Revision) -> Vec<String> {
    let access = revision.document(Section::Access);
    let names = texts(access).into_iter();
    names.map(|(name, _)| name).filter(|it| it != "_").collect()
}

/// What was taken away is in the revisions that had it and in no other one, also once it is there again.
#[test]
fn a_grant_that_was_removed_is_found_in_no_revision_without_it() {
    let mut site = Site::empty();
    let has = [true, false, false, true, false];
    for (at, has) in has.into_iter().enumerate() {
        let base = Some(at as u64).filter(|it| *it > 0);
        let grant = gt(1);
        let sections = [
            access(has.then_some(&grant[..])),
            drivers([(pt(at as u8), "Fan")]),
        ];
        publish_on(&mut site.writer, base, &sections).unwrap();
    }
    for (number, has) in (1..).zip(has) {
        let revision = read(&mut site.writer, number).unwrap();
        let expected = if has {
            vec![part_of(&gt(1)).to_string()]
        } else {
            vec![]
        };
        assert_eq!(grants(&revision), expected, "{number}");
    }
    // Somebody takes the word of its removal away, or gives it a later number: an error, and never the grant.
    for does in [
        "DELETE FROM model_revision_part",
        "UPDATE model_revision_part SET revision = 9",
    ] {
        let mut site = site.copy();
        let of_it = "WHERE section = 'access' AND digest IS NULL AND revision = 5";
        by_hand(&site.folder, &format!("{does} {of_it}"));
        let part = Part::Section(Section::Access);
        let altered = Unreadable::Altered { revision: 5, part };
        assert_eq!(read(&mut site.writer, 5), Err(altered), "{does}");
    }
}

/// A role is found by its name. One that has the form of an id, or has one in it, is in the part of that id.
#[test]
fn a_section_is_the_same_when_it_is_read_whatever_its_parts_are() {
    let id = "zz_8abcdefghjkmnpqrstvwxyz012";
    let among = format!("role of {id}/night");
    let names = [id.to_owned(), among, "night".to_owned()];
    let roles = |names: &[String]| {
        let roles = names
            .iter()
            .map(|it| (it.clone(), json!({ "rights": ["read"] })));
        let roles: serde_json::Map<_, _> = roles.collect();
        SectionDocument::new(Section::Access, &json!({ "role": roles })).unwrap()
    };
    for (names, parts) in [
        (&names[..], &["12", "_"][..]),
        (&names[1..2], &["12"]),
        (&names[2..], &["_"]),
    ] {
        let mut site = Site::empty();
        let section = roles(names);
        let found: Vec<_> = texts(&section).into_iter().map(|it| it.0).collect();
        assert_eq!(found, parts);
        publish_on(&mut site.writer, None, std::slice::from_ref(&section)).unwrap();
        let head = site.writer.read(revision::head).unwrap().unwrap();
        assert_eq!(head.document(Section::Access), &section);
        // And nothing in it again.
        publish_on(
            &mut site.writer,
            Some(1),
            &[SectionDocument::empty(Section::Access)],
        )
        .unwrap();
        let head = site.writer.read(revision::head).unwrap().unwrap();
        assert_eq!(texts(head.document(Section::Access)), []);
        assert_eq!(
            read(&mut site.writer, 1).unwrap().document(Section::Access),
            &section
        );
    }
}

/// No plan makes one, because its content is held to 8 MiB. What is stored has no such limit.
#[test]
fn a_section_of_more_than_8_mib_is_read_in_the_head_and_in_an_older_revision() {
    let long = "n".repeat(60_000);
    let row = |name: &str| json!({ "name": name, "address": long }).to_string();
    let [one, other] = [row("Fan"), row("Pump")];
    let points = |changed: Option<usize>| {
        size::rows(Section::Drivers, "point", 200, size::KEY, |at| {
            let is_changed = changed == Some(at);
            if is_changed { &other } else { &one }
        })
    };
    let [old, new] = [points(None), points(Some(150))];
    assert!(old.length() > canonical::MAX_BYTES + canonical::MAX_BYTES / 4);
    let mut site = Site::empty();
    publish_on(&mut site.writer, None, std::slice::from_ref(&old)).unwrap();
    publish_on(&mut site.writer, Some(1), std::slice::from_ref(&new)).unwrap();
    for (number, points) in [(1, &old), (2, &new)] {
        let revision = read(&mut site.writer, number).unwrap();
        assert!(revision.document(Section::Drivers) == points);
    }
    let head = site
        .writer
        .read(|moment| rows::HeadRows::read(moment, &[Section::Drivers]));
    assert_eq!(head.unwrap().rows().len(), 200);
}
