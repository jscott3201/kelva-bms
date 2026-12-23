//! How long a rollback has the place, and how much memory it takes. This measures and checks nothing.
//!
//! ```text
//! cargo test --release -p kelva-model --lib rolled_back::measured::time -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `plan/tests/size.rs` says how the memory is measured. Each of the tests here is for a process of its own.

use super::*;
use crate::document::SectionDocument;
use crate::draft::{DraftRef, MOST_IN_A_DRAFT};
use crate::load::{HEAVIEST_LOAD, beside_the_fields, weight};
use crate::plan::tests::size::{
    KEY, SHORT, heaviest_edited_roles, longest_keys, point_and_meaning, section, section_of,
};
use crate::section::Section;
use crate::tests::lock_time::since;

/// Publishes these versions of the site one after the other, and rolls `back` back. Each version is made just before it is
/// published, and is gone after that.
fn measure(name: &str, versions: &[&dyn Fn() -> Vec<SectionDocument>], back: u64) {
    let mut node = Node::after(&[]);
    for (base, version) in (0..).zip(versions) {
        let base = Some(base).filter(|base| *base > 0);
        publish_on(&mut node.site.writer, base, &version()).unwrap();
    }
    rolls_back(name, &mut node, back);
}

fn rolls_back(name: &str, node: &mut Node, back: u64) {
    let clock = Clock::system();
    let start = clock.now();
    let rolled_back = node.rolls_back(back, back);
    let time = since(&clock, start);
    match rolled_back {
        Ok(RolledBack { draft, left_out }) => {
            let count = |draft: DraftRef| {
                let writer = &mut node.site.writer;
                writer
                    .read(|moment| draft::count(moment, draft.id))
                    .unwrap()
            };
            let names = left_out
                .iter()
                .map(|it| it.row.record.len() + it.row.key.len());
            let bytes = left_out.capacity() * size_of::<LeftOut>() + names.sum::<usize>();
            let (goes_back, left_out) = (draft.map_or(0, count), left_out.len());
            println!(
                "{name}: {time:?}, {goes_back} go back, {left_out} are left out ({bytes} bytes)"
            );
        }
        Err(refused) => println!("{name}: {time:?}, {refused}"),
    }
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
#[ignore = "it measures and checks nothing"]
fn time_of_the_largest_rollbacks() {
    for _ in 0..3 {
        measure("60,000 rows go", &[&most_rows], 1);
        let versions: [&dyn Fn() -> _; 2] = [&|| site_of(0, ""), &|| site_of(24_000, RENAMED)];
        measure("24,000 of 27,000 points go back", &versions, 2);
    }
}

#[test]
#[ignore = "it measures and checks nothing"]
fn time_of_a_small_rollback_on_a_large_site() {
    let versions: [&dyn Fn() -> _; 2] = [&|| site_of(0, ""), &|| site_of(1, RENAMED)];
    for _ in 0..3 {
        measure("one of 27,000 points goes back", &versions, 2);
    }
}

/// So many small changes were published since, each with a draft of its own, and all points are left out.
#[test]
#[ignore = "it measures and checks nothing"]
fn time_of_a_rollback_with_many_revisions_since() {
    let mut node = Node::after(&[]);
    let versions = [
        site_of(0, ""),
        site_of(POINTS, RENAMED),
        site_of(POINTS, "AHU-12 482"),
    ];
    for (base, version) in [None, Some(1), Some(2)].into_iter().zip(&versions) {
        publish_on(&mut node.site.writer, base, version).unwrap();
    }
    rolls_back("1 revision since", &mut node, 2);
    for number in 0..40 {
        node.publishes(&json!([point(number, "Fan")]));
    }
    rolls_back("the same and 40 small ones since", &mut node, 2);
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_most_rows_that_go() {
    measure("60,000 rows go", &[&most_rows], 1);
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_many_edited_points() {
    let versions: [&dyn Fn() -> _; 2] = [&|| site_of(0, ""), &|| site_of(24_000, RENAMED)];
    measure("24,000 of 27,000 points go back", &versions, 2);
}

/// As many as a draft can have, and as heavy as it can have them.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_edited_rows() {
    let ([row, after], others) = heaviest_edited_roles();
    let of = |row: &str| vec![section(Section::Access, "role", MOST_IN_A_DRAFT, row)];
    let _ = others;
    let versions: [&dyn Fn() -> _; 2] = [&|| of(&row), &|| of(&after)];
    measure("60,000 heavy roles go back", &versions, 2);
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_edited_rows_with_the_longest_keys() {
    let of = |which: usize| {
        let both = SHORT.into_iter().zip(longest_keys());
        let sections = both.map(|((it, record, rows), (key, count))| {
            section_of(it, record, count, rows[which], key)
        });
        sections.collect::<Vec<_>>()
    };
    let versions: [&dyn Fn() -> _; 2] = [&|| of(0), &|| of(1)];
    measure("short rows with long keys go back", &versions, 2);
}

/// Two versions of one section that are as heavy as they may be, of which only one row differs.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_two_versions_of_a_section() {
    let (it, record, [row, _]) = SHORT[0];
    let each = section(it, record, 1000, row).weight().div_ceil(1000);
    let count = HEAVIEST_LOAD / 2 / each;
    let of = |more: usize| vec![section(it, record, count - 2 + more, row)];
    let versions: [&dyn Fn() -> _; 2] = [&|| of(0), &|| of(1)];
    measure("one of the heaviest rows goes", &versions, 2);
}

/// All rows of one section are other ones in each of three versions, as many as there is room for, so all are left out. No
/// version has a draft, so the section is read once more for each since.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_most_rows_that_are_left_out() {
    let (it, record, [row, after]) = SHORT[0];
    let each = section(it, record, 1000, row).weight().div_ceil(1000);
    let differs = beside_the_fields(&"k".repeat(KEY)) + weight(row) + weight(after);
    let count = HEAVIEST_LOAD / (each + differs) - 1;
    let last = r#"{"name":"H"}"#;
    let of = |row: &str| vec![section(it, record, count, row)];
    let versions: [&dyn Fn() -> _; 3] = [&|| of(row), &|| of(after), &|| of(last)];
    measure("the most rows are left out", &versions, 2);
}
