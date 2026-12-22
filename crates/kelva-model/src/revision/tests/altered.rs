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
            "UPDATE model_revision SET number = 9 WHERE number = 3".to_owned(),
            9,
            Part::Record,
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
        let next = publish_on(&mut writer, Some(revision), &[point("Exhaust fan")]);
        if part != access {
            assert_eq!(next, refused(altered.into()), "{does}");
            continue;
        }
        // The section is as unreadable in the next revision, until it has another document.
        assert_eq!(next.unwrap().revision(), 4);
        let revision = 4;
        let altered = Unreadable::Altered { revision, part };
        assert_eq!(head_of(&mut writer), Err(altered), "{does}");
        publish_on(&mut writer, Some(4), &[grant("write")]).unwrap();
        let head = head_of(&mut writer).unwrap().unwrap();
        assert_eq!(head.document(Section::Access), &grant("write"));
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
    let columns = "SELECT json_array(number, published_utc_us, publisher, summary, node_version, pins, \
         sections, lower(hex(digest))) FROM model_revision WHERE number = ?";
    let other = Connection::open(folder.file()).unwrap();
    let digest_of_record = |number| {
        let columns: String = other
            .query_row(columns, [number], |row| row.get(0))
            .unwrap();
        Digest::of(columns.as_bytes())
    };
    let set = "UPDATE model_revision SET record_digest = ? WHERE number = ?";
    for number in [2, 3] {
        let row = (digest_of_record(number).as_bytes().to_owned(), number);
        assert_eq!(other.execute(set, row), Ok(1));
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
    let (_folder, mut writer) = after(&format!(
        "UPDATE model_section_document SET document = '{{}}' WHERE document = '{fan}'"
    ));
    let part = Part::Section(Section::Drivers);
    for revision in [1, 2] {
        let altered = Err(Unreadable::Altered { revision, part });
        assert_eq!(read_of(&mut writer, revision), altered);
    }
    assert!(head_of(&mut writer).is_ok());
    // Its digest is there, and the text under it is another one.
    let again = publish_on(&mut writer, Some(3), &[point("Fan")]);
    assert_eq!(again, refused(NotPublished::OtherContent(Section::Drivers)));
    assert!(head_of(&mut writer).is_ok());
}

/// A number that nobody gets to by publishing.
#[test]
fn a_head_with_the_last_number_there_is_takes_no_other() {
    let last = i64::MAX;
    let (_folder, mut writer) = after(&format!(
        "UPDATE model_revision SET number = {last} WHERE number = 3"
    ));
    let revision = last.unsigned_abs();
    let part = Part::Record;
    let altered = Unreadable::Altered { revision, part };
    let next = publish_on(&mut writer, Some(revision), &[]);
    assert_eq!(next, refused(altered.into()));
}
