//! How long the longest questions take after the last change of a row. The limits in `revision/last_change.rs` come from
//! this.

use super::*;
use crate::document::tests::of_parts;
use crate::draft::tests::Site;
use crate::plan::Rules;
use crate::plan::tests::size::{KEY, rows, section};
use crate::revision::last_change::{Left, MOST_REVISIONS_BACK, MOST_TEXT_BACK, last_changes_by};
use crate::rows::RowId;
use crate::tests::lock_time::since;

const POINT: &str = r#"{"name":"AHU supply air temperature","unit":"DEG_C"}"#;

/// So many points that say this, but for the first one, which says something else in each revision.
fn points(count: usize, row: &str, revision: u64) -> SectionDocument {
    let first = format!(r#"{{"name":"{revision}"}}"#);
    rows(Section::Drivers, "point", count, KEY, |number| {
        if number == 0 { &first } else { row }
    })
}

/// The same with each point in a part of its own.
fn points_apart(count: usize, revision: u64) -> SectionDocument {
    let parts = (0..count).map(|number| {
        let name = two_letters(number);
        let row = match number {
            0 => format!(r#"{{"name":"{revision}"}}"#),
            _ => POINT.to_owned(),
        };
        let key = format!("pt_{:0>24}{name}", "");
        (name, format!(r#"{{"point":{{"{key}":{row}}}}}"#))
    });
    let parts: Vec<_> = parts.collect();
    let parts = parts.iter().map(|(name, text)| (&name[..], &text[..]));
    of_parts(Section::Drivers, parts)
}

/// Asks for all of these points but the first, and then for one, in a site where every revision has published one
/// section.
fn measure(what: &str, points: usize, revisions: u64, says: &dyn Fn(u64) -> SectionDocument) {
    // Its store has the table of drafts too, where an answer looks for its author.
    let mut site = Site::empty();
    let store = &mut site.writer;
    for number in 0..revisions {
        let base = Some(number).filter(|it| *it > 0);
        publish_on(store, base, &[says(number)]).unwrap();
    }
    let head = store.read(head_record).unwrap().unwrap().digests;
    let keys = says(0);
    let keys = texts(&keys).into_iter().flat_map(|(_, text)| {
        let part = crate::canonical::read(text).unwrap();
        let points = part["point"].as_object();
        points.map_or_else(Vec::new, |rows| rows.keys().cloned().collect())
    });
    let row = |key| RowId {
        record: "point".to_owned(),
        key,
    };
    // The first point is the first in the first part.
    let rows: Vec<_> = keys.skip(1).map(row).collect();
    assert_eq!(rows.len(), points - 1);
    for asked in [&rows[..], &rows[..1]] {
        for _ in 0..3 {
            let (mut left, clock) = (Left::AT_FIRST, Clock::system());
            let start = clock.now();
            let ask = |moment: &Transaction<'_>| {
                last_changes_by(&Rules::OF_THE_NODE, &mut left, moment, &head, asked).map(drop)
            };
            store.read(ask).unwrap();
            let took = since(&clock, start);
            let (back, text) = (
                MOST_REVISIONS_BACK - left.revisions,
                MOST_TEXT_BACK - left.text,
            );
            let count = asked.len();
            println!("{what}, {count} asked: {back} revisions, {text} bytes, {took:?}");
        }
    }
}

#[test]
#[ignore = "it measures the time and checks nothing"]
fn time_of_the_longest_questions() {
    let long = format!(r#"{{"name":"{}"}}"#, "n".repeat(60_000));
    for (what, count, revisions, row) in [
        ("5,000 points", 5_000, 400, POINT),
        ("256 points", 256, 7_000, POINT),
        ("the smallest rows", 20_000, 200, r#"{"a":1}"#),
        ("the longest rows", 60, 50, &long),
    ] {
        measure(what, count, revisions, &|number| points(count, row, number));
    }
    for (what, count, revisions) in [
        ("256 points in as many parts", 256, 7_000),
        ("1,024 points in as many parts", 1_024, 1_800),
    ] {
        measure(what, count, revisions, &|number| {
            points_apart(count, number)
        });
    }
    // Each changes another row, so nearly every one is an answer. None of them has a draft, and to find its author costs
    // more.
    measure("many answers", 2_400, 2_400, &|number| {
        rows(Section::Drivers, "point", 2_400, KEY, |at| {
            let is_changed = at <= number as usize;
            if is_changed {
                r#"{"a":2}"#
            } else {
                r#"{"a":1}"#
            }
        })
    });
    // Only the first one has the points.
    measure("another section", 256, 10_000, &|number| match number {
        0 => points(256, POINT, 0),
        _ => section(
            Section::Access,
            "role",
            1,
            &format!(r#"{{"rights":["{number}"]}}"#),
        ),
    });
}
