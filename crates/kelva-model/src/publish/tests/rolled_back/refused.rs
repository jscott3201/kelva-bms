//! What no draft can hold and what nobody can read refuses a rollback before a draft is opened.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::document::SectionDocument;
use crate::draft::{
    Bound, LARGEST_CALL, LARGEST_DRAFT, LONGEST_ROW, MOST_IN_A_DRAFT, NotAChange,
    filling::NotFilled,
};
use crate::load::{beside_the_fields, weight};
use crate::plan::plan_of;
use crate::plan::tests::size::section;
use crate::record::{FieldRefused, ROLE};
use crate::revision::Part;
use crate::revision::tests::by_hand;
use crate::rollback::{NotReversed, Reverse, reverse_of};
use crate::section::Section;
use crate::tests::declared::{MEANING, POINT};

/// That nothing was worked out for this reason.
pub(super) fn not_reversed(why: impl Into<NotReversed>) -> NotRolledBack {
    NotRolledBack::NotReversed(why.into())
}

#[test]
fn revisions_that_are_not_there_or_in_no_order_are_not_rolled_back() {
    let never = |last| not_reversed(Unreadable::NeverPublished(last));
    let not_in_order = |first, last| not_reversed(DraftRefused::NotInOrder { first, last });
    for (revisions, first, last, expected) in [
        (2, 0, 0, not_in_order(0, 0)),
        (2, 0, 1, not_in_order(0, 1)),
        (2, 2, 1, not_in_order(2, 1)),
        (2, 1, 3, never(3)),
        (2, 3, 3, never(3)),
        (2, u64::MAX, u64::MAX, never(u64::MAX)),
        (0, 1, 1, never(1)),
    ] {
        let mut node = Node::after(&two_revisions()[..revisions]);
        let before = node.site.everything();
        let refused = node.rolls_back(first, last);
        assert_eq!(refused, Err(expected), "{first} to {last}");
        assert_eq!(node.site.everything(), before, "{first} to {last}");
    }
}

/// Any of the three that are compared, and one between the last of them and the head, which could have changed a row.
#[test]
fn a_revision_that_somebody_has_altered_refuses_the_rollback() {
    let summary = |number| {
        let sets = "UPDATE model_revision SET summary = 'Fans' WHERE number";
        (format!("{sets} = {number}"), number, Part::Record)
    };
    let drivers = |name, number| {
        let sets = "UPDATE model_section_part SET document = replace(document, 'Fan";
        let does = format!("{sets} {name}', 'Fan') WHERE document LIKE '%Fan {name}\"%'");
        let part = pt(1)[27..].parse().unwrap();
        (does, number, Part::OfSection(Section::Drivers, part))
    };
    let renames = |name: u8| json!([point(1, &format!("Fan {name}"))]);
    let of_three = [1, 2, 4].map(|number| drivers(number, number));
    let cases = (1..5).map(summary).chain(of_three);
    for (does, revision, part) in cases {
        let mut node = Node::after(&[1, 2, 3, 4].map(renames));
        by_hand(&node.site.folder, &does);
        let before = node.site.everything();
        let altered = not_reversed(Unreadable::Altered { revision, part });
        assert_eq!(node.rolls_back(2, 2), Err(altered), "{does}");
        assert_eq!(node.site.everything(), before, "{does}");
    }
}

/// The connection has ended and the file is away, so the reading does not even begin. A table is away in the other cases.
#[test]
fn a_store_that_cannot_be_read_refuses_the_rollback() {
    let revisions = [&two_revisions()[..], &[json!([point(1, "Fan 3")])]].concat();
    let mut node = Node::after(&revisions);
    let before = node.site.everything();
    let ends = || {
        let mut store = node.publisher.store();
        store.read(|_| -> Result<(), StoreError> { panic!("this ends the connection") })
    };
    assert!(catch_unwind(AssertUnwindSafe(ends)).is_err());
    let here = node.site.folder.file();
    let away = here.with_extension("away");
    fs::rename(&here, &away).unwrap();
    let refused = node.rolls_back(2, 2);
    fs::rename(&away, &here).unwrap();
    let gone = DraftRefused::Store(StoreError::NotOpen(Box::new(StoreError::Gone)));
    assert_eq!(refused, Err(not_reversed(gone)));
    assert_eq!(node.site.everything(), before);

    let no_table = |table| StoreError::Sqlite(format!("no such table: {table}"));
    let of_a_revision = |table| Unreadable::Store(no_table(table)).into();
    let of_a_draft = StoreError::OtherShape("model_draft").into();
    for (table, why) in [
        ("model_revision", of_a_revision("model_revision")),
        ("model_section_part", of_a_revision("model_section_part")),
        ("model_draft", of_a_draft),
    ] {
        let node = Node::after(&revisions);
        let renames = |from: &str, to: &str| {
            let sql = format!("PRAGMA legacy_alter_table = ON; ALTER TABLE {from} RENAME TO {to}");
            by_hand(&node.site.folder, &sql);
        };
        renames(table, "away");
        let (draft, by) = (id(100), node.site.by().actor);
        let refused = roll_back(&node.publisher, &by, draft, 2, 2);
        renames("away", table);
        let why: DraftRefused = why;
        assert_eq!(refused, Err(not_reversed(why)));
        assert_eq!(node.site.everything(), before);
    }
}

/// The draft is not opened, so nothing is left. Another draft that has the id already stays as it is.
#[test]
fn a_draft_that_cannot_be_opened_leaves_nothing() {
    let node = Node::after(&two_revisions());
    let (before, by) = (node.site.everything(), node.site.by().actor);
    let what = RollBack {
        first: 2,
        last: 2,
        draft: id(100),
        title: "Fans as before",
        by: &by,
        source: Source::Workspace,
        operation: None,
    };
    let (title, draft) = ("Fans\nas before", id(1));
    for (what, why) in [
        (RollBack { title, ..what }, DraftRefused::Title),
        (RollBack { draft, ..what }, DraftRefused::IdTaken(draft)),
    ] {
        let (why, left) = (ChangeError::NotStored(why), None);
        let refused = NotRolledBack::NotFilled {
            why: NotFilled { why, left },
            left_out: Vec::new(),
        };
        assert_eq!(node.publisher.roll_back(&what), Err(refused));
        assert_eq!(node.site.everything(), before);
    }
}

/// Points of which this build knows no more than the name.
const NAME_ONLY: Record = Record {
    fields: POINT.fields.split_at(1).0,
    ..POINT
};

/// An older revision has a record or a field that this build does not know. A rollback that would have to bring it back or
/// to take it away is refused, and another one is not.
#[test]
fn a_row_that_this_build_does_not_know_cannot_go_back() {
    const WITHOUT_ROLES: &[Record] = &[POINT, MEANING];
    const WITHOUT_UNITS: &[Record] = &[NAME_ONLY, MEANING, ROLE];
    // It is known, and belongs to another section now.
    const ELSEWHERE: &[Record] = &[
        POINT,
        MEANING,
        Record {
            section: Section::Command,
            ..ROLE
        },
    ];
    let unit = |name| json!(["point", pt(1), { "name": name, "unit": "PERCENT" }]);
    let revisions = [
        json!([unit("Fan"), role("operator", "read")]),
        json!([point(1, "Fan")]),
        json!([["role", "operator", null]]),
        json!([point(2, "Pump")]),
    ];
    let no_role = NotAChange::NoSuchRecord("role".to_owned());
    let no_unit = NotAChange::Field(FieldRefused::NotDeclared {
        record: "point",
        field: "unit".to_owned(),
    });
    let row = |record: &str, key: &str| left(record, key, 0).row;
    for (declared, revision, expected) in [
        (
            WITHOUT_ROLES,
            3,
            Some((row("role", "operator"), no_role.clone())),
        ),
        (ELSEWHERE, 3, Some((row("role", "operator"), no_role))),
        (WITHOUT_UNITS, 2, Some((row("point", &pt(1)), no_unit))),
        (WITHOUT_ROLES, 4, None),
        (WITHOUT_UNITS, 4, None),
    ] {
        let mut node = Node::after(&revisions);
        node.publisher.rules.declared = declared;
        let before = node.site.everything();
        let back = node.rolls_back(revision, revision);
        let Some((row, why)) = expected else {
            assert!(back.unwrap().draft.is_some());
            continue;
        };
        assert_eq!(back, Err(not_reversed(NotReversed::Row { row, why })));
        assert_eq!(node.site.everything(), before);
    }
}

/// A site in which each of these was published without a draft, one after the other.
fn published(revisions: &[&[SectionDocument]]) -> Node {
    let mut node = Node::after(&[]);
    for (base, sections) in (0..).zip(revisions) {
        let base = Some(base).filter(|base| *base > 0);
        publish_on(&mut node.site.writer, base, sections).unwrap();
    }
    node
}

fn points(count: usize, row: &str) -> SectionDocument {
    section(Section::Drivers, "point", count, row)
}

fn reversed(node: &mut Node, heaviest_load: usize, first: u64) -> Result<Reverse, NotReversed> {
    let rules = Rules {
        heaviest_load,
        ..RULES
    };
    let writer = &mut node.site.writer;
    writer.read(|moment| reverse_of(&rules, moment, first, first))
}

const NO_LIMIT: usize = usize::MAX;

/// What [`reversed`] says when so many bytes are too many.
const fn too_large(by: usize) -> NotReversed {
    let of_several = false;
    NotReversed::TooLarge { by, of_several }
}

fn too_much(bound: Bound) -> NotReversed {
    DraftRefused::TooMuch(bound).into()
}

#[test]
fn a_rollback_of_more_rows_than_a_draft_can_have_is_refused() {
    let row = r#"{"name":"Fan"}"#;
    for (count, expected) in [
        (MOST_IN_A_DRAFT, None),
        (MOST_IN_A_DRAFT + 1, Some(too_much(Bound::ChangesInADraft))),
    ] {
        let mut node = published(&[&[points(count, row)]]);
        assert_eq!(reversed(&mut node, NO_LIMIT, 1).err(), expected);
    }
}

/// How long the key of a row of [`points`] is.
const KEY: usize = 29;

fn name_of(length: usize, letter: &str) -> String {
    format!(r#"{{"name":"{}"}}"#, letter.repeat(length))
}

/// Points, and roles that are like them.
const NAMED_ROLES: &[Record] = &[
    POINT,
    Record {
        name: ROLE.name,
        section: ROLE.section,
        ..POINT
    },
];

/// What a row counts is its key, what is there now and what comes back.
#[test]
fn a_rollback_of_more_bytes_than_a_draft_can_have_is_refused() {
    let [old, new] = ["o", "n"].map(|letter| name_of(30_000, letter));
    let most = LARGEST_DRAFT / (KEY + old.len() + new.len());
    for (count, expected) in [
        (most, None),
        (most + 1, Some(too_much(Bound::BytesInADraft))),
    ] {
        // No section has room for all of it.
        let of = |row: &str| {
            let half = count / 2;
            let role = section(Section::Access, "role", count - half, row);
            [points(half, row), role]
        };
        let rules = Rules {
            declared: NAMED_ROLES,
            heaviest_load: NO_LIMIT,
            ..RULES
        };
        let mut node = published(&[&of(&old), &of(&new)]);
        let writer = &mut node.site.writer;
        let reverse = writer.read(|moment| reverse_of(&rules, moment, 2, 2));
        assert_eq!(reverse.err(), expected);
    }
}

/// A row that comes back is at most as long as one that a draft can bring, and together with the one that is there it fits
/// into one call. One that just fits goes back.
#[test]
fn a_row_that_is_too_long_for_a_draft_cannot_go_back() {
    let short = r#"{"name":"F"}"#;
    let around = name_of(0, "").len();
    let there = LARGEST_CALL - KEY - short.len() - around;
    for (was, is, fits) in [
        (LONGEST_ROW - around, 1, true),
        (LONGEST_ROW - around + 1, 1, false),
        (1, there, true),
        (1, there + 1, false),
    ] {
        let [was, is] = [was, is].map(|length| points(1, &name_of(length, "F")));
        let mut node = published(&[&[was], &[is]]);
        let back = node.rolls_back(2, 2);
        if fits {
            assert!(back.unwrap().draft.is_some());
            continue;
        }
        let row = left("point", &format!("pt_{:026}", 0), 0).row;
        let why = NotAChange::TooLong;
        assert_eq!(back, Err(not_reversed(NotReversed::Row { row, why })));
        assert_eq!(node.site.entries(), []);
    }
}

/// What is rolled back is small, and the rest of the site is heavy. The smallest limit with which it is worked out is the
/// smallest one with which the draft is planned.
#[test]
fn a_rollback_that_no_plan_would_have_room_for_is_refused_before_a_draft_is_opened() {
    let roles = section(Section::Access, "role", 3_000, r#"{"rights":["read"]}"#);
    let [old, new] = ["Fan", "Blower"].map(|name| points(1, &json!({ "name": name }).to_string()));
    let mut node = published(&[&[old, roles], &[new]]);
    let whole = node.rolls_back(2, 2).unwrap().draft.unwrap();
    let writer = &mut node.site.writer;
    let load = writer.read(|moment| {
        let base = revision::Base::read(moment)?.weight_with(&[]);
        Ok::<_, DraftRefused>(base + draft::texts(moment, whole.id)?.weight())
    });
    let load = load.unwrap();
    for (heaviest_load, by) in [(load, None), (load - 1, Some(1)), (load - 700, Some(700))] {
        let rules = Rules {
            heaviest_load,
            ..RULES
        };
        let planned = node
            .site
            .writer
            .read(|moment| plan_of(&rules, moment, whole.id));
        assert_eq!(planned.err(), by.map(|by| PlanRefused::TooLarge { by }));
        let refused = reversed(&mut node, heaviest_load, 2).err();
        assert_eq!(refused, by.map(too_large));
    }
    let entries = node.site.entries().len();
    node.publisher.rules.heaviest_load = load - 700;
    let refused = node.rolls_back(2, 2).unwrap_err();
    assert_eq!(refused, not_reversed(too_large(700)));
    assert_eq!(node.site.entries().len(), entries);
    let text = "nothing is rolled back: the site configuration and what is to go back are 0.1 MB too large for one \
                rollback. ";
    let one = "This site revision cannot be rolled back as a whole. Edit the rows that are to be as before, in more \
               than one draft if need be";
    assert_eq!(refused.to_string(), format!("{text}{one}"));
    // Whoever wants several can begin with fewer.
    let refused = node.rolls_back(1, 2).unwrap_err().to_string();
    let several = "Roll fewer site revisions back at a time, the last ones first";
    assert!(refused.ends_with(several), "{refused}");
}

/// Two sections, with 200 rows each. One row has this name in both.
fn two_sections(name: &str) -> Vec<SectionDocument> {
    let row = |number| if number == 0 { name } else { "Fan" };
    let rows = |record: &str, field: &str| {
        let rows = (0..200).map(|number| (pt(number), json!({ field: row(number) })));
        json!({ record: Value::Object(rows.collect()) })
    };
    let mut both = fields(rows("point", "name"));
    both.append(&mut fields(rows("point_meaning", "class")));
    documents(&Value::Object(both))
}

/// Every row differs, so all of them are kept while the head is read, and that is the most there is at a time.
#[test]
fn the_rows_that_differ_are_counted_while_the_head_is_read() {
    const COUNT: usize = 200;
    let rows = ["Fan 1", "Fan 2", "Fan 3"].map(|name| json!({ "name": name }).to_string());
    let [first, second, third] = rows.each_ref().map(|row| points(COUNT, row));
    let head = third.weight();
    let mut node = published(&[&[first], &[second], &[third]]);
    let each = beside_the_fields(&"k".repeat(KEY)) + weight(&rows[0]) + weight(&rows[1]);
    let most = COUNT * each + head;
    let left_out = reversed(&mut node, most, 2).map(|it| it.left_out.len());
    assert_eq!(left_out, Ok(COUNT));
    assert_eq!(reversed(&mut node, most - 1, 2).err(), Some(too_large(1)));
}

/// What stays in memory of a row that is left out: its name and two digests, however long the row is.
fn weight_of_left_out() -> usize {
    beside_the_fields(&pt(0))
}

/// There is room for two versions of a section, and not for a third one or for anything else that is done with, but for what
/// the section before has left.
#[test]
fn no_more_than_two_versions_of_a_section_are_in_memory() {
    let revisions = ["Fan 1", "Fan 2", "Fan 3"].map(two_sections);
    let mut node = published(&revisions.each_ref().map(|it| &it[..]));
    let two = |section| {
        let versions = revisions[..2].iter().flatten();
        let versions = versions.filter(|it| it.section() == section);
        versions.map(SectionDocument::weight).sum::<usize>()
    };
    let most = two(Section::Model).max(two(Section::Drivers) + weight_of_left_out());
    assert_eq!(reversed(&mut node, most, 2).err(), None);
    let refused = reversed(&mut node, most - 1, 2).err();
    assert_eq!(refused, Some(too_large(1)));
}

/// The revision in the middle was published without a draft, so its section is read. It is counted before that like all
/// others.
#[test]
fn a_section_that_is_read_for_the_last_change_of_a_row_is_counted_too() {
    let small = |name: &str| documents(&json!({ "point": { pt(0): named(name) } }));
    let large = two_sections("Fan 3");
    let revisions = [small("Fan 1"), small("Fan 2"), large, small("Fan 4")];
    let mut node = published(&revisions.each_ref().map(|it| &it[..]));
    let points = revisions[2]
        .iter()
        .find(|it| it.section() == Section::Drivers);
    let most = points.unwrap().weight() + weight_of_left_out();
    let reverse = reversed(&mut node, most, 2);
    assert_eq!(
        reverse.map(|it| it.left_out),
        Ok(vec![super::left("point", &pt(0), 4)])
    );
    let refused = reversed(&mut node, most - 1, 2).err();
    assert_eq!(refused, Some(too_large(1)));
}

/// What a person reads who has asked for it.
#[test]
fn a_refusal_says_that_nothing_is_rolled_back_and_why() {
    let row = left("point", &pt(1), 0).row;
    let why = NotAChange::NoSuchRecord("role".to_owned());
    let reason = why.to_string();
    let not_in_order = DraftRefused::NotInOrder { first: 3, last: 2 };
    let text = |why: NotRolledBack| why.to_string();
    assert_eq!(
        text(not_reversed(NotReversed::Row { row, why })),
        format!(
            "nothing is rolled back: point \"{}\" cannot go back: {reason}",
            pt(1)
        )
    );
    let row = left("point", &pt(1), 0).row;
    assert_eq!(
        text(not_reversed(NotReversed::NoLastChange { row })),
        format!(
            "nothing is rolled back: point \"{}\" was changed since, and nobody can say in which site revision",
            pt(1)
        )
    );
    assert_eq!(
        text(not_reversed(not_in_order)),
        "nothing is rolled back: there are no site revisions 3 to 2 that could be rolled back"
    );
    assert_eq!(
        text(Busy::WaitedTooLong.into()),
        Busy::WaitedTooLong.to_string()
    );
}
