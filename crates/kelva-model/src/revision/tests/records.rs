//! The records of the revisions, one by one and in pages, which say nothing of any section.

use super::*;

/// The numbers of a page.
fn numbers(page: &[RevisionRecord]) -> Vec<u64> {
    page.iter()
        .map(|record| record.digests.revision())
        .collect()
}

fn page_of(
    writer: &mut Writer,
    older_than: Option<u64>,
    most: usize,
) -> Result<Vec<RevisionRecord>, Unreadable> {
    writer.read(|moment| page(moment, older_than, most))
}

fn rename(writer: &mut Writer, base: u64) {
    let sections = [point(&format!("Fan {base}"))];
    publish_on(writer, Some(base), &sections).unwrap();
}

#[test]
fn a_record_says_of_a_revision_what_the_whole_one_does() {
    let (_folder, mut writer) = site();
    let same = |record: &RevisionRecord, revision: &Revision| {
        assert_eq!(record.digests, revision.digests);
        assert_eq!(record.published_at, revision.published_at);
        assert_eq!(record.publisher, revision.publisher);
        assert_eq!(record.summary, revision.summary);
        assert_eq!(record.checked_by, revision.checked_by);
    };
    let all = page_of(&mut writer, None, 10).unwrap();
    assert_eq!(numbers(&all), [3, 2, 1]);
    for record in &all {
        let number = record.digests.revision();
        same(record, &read_of(&mut writer, number).unwrap());
        let alone = writer.read(|moment| read_record(moment, number));
        assert_eq!(alone.as_ref(), Ok(record));
    }
    let head = writer.read(head_record);
    assert_eq!(head, Ok(Some(all[0].clone())));
}

/// It goes into the log. Who published it, what they wrote and what the sections say do not.
#[test]
fn a_debug_form_shows_what_names_a_revision_and_nothing_that_somebody_wrote() {
    let (_folder, mut writer) = site();
    let head = head_of(&mut writer).unwrap().unwrap();
    let record = writer.read(head_record).unwrap().unwrap();
    let checked_by = build();
    let base = base_of(&mut writer, Some(3)).unwrap();
    let publication = Publication {
        base: &base,
        at_utc_us: micros(Clock::system().now().civil()),
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "Supply fan renamed",
        checked_by: &checked_by,
        sections: &[point("Supply fan")],
    };
    assert_eq!(head.publisher, *publication.publisher);
    assert_eq!(record.summary, publication.summary);
    let named = [
        (format!("{head:?}"), "revision: 3"),
        (format!("{record:?}"), "revision: 3"),
        (
            format!("{publication:?}"),
            "base: Some(Digests { revision: 3",
        ),
    ];
    for (shown, name) in named {
        assert!(shown.contains(name), "{shown}");
        assert!(shown.contains("0.2.0"), "{shown}");
        assert!(!shown.contains("Meyer"), "{shown}");
        assert!(!shown.contains("fan"), "{shown}");
    }
}

#[test]
fn a_site_without_a_revision_has_no_record_and_an_empty_page() {
    let folder = Folder::new();
    let mut writer = writer(&folder);
    assert_eq!(writer.read(head_record), Ok(None));
    for older_than in [None, Some(0), Some(1), Some(u64::MAX)] {
        assert_eq!(page_of(&mut writer, older_than, 10), Ok(Vec::new()));
    }
    let first = writer.read(|moment| read_record(moment, 1));
    assert_eq!(first, Err(Unreadable::NeverPublished(1)));
}

/// The documents are altered, and then there is none left.
#[test]
fn no_document_is_read_for_a_record_or_a_page() {
    let (folder, mut writer) = site();
    let all = page_of(&mut writer, None, 10);
    let head = writer.read(head_record);
    for does in [
        "UPDATE model_section_document SET document = 'nothing'",
        "DELETE FROM model_section_document",
    ] {
        by_hand(
            &folder,
            &format!("PRAGMA ignore_check_constraints = ON; {does}"),
        );
        assert!(matches!(
            read_of(&mut writer, 3),
            Err(Unreadable::Altered { revision: 3, .. })
        ));
        assert_eq!(page_of(&mut writer, None, 10), all, "{does}");
        assert_eq!(writer.read(head_record), head, "{does}");
        let last = head.clone().unwrap().unwrap();
        assert_eq!(writer.read(|moment| read_record(moment, 3)), Ok(last));
    }
}

#[test]
fn pages_neither_miss_nor_repeat_a_revision_that_is_published_between_them() {
    let (_folder, mut writer) = site();
    for base in 3..7 {
        rename(&mut writer, base);
    }
    let (mut seen, mut older_than) = (Vec::new(), None);
    let mut head = 7;
    // Seven revisions are four pages.
    for _ in 0..4 {
        let page = page_of(&mut writer, older_than, 2).unwrap();
        seen.extend(numbers(&page));
        older_than = seen.last().copied();
        // Two at a time, so that a page by its place in the list would show a whole page again.
        for _ in 0..2 {
            rename(&mut writer, head);
            head += 1;
        }
    }
    assert_eq!(seen, [7, 6, 5, 4, 3, 2, 1]);
    // The ones that came meanwhile are before the first page, and a new start has them.
    let newest = page_of(&mut writer, None, 100).unwrap();
    assert_eq!(numbers(&newest), (1..=head).rev().collect::<Vec<_>>());
}

#[test]
fn a_page_ends_at_the_first_revision_and_has_no_more_than_was_asked_for() {
    let (_folder, mut writer) = site();
    for (older_than, most, expected) in [
        (None, 0, &[] as &[u64]),
        (None, 1, &[3]),
        (None, 2, &[3, 2]),
        (None, 3, &[3, 2, 1]),
        (None, usize::MAX, &[3, 2, 1]),
        (Some(0), 10, &[]),
        (Some(1), 10, &[]),
        (Some(2), 10, &[1]),
        (Some(3), 1, &[2]),
        // Nothing is newer than the head, whatever somebody asks for.
        (Some(4), 1, &[3]),
        (Some(u64::MAX), 10, &[3, 2, 1]),
    ] {
        let page = page_of(&mut writer, older_than, most).unwrap();
        assert_eq!(numbers(&page), expected, "{older_than:?}, {most}");
    }
}

#[test]
fn a_page_has_at_most_a_hundred_revisions() {
    let (_folder, mut writer) = site();
    for base in 3..=LONGEST_PAGE as u64 {
        rename(&mut writer, base);
    }
    for most in [LONGEST_PAGE, LONGEST_PAGE + 1, usize::MAX] {
        let page = page_of(&mut writer, None, most).unwrap();
        let expected: Vec<_> = (2..=LONGEST_PAGE as u64 + 1).rev().collect();
        assert_eq!(numbers(&page), expected);
    }
    let rest = page_of(&mut writer, Some(2), LONGEST_PAGE).unwrap();
    assert_eq!(numbers(&rest), [1]);
}

/// One that left something out would look like a whole one.
#[test]
fn a_page_with_a_revision_that_is_altered_or_gone_is_an_error() {
    for (does, revision, part) in [
        (
            "UPDATE model_revision SET publisher = 'somebody else' WHERE number = 2",
            2,
            Part::Record,
        ),
        (
            "UPDATE model_revision SET sections = '{}' WHERE number = 1",
            1,
            Part::Record,
        ),
        ("DELETE FROM model_revision WHERE number = 2", 2, Part::Row),
        ("DELETE FROM model_revision WHERE number = 3", 3, Part::Row),
    ] {
        let (folder, mut writer) = site();
        by_hand(
            &folder,
            &format!("PRAGMA ignore_check_constraints = ON; {does}"),
        );
        let altered = Unreadable::Altered { revision, part };
        let page = page_of(&mut writer, None, 10);
        assert_eq!(page, Err(altered.clone()), "{does}");
        let alone = writer.read(|moment| read_record(moment, revision));
        assert_eq!(alone, Err(altered), "{does}");
    }
    // A page without it is whole.
    let (folder, mut writer) = site();
    by_hand(&folder, "DELETE FROM model_revision WHERE number = 1");
    let page = page_of(&mut writer, None, 2).unwrap();
    assert_eq!(numbers(&page), [3, 2]);
}
