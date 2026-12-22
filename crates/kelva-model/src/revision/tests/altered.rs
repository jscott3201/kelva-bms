//! That whoever reads a revision learns when it is not the one that was published.

use super::*;

const GRANT: &str = r#"{"grant":{"gt_1":{"right":"read"}}}"#;

/// The site after somebody did this to its file.
fn after(does: &str) -> (Folder, Writer) {
    let (folder, writer) = site();
    drop(writer);
    let unchecked = "PRAGMA ignore_check_constraints = ON;";
    by_hand(&folder, &format!("{unchecked}{does}"));
    let writer = super::writer(&folder);
    (folder, writer)
}

/// Works the digest of a record out again, as somebody does who knows how the node does it.
fn digest_record_again(folder: &Folder, number: i64) {
    let columns = "SELECT json_array(number, published_utc_us, publisher, summary, node_version, pins, \
         sections, lower(hex(digest))) FROM model_revision WHERE number = ?";
    let other = Connection::open(folder.file()).unwrap();
    let columns: String = other
        .query_row(columns, [number], |row| row.get(0))
        .unwrap();
    let digest = Digest::of(columns.as_bytes());
    let set = "UPDATE model_revision SET record_digest = ? WHERE number = ?";
    assert_eq!(other.execute(set, (digest.as_bytes(), number)), Ok(1));
}

#[test]
fn an_altered_head_is_an_error_and_nothing_older_stands_in_for_it() {
    let access = Part::Section(Section::Access);
    let altered = |does: &'static str| (does.to_owned(), 3, Part::Record);
    let shared = |does: &str| (does.replace("GRANT", GRANT), 3, access);
    for (does, revision, part) in [
        altered("UPDATE model_revision SET publisher = 'somebody else'"),
        altered("UPDATE model_revision SET summary = ''"),
        altered("UPDATE model_revision SET published_utc_us = published_utc_us + 1"),
        altered("UPDATE model_revision SET node_version = '0.2.1'"),
        altered("UPDATE model_revision SET pins = '{}'"),
        altered("UPDATE model_revision SET digest = zeroblob(32)"),
        altered("UPDATE model_revision SET digest = zeroblob(3)"),
        altered("UPDATE model_revision SET record_digest = zeroblob(32)"),
        altered("UPDATE model_revision SET publisher = CAST(x'ff' AS TEXT)"),
        altered("UPDATE model_revision SET sections = replace(sections, 'access', 'excess')"),
        // The list of another revision, with the digest of that list.
        altered(
            "UPDATE model_revision SET (sections, digest) = \
             (SELECT sections, digest FROM model_revision WHERE number = 1)",
        ),
        // The whole of another revision under this number.
        altered(
            "DELETE FROM model_revision WHERE number = 3; \
             UPDATE model_revision SET number = 3 WHERE number = 2",
        ),
        (
            "DELETE FROM model_revision WHERE number = 3".to_owned(),
            3,
            Part::Row,
        ),
        ("DELETE FROM model_revision".to_owned(), 3, Part::Row),
        (
            "UPDATE sqlite_sequence SET seq = 7".to_owned(),
            7,
            Part::Row,
        ),
        shared("DELETE FROM model_section_document WHERE document = 'GRANT'"),
        shared(
            "UPDATE model_section_document SET document = replace(document, 'read', 'publish') \
             WHERE document = 'GRANT'",
        ),
        // One that is as long as the right one.
        shared(
            "UPDATE model_section_document SET document = replace(document, 'read', 'rear') \
             WHERE document = 'GRANT'",
        ),
        shared(
            "UPDATE model_section_document SET document = ' ' || document WHERE document = 'GRANT'",
        ),
        shared(
            "UPDATE model_section_document SET document = CAST(x'ff' AS TEXT) WHERE document = 'GRANT'",
        ),
        shared(
            "UPDATE model_section_document SET document = CAST(zeroblob(9000000) AS TEXT) \
             WHERE document = 'GRANT'",
        ),
    ] {
        let (_folder, mut writer) = after(&does);
        let altered = Unreadable::Altered { revision, part };
        assert_eq!(head_of(&mut writer), Err(altered.clone()), "{does}");
        assert_eq!(
            read_of(&mut writer, revision),
            Err(altered.clone()),
            "{does}"
        );
        assert!(
            altered
                .to_string()
                .contains(&format!("site revision {revision} "))
        );
        // Whoever publishes on it would be told of a revision that nobody can read.
        let next = publish_on(&mut writer, Some(revision), &[point("Exhaust fan")]);
        assert_eq!(next, refused(altered.into()), "{does}");
        if part == access {
            let other = publish_on(&mut writer, Some(3), &[grant("write")]);
            assert_eq!(other.unwrap().revision(), 4, "{does}");
            let head = head_of(&mut writer).unwrap().unwrap();
            assert_eq!(head.document(Section::Access), &grant("write"));
        }
    }
}

/// Also the ones that nobody has a record for yet.
#[test]
fn every_section_that_is_carried_over_is_held_against_its_digest() {
    for section in Section::ALL {
        let (folder, mut writer) = site();
        let own = SectionDocument::with(section, r#"{"a":"own"}"#.to_owned());
        publish_on(&mut writer, Some(3), &[own]).unwrap();
        by_hand(
            &folder,
            r#"UPDATE model_section_document SET document = '{"a":"two"}' WHERE document = '{"a":"own"}'"#,
        );
        let (revision, part) = (4, Part::Section(section));
        let altered = Unreadable::Altered { revision, part };
        let next = publish_on(&mut writer, Some(4), &[]);
        assert_eq!(next, refused(altered.into()), "{section:?}");
        let other = publish_on(&mut writer, Some(4), &[SectionDocument::empty(section)]);
        assert_eq!(other.unwrap().revision(), 5);
        assert!(head_of(&mut writer).is_ok());
    }
}

/// The first of them is the one that the error names.
#[test]
fn the_row_that_all_empty_sections_share_is_put_back_when_it_is_gone_and_not_when_it_is_altered() {
    let (revision, part) = (3, Part::Section(Section::Model));
    let altered = Unreadable::Altered { revision, part };
    let empty = [SectionDocument::empty(Section::Model)];
    for (does, comes_back) in [
        (
            "DELETE FROM model_section_document WHERE document = '{}'",
            true,
        ),
        (
            "UPDATE model_section_document SET document = '[]' WHERE document = '{}'",
            false,
        ),
    ] {
        let (_folder, mut writer) = after(does);
        assert_eq!(head_of(&mut writer), Err(altered.clone()));
        let next = publish_on(&mut writer, Some(3), &empty);
        if comes_back {
            assert_eq!(next.unwrap().revision(), 4);
            assert!([1, 2, 3, 4].map(|it| read_of(&mut writer, it).is_ok()) == [true; 4]);
        } else {
            assert_eq!(next, refused(NotPublished::OtherContent(Section::Model)));
        }
    }
}

/// The number that SQLite keeps is the only thing that knows of a last revision that is gone.
#[test]
fn a_head_that_is_not_the_last_number_ever_given_is_an_error() {
    let last_is_gone = "DELETE FROM model_revision WHERE number = 3;";
    for (does, revision) in [
        ("DELETE FROM sqlite_sequence".to_owned(), 3),
        ("UPDATE sqlite_sequence SET name = 'other'".to_owned(), 3),
        ("UPDATE sqlite_sequence SET seq = 2".to_owned(), 3),
        ("UPDATE sqlite_sequence SET seq = 'x'".to_owned(), 3),
        // A text beside the right number, and one that is long.
        (
            "INSERT INTO sqlite_sequence VALUES ('model_revision', 'x')".to_owned(),
            3,
        ),
        (
            "UPDATE sqlite_sequence SET seq = hex(zeroblob(1000000))".to_owned(),
            3,
        ),
        ("UPDATE sqlite_sequence SET seq = NULL".to_owned(), 3),
        (format!("{last_is_gone} DELETE FROM sqlite_sequence"), 2),
        (
            format!("{last_is_gone} UPDATE sqlite_sequence SET seq = 1"),
            2,
        ),
        (
            "UPDATE model_revision SET number = 9 WHERE number = 3".to_owned(),
            9,
        ),
    ] {
        let (_folder, mut writer) = after(&does);
        let part = Part::Last;
        let altered = Unreadable::Altered { revision, part };
        assert_eq!(head_of(&mut writer), Err(altered.clone()), "{does}");
        // Nor can anybody say then that there was no later one.
        assert_eq!(read_of(&mut writer, 10), Err(altered.clone()), "{does}");
        let next = publish_on(&mut writer, Some(revision), &[grant("write")]);
        assert_eq!(next, refused(altered.into()), "{does}");
        assert!(read_of(&mut writer, 1).is_ok());
    }
}

/// This is no promise but its limit: only something outside of these tables can tell these two.
#[test]
fn revisions_that_are_gone_with_their_last_number_are_not_missed() {
    let (_folder, mut writer) =
        after("DELETE FROM model_revision WHERE number = 3; UPDATE sqlite_sequence SET seq = 2");
    let head = head_of(&mut writer).unwrap().unwrap();
    assert_eq!(head.digests.revision(), 2);
    assert_eq!(head.document(Section::Drivers), &point("Fan"));
    let (_folder, mut writer) = after(
        "DELETE FROM model_revision; DELETE FROM model_section_document; DELETE FROM sqlite_sequence",
    );
    assert_eq!(head_of(&mut writer), Ok(None));
    assert_eq!(publish_on(&mut writer, None, &[]).unwrap().revision(), 1);
}

/// Its digests are right, so only its length tells.
#[test]
fn a_row_with_a_value_that_is_too_long_is_altered() {
    let with = |column: &str, words: &str| {
        let (folder, mut writer) = after(&format!(
            "UPDATE model_revision SET {column} = '{words}' WHERE number = 3"
        ));
        digest_record_again(&folder, 3);
        head_of(&mut writer)
    };
    let (revision, part) = (3, Part::Record);
    let altered = Err(Unreadable::Altered { revision, part });
    for column in ["publisher", "summary", "node_version"] {
        // Two bytes for each character.
        let longest = "ü".repeat(MAX_WORDS / 2);
        assert!(with(column, &longest).is_ok(), "{column}");
        assert_eq!(with(column, &format!("{longest}y")), altered, "{column}");
    }
    for (column, bytes) in [("pins", MAX_PINS), ("sections", 1024)] {
        let of_length = |bytes| {
            let (folder, mut writer) = after(&format!(
                "UPDATE model_revision SET {column} = {column} || printf('%*c', {bytes} - length({column}), ' ') \
                 WHERE number = 3"
            ));
            if column == "sections" {
                let other = Connection::open(folder.file()).unwrap();
                let list = "SELECT sections FROM model_revision WHERE number = 3";
                let list: String = other.query_row(list, [], |row| row.get(0)).unwrap();
                let set = "UPDATE model_revision SET digest = ? WHERE number = 3";
                other
                    .execute(set, [Digest::of(list.as_bytes()).as_bytes()])
                    .unwrap();
            }
            digest_record_again(&folder, 3);
            head_of(&mut writer)
        };
        assert!(of_length(bytes).is_ok(), "{column}");
        assert_eq!(of_length(bytes + 1), altered, "{column}");
    }
}

#[test]
fn an_older_revision_that_is_altered_is_told_from_one_that_never_was() {
    let gone = "DELETE FROM model_revision WHERE number = 2";
    let other = "UPDATE model_revision SET summary = 'x' WHERE number = 2";
    for (does, part) in [(gone, Part::Row), (other, Part::Record)] {
        let (_folder, mut writer) = after(does);
        let revision = 2;
        let altered = Err(Unreadable::Altered { revision, part });
        assert_eq!(read_of(&mut writer, 2), altered, "{does}");
        assert!(read_of(&mut writer, 1).is_ok());
        assert!(head_of(&mut writer).is_ok());
        let missing = Err(Unreadable::NeverPublished(4));
        assert_eq!(read_of(&mut writer, 4), missing);
    }
}

/// Somebody who works out the digest of the record again, and not the one that records cite.
#[test]
fn a_revision_whose_digest_is_not_that_of_its_list_is_altered() {
    let of_first = "(SELECT digest FROM model_revision WHERE number = 1)";
    let (folder, mut writer) = after(&format!(
        "UPDATE model_revision SET digest = {of_first} WHERE number = 3"
    ));
    for number in [2, 3] {
        digest_record_again(&folder, number);
    }
    // It is worked out as the node does it.
    assert!(read_of(&mut writer, 2).is_ok());
    let (revision, part) = (3, Part::Record);
    let altered = Unreadable::Altered { revision, part };
    assert_eq!(head_of(&mut writer), Err(altered));
}

/// Only the revisions that have the altered document are.
#[test]
fn a_document_that_two_revisions_share_is_altered_in_both() {
    let fan = r#"{"point":{"pt_1":{"name":"Fan"}}}"#;
    // The second is as long as the right one.
    for other in ["{}", r#"{"point":{"pt_1":{"name":"Fun"}}}"#] {
        let (_folder, mut writer) = after(&format!(
            "UPDATE model_section_document SET document = '{other}' WHERE document = '{fan}'"
        ));
        let part = Part::Section(Section::Drivers);
        for revision in [1, 2] {
            let altered = Err(Unreadable::Altered { revision, part });
            assert_eq!(read_of(&mut writer, revision), altered);
        }
        assert!(head_of(&mut writer).is_ok());
        // The section cannot go back to it: another text has its digest, and nothing is written over.
        let again = publish_on(&mut writer, Some(3), &[point("Fan")]);
        assert_eq!(again, refused(NotPublished::OtherContent(Section::Drivers)));
        assert!(head_of(&mut writer).is_ok());
    }
}

/// A number that nobody gets to by publishing.
#[test]
fn a_head_with_the_last_number_there_is_takes_no_other() {
    let last = i64::MAX;
    let (folder, mut writer) = after(&format!(
        "UPDATE model_revision SET number = {last} WHERE number = 3; UPDATE sqlite_sequence SET seq = {last}"
    ));
    digest_record_again(&folder, last);
    let revision = last.unsigned_abs();
    assert_eq!(
        head_of(&mut writer).unwrap().unwrap().digests.revision(),
        revision
    );
    let part = Part::Record;
    let altered = Unreadable::Altered { revision, part };
    let next = publish_on(&mut writer, Some(revision), &[]);
    assert_eq!(next, refused(altered.into()));
}
