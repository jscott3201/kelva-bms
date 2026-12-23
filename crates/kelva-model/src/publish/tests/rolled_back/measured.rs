//! How much memory the heaviest rollbacks take. `plan/tests/size.rs` says how that is measured, each in a process of its own.
//! What the tests check is that they roll back what they are named for, and in how many calls.

use super::*;
use crate::document::SectionDocument;
use crate::draft::{DraftRef, MOST_IN_A_DRAFT};
use crate::load::{HEAVIEST_LOAD, beside_the_fields, weight};
use crate::plan::tests::size::{
    KEY, SHORT, heaviest_edited_roles, longest_keys, point_and_meaning, section, section_of,
};
use crate::section::Section;

/// Publishes these versions of the site one after the other, and rolls the last one back, or the second of three. Each is
/// made just before it is published, and is gone after that. So many rows go `back` then, in so many calls, and so many are
/// left out.
fn measure(versions: &[&dyn Fn() -> Vec<SectionDocument>], back: usize, calls: u64, left: usize) {
    let mut node = Node::after(&[]);
    for (base, version) in (0..).zip(versions) {
        let base = Some(base).filter(|base| *base > 0);
        publish_on(&mut node.site.writer, base, &version()).unwrap();
    }
    let which = versions.len().min(2) as u64;
    let RolledBack { draft, left_out } = node.rolls_back(which, which).unwrap();
    let writer = &mut node.site.writer;
    let mut count = |it: DraftRef| writer.read(|moment| draft::count(moment, it.id)).unwrap();
    // The revision 1 is the draft as it was opened, and each call makes the next one.
    let found = draft.map_or((0, 0), |it| (count(it), it.revision - 1));
    assert_eq!((found, left_out.len()), ((back, calls), left));
}

/// How many points a site has, each with what it means.
const POINTS: usize = 27_000;

/// A site of the most points, in which so many have this name and the others the one of before.
fn site_of(points: usize, name: &str) -> Vec<SectionDocument> {
    let [_, meaning] = point_and_meaning("");
    let [new, old] =
        [name, "AHU-12 supply air temperature 480"].map(|it| point_and_meaning(it)[0].clone());
    let new = section(Section::Drivers, "point", points, &new)
        .text()
        .to_owned();
    let old = section(Section::Drivers, "point", POINTS, &old);
    // The keys are in one order, so the first ones are the new ones.
    let rest = old.text().match_indices("\"pt_").nth(points);
    let rest = rest.map_or("}}", |(at, _)| &old.text()[at..]);
    let start = new.trim_end_matches('}');
    let text = match points {
        0 => old.text().to_owned(),
        POINTS => new.clone(),
        _ => format!("{start}}},{rest}"),
    };
    vec![
        SectionDocument::with(Section::Drivers, text),
        section(Section::Model, "point_meaning", POINTS, &meaning),
    ]
}

/// The first revision, with as many rows as a draft can take away.
fn most_rows() -> Vec<SectionDocument> {
    let others = MOST_IN_A_DRAFT - 2 * POINTS;
    let mut all = site_of(0, "");
    all.push(section(Section::Command, "allow_list_entry", others, "{}"));
    all
}

const RENAMED: &str = "AHU-12 supply air temperature 481";

#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_the_most_rows_that_go() {
    measure(&[&most_rows], MOST_IN_A_DRAFT, 61, 0);
}

#[test]
#[ignore = "it measures the memory, and checks only what was rolled back"]
fn memory_of_many_edited_points() {
    let versions: [&dyn Fn() -> _; 2] = [&|| site_of(0, ""), &|| site_of(24_000, RENAMED)];
    measure(&versions, 24_000, 46, 0);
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
