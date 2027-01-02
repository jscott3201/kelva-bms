//! A part that is named under a number above that of the head: the revision that gets the number would take it for its own.

use super::*;
use crate::publish::tests::willing;
use crate::publish::{PublishedBy, Refused, Request};

/// What was done by hand, the row that it has made, and how a refusal names it.
type Case<'a> = (
    u64,
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<(Section, PartName)>,
);

#[test]
fn a_part_under_a_number_above_the_head_refuses_every_publish_and_no_reader_of_the_head() {
    let of = |key: &str| Some((Section::Drivers, part_of(key)));
    let text = point(&pt(1), "Heater");
    let text = Some(&text[..]);
    let [one, third] = [1, 3].map(|it| part_of(&pt(it)).to_string());
    let cases: [Case<'_>; 9] = [
        (5, "drivers", &one, text, of(&pt(1))),
        (5, "drivers", &one, None, of(&pt(1))),
        // Not only the next one, and a part that the head does not have.
        (6, "drivers", &third, text, of(&pt(3))),
        (i64::MAX as u64, "drivers", &third, None, of(&pt(3))),
        (
            5,
            "settings",
            "_",
            None,
            Some((Section::Settings, PartName::WITHOUT_ID)),
        ),
        // A row that no reader could name.
        (5, "drivers", "u1", text, None),
        (5, "drivers", "", None, None),
        (5, "motors", &one, text, None),
        (5, "", &one, None, None),
    ];
    let as_published = site();
    let revisions = |site: &mut Site| [1, 2, 3, 4].map(|it| read(&mut site.writer, it).unwrap());
    for (number, section, name, text, part) in cases {
        let mut site = as_published.copy();
        let before = revisions(&mut site);
        Hand::of(&site.folder).names(number, section, name, text);
        assert!(revisions(&mut site) == before, "{number} {section} {name}");
        let stored = everything(&site.folder);
        let later = NotPublished::NamedLater {
            revision: number,
            part,
        };
        for sections in [vec![], vec![drivers([(pt(1), "Heater")])]] {
            let next = publish_on(&mut site.writer, Some(4), &sections);
            assert_eq!(next, refused(later.clone()), "{section} {name}");
        }
        assert_eq!(everything(&site.folder), stored);
    }
}

#[test]
fn the_first_of_several_is_named() {
    let mut site = site();
    let hand = Hand::of(&site.folder);
    for (number, section, name) in [
        (6, "access", "00"),
        (5, "drivers", "a0"),
        (5, "access", "zz"),
    ] {
        hand.names(number, section, name, None);
    }
    let part = Some((Section::Drivers, "a0".parse().unwrap()));
    let later = NotPublished::NamedLater { revision: 5, part };
    let says = "the node store has the part a0 of the section drivers under the site revision 5, which nobody has \
         published: it was altered";
    assert_eq!(later.to_string(), says);
    assert_eq!(publish_on(&mut site.writer, Some(4), &[]), refused(later));
}

/// Also under a number that no revision can have, and when only the table or only one of the indexes that somebody reads by has
/// the row: the revision 1 would be stored beside it, and nobody could read it.
#[test]
fn a_part_that_is_named_before_the_first_revision_refuses_it() {
    let long = "s".repeat(33);
    let of_access = Some((Section::Access, PartName::WITHOUT_ID));
    for (number, section, part, digest, named) in [
        (1, "access", "_", "NULL", (1, of_access)),
        (7, "access", "_", "zeroblob(32)", (7, of_access)),
        (0, "access", "_", "NULL", (0, of_access)),
        (-3, "access", "_", "zeroblob(32)", (0, of_access)),
        // No number is below this one.
        (i64::MIN, "access", "_", "NULL", (1, None)),
        (1, "drivers", "zzz", "NULL", (1, None)),
        (7, &*long, "_", "NULL", (7, None)),
    ] {
        let row = format!("({number}, '{section}', '{part}', {digest})");
        let puts = format!("INSERT INTO model_revision_part VALUES {row}");
        for alone_in in ["", "the table", "by_part", "by_revision"] {
            let mut site = Site::empty();
            let hand = Hand::of(&site.folder);
            if alone_in == "the table" {
                hand.does_beside("by_%", &puts);
            } else {
                hand.does(&puts);
            }
            if alone_in.starts_with("by") {
                hand.does_beside(alone_in, "DELETE FROM model_revision_part");
            }
            assert_eq!(site.writer.read(revision::head), Ok(None));
            let stored = everything(&site.folder);
            let (revision, part) = if alone_in.is_empty() {
                named
            } else {
                (1, None)
            };
            let later = NotPublished::NamedLater { revision, part };
            let first = publish_on(&mut site.writer, None, &[access(None)]);
            assert_eq!(first, refused(later), "{row} {alone_in}");
            assert_eq!(everything(&site.folder), stored);
        }
    }
}

/// The section has nothing in it, so nobody who reads the head looks for a part there. The next revision that puts something
/// into it would have both.
#[test]
fn a_part_under_an_old_number_of_an_empty_section_refuses_the_publish() {
    for number in [1, 4] {
        let mut site = site();
        let text = r#"{"setting":{"site":{"value":"UTC"}}}"#;
        let before = read(&mut site.writer, 4);
        let hand = Hand::of(&site.folder);
        hand.names(number, "settings", "_", Some(text));
        let stored = everything(&site.folder);
        let next = publish_on(&mut site.writer, Some(4), &[]);
        let part = Part::EmptySection(Section::Settings);
        let altered = Unreadable::Altered { revision: 4, part };
        assert_eq!(next, refused(altered.into()));
        assert_eq!(everything(&site.folder), stored);
        // Somebody who reads the head is told only when it says something else of what it has changed.
        assert_eq!(read(&mut site.writer, 4) == before, number == 1);
    }
}

/// A person gets there with a draft, and nothing of it is stored.
#[test]
fn a_draft_is_not_published_beside_a_part_under_a_later_number() {
    let mut site = Site::empty();
    let first = drivers([(pt(1), "Fan")]);
    publish_on(&mut site.writer, None, &[first]).unwrap();
    let draft = site.open(1);
    let draft = site.change(draft, &json!([["point", pt(1), { "name": "Heater" }]]));
    let publisher = willing(&site);
    let planned = publisher.plan(draft.id).unwrap();
    let name = part_of(&pt(3)).to_string();
    Hand::of(&site.folder).names(2, "drivers", &name, None);
    let before = site.everything();
    let request = Request {
        plan: planned.plan.token,
        by: PublishedBy::Actor(&site.by().actor),
        summary: "A fan renamed",
        operation: None,
    };
    let refused = publisher.publish(&request).map(drop);
    let part = Some((Section::Drivers, part_of(&pt(3))));
    let later = NotPublished::NamedLater { revision: 2, part };
    assert_eq!(refused, Err(Refused::Revision(later)));
    assert_eq!(site.everything(), before);
}
