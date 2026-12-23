//! How much memory the heaviest rollbacks take. `plan/tests/size.rs` says how that is measured, each in a process of its own.
//! What the tests check is that they roll back what they are named for, and in how many calls.

use super::*;
use crate::document::SectionDocument;
use crate::draft::{DraftRef, MOST_IN_A_DRAFT};
use crate::load::{HEAVIEST_LOAD, beside_the_fields, weight};
use crate::plan::tests::size::{
    KEY, SHORT, heaviest_edited_roles, longest_keys, section, section_of,
};
use crate::section::Section;

/// Publishes these versions of the site one after the other, and rolls the second one back. Each is made just before it is
/// published, and is gone after that. So many rows go `back` then, in so many calls, and so many are
/// left out.
fn measure(versions: &[&dyn Fn() -> Vec<SectionDocument>], back: usize, calls: u64, left: usize) {
    let mut node = Node::after(&[]);
    for (base, version) in (0..).zip(versions) {
        let base = Some(base).filter(|base| *base > 0);
        publish_on(&mut node.site.writer, base, &version()).unwrap();
    }
    let RolledBack { draft, left_out } = node.rolls_back(2, 2).unwrap();
    let writer = &mut node.site.writer;
    let mut count = |it: DraftRef| writer.read(|moment| draft::count(moment, it.id)).unwrap();
    // The revision 1 is the draft as it was opened, and each call makes the next one.
    let found = draft.map_or((0, 0), |it| (count(it), it.revision - 1));
    assert_eq!((found, left_out.len()), ((back, calls), left));
}

/// As many as a draft can have, and as heavy as it can have them.
#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_the_heaviest_edited_rows() {
    let ([row, after], _) = heaviest_edited_roles();
    let of = |row: &str| vec![section(Section::Access, "role", MOST_IN_A_DRAFT, row)];
    let versions: [&dyn Fn() -> _; 2] = [&|| of(&row), &|| of(&after)];
    measure(&versions, MOST_IN_A_DRAFT, 60, 0);
}

/// A few less, so that there is room for rows of six other sections, which are left out. They were short when they were left
/// and are short now, and were as long in between as their sections have room for.
#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_left_out_rows_that_were_long_in_between() {
    const COUNT: usize = 138;
    const ROLES: usize = MOST_IN_A_DRAFT - 1_000;
    let ([row, after], _) = heaviest_edited_roles();
    let roles = |row: &str| section(Section::Access, "role", ROLES, row);
    let others = |length: usize, letter: &str| {
        let row = json!({ "name": letter.repeat(length) }).to_string();
        let sections = Section::ALL.into_iter().filter(|it| *it != Section::Access);
        let sections = sections.map(|it| section(it, it.name(), COUNT, &row));
        sections.take(6).collect::<Vec<_>>()
    };
    let with = |row: &str, letter: &str| [others(1, letter), vec![roles(row)]].concat();
    let versions: [&dyn Fn() -> _; 4] = [
        &|| with(&row, "a"),
        &|| with(&after, "b"),
        &|| others(60_000, "c"),
        &|| others(1, "d"),
    ];
    measure(&versions, ROLES, 59, 6 * COUNT);
}

#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_edited_rows_with_the_longest_keys() {
    let of = |which: usize| {
        let both = SHORT.into_iter().zip(longest_keys());
        let sections = both.map(|((it, record, rows), (key, count))| {
            section_of(it, record, count, rows[which], key)
        });
        sections.collect::<Vec<_>>()
    };
    let versions: [&dyn Fn() -> _; 2] = [&|| of(0), &|| of(1)];
    measure(&versions, 53_254, 57, 0);
}

/// Two versions of one section that are as heavy as they may be, of which only one row differs.
#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_the_heaviest_two_versions_of_a_section() {
    let (it, record, [row, _]) = SHORT[0];
    let each = section(it, record, 1000, row).weight().div_ceil(1000);
    let count = HEAVIEST_LOAD / 2 / each;
    let of = |more: usize| vec![section(it, record, count - 2 + more, row)];
    let versions: [&dyn Fn() -> _; 2] = [&|| of(0), &|| of(1)];
    measure(&versions, 1, 1, 0);
}

/// All rows of one section are other ones in each of three versions, as many as there is room for, so all are left out. No
/// version has a draft, so the section is read once more for each since.
#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_the_most_rows_that_are_left_out() {
    let (it, record, [row, after]) = SHORT[0];
    let each = section(it, record, 1000, row).weight().div_ceil(1000);
    let differs = beside_the_fields(&"k".repeat(KEY)) + weight(row) + weight(after);
    let count = HEAVIEST_LOAD / (each + differs) - 1;
    let last = r#"{"name":"H"}"#;
    let of = |row: &str| vec![section(it, record, count, row)];
    let versions: [&dyn Fn() -> _; 3] = [&|| of(row), &|| of(after), &|| of(last)];
    measure(&versions, 0, 0, count);
}
