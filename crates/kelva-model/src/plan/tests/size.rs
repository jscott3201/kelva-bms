//! The largest drafts: an honest one is planned, and one that is made to fill the memory is refused.
//!
//! The tests that are ignored measure the memory of a plan and of the publish after it. It is that of the whole process,
//! so each runs alone, and the first one says how much there is without a plan. On Linux, in the release build and from the
//! folder of the crate:
//!
//! ```text
//! /usr/bin/time -v <the test program> --exact plan::tests::size::memory_of_the_heaviest_head --ignored --nocapture
//! ```
//!
//! What they have shown is with the [limit](crate::load::HEAVIEST_LOAD). The one of a publish that needs its second round
//! is with the tests of the publisher.

use std::fmt::Write as _;

use kelva_base::clock::Clock;

use super::*;
use crate::canonical;
use crate::document::tests::of_parts;
use crate::draft::{self, MOST_IN_A_DRAFT};
use crate::load::{HEAVIEST_HEAD, HEAVIEST_LOAD};
use crate::revision::tests::by_hand;
use crate::tests::lock_time::since;

/// What a driver knows of a point, as large as it is in the measurements of the revisions.
fn ordinary(name: &str) -> Value {
    json!({
        "name": name,
        "device": text_id::<kind::Device>(1),
        "address": { "object": "analog-input", "instance": 1234, "property": "present-value" },
        "poll_class": "normal",
        "range": [-40, 121.5],
        "stale_after_ms": 90_000,
        "unit": "DEG_C",
        "enabled": true,
        "tags": "t".repeat(20),
    })
}

/// How long the id of a point is.
pub(crate) const KEY: usize = 29;

/// Rows of a draft that all say the same, each of a key of its own.
struct Rows<'a> {
    record: &'a str,
    count: usize,
    /// How many bytes each key has.
    key: usize,
    before: Option<&'a str>,
    after: Option<&'a str>,
}

/// So many new rows.
fn new<'a>(record: &'a str, count: usize, after: &'a str) -> Rows<'a> {
    Rows {
        record,
        count,
        key: KEY,
        before: None,
        after: Some(after),
    }
}

/// Drafts changes without this crate, after the `first` ones that the draft has. Gives how many it has then.
fn fill(site: &Site, draft: DraftRef, first: usize, rows: &Rows<'_>) -> usize {
    let text = |row: Option<&str>| row.map_or_else(|| "NULL".to_owned(), |row| format!("'{row}'"));
    let (before, after, record) = (text(rows.before), text(rows.after), rows.record);
    let (id, count, digits) = (draft.id, rows.count, rows.key - 3);
    let does = format!(
        "WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < {count}) \
         INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, before, after) \
         SELECT '{id}', n + {first}, 0, '{{\"kind\":\"at_the_device\"}}', 'node', '{record}', \
         printf('pt_%0{digits}d', n - 1), {before}, {after} FROM number"
    );
    by_hand(&site.folder, &does);
    first + count
}

/// What a row of a draft takes beside its fields, with a key as in [`fill`].
fn beside() -> usize {
    crate::load::beside_the_fields(&pt(1))
}

/// A section with so many rows, of the same keys as in [`fill`]. Each part is written into one text, so that not much is
/// left over from here in what is measured.
pub(crate) fn section(section: Section, record: &str, count: usize, row: &str) -> SectionDocument {
    section_of(section, record, count, row, KEY)
}

/// The same with keys of this length.
pub(crate) fn section_of(
    section: Section,
    record: &str,
    count: usize,
    row: &str,
    key: usize,
) -> SectionDocument {
    rows(section, record, count, key, |_| row)
}

/// The same with a row for each number.
pub(crate) fn rows<'a>(
    section: Section,
    record: &str,
    count: usize,
    key: usize,
    row: impl Fn(usize) -> &'a str,
) -> SectionDocument {
    let digits = key - 3;
    // A longer key is no id, so all of its rows are in one part.
    let (names, parts): (Vec<_>, _) = match key {
        KEY => ((0..100).map(|it| format!("{it:02}")).collect(), 100),
        _ => (vec!["_".to_owned()], 1),
    };
    let parts = names.iter().zip(0..parts.min(count)).map(|(name, first)| {
        let size = (count / parts + 1) * (row(first).len() + key + 11) + 100;
        let mut text = String::with_capacity(size);
        text += &format!("{{\"{record}\":{{");
        for number in (first..count).step_by(parts) {
            let comma = if number == first { "" } else { "," };
            write!(text, "{comma}\"pt_{number:0digits$}\":{}", row(number)).unwrap();
        }
        text += "}}";
        (&name[..], text)
    });
    of_parts(section, parts)
}

/// Each row is right, and all of them together are more than a section has room for. The plan says so before anybody
/// wants to publish it.
#[test]
fn a_draft_that_makes_a_section_too_large_is_refused_until_enough_is_taken_back() {
    let text = "n".repeat(crate::value::LONGEST_TEXT);
    let row = json!({ "name": text, "address": text, "range": text, "unit": text });
    let row = canonical::write(&row).unwrap();
    // With its key, two quotation marks, a colon and a comma. Around those of each part is `{"point":{` and `}}`, with one
    // comma less, and the keys end in a hundred ways.
    let each = row.len() + pt(1).len() + 4;
    let most = (canonical::MAX_BYTES - 100 * 11) / each;
    let mut site = Site::empty();
    let draft = site.open(1);
    fill(&site, draft, 0, &new("point", most + 1, &row));
    let (section, reason) = (Section::Drivers, canonical::Reason::TooLong);
    let refused = DocumentRefused::Form(canonical::Refused { reason, at: None });
    let too_large = PlanRefused::Content { section, refused };
    assert_eq!(site.planned(draft), Err(too_large));
    let draft = site.take_back(draft, most as u64 + 1);
    let plan = site.plan(draft);
    assert_eq!(plan.rows.len(), most);
    let sections = site.sections_for(&plan.token).unwrap().sections;
    assert!(sections[0].length() > canonical::MAX_BYTES - each);
}

/// A point and what it means, with nothing wrong, as large as they are in the measurements of the revisions.
pub(crate) fn point_and_meaning(name: &str) -> [String; 2] {
    let mut point = ordinary(name);
    // These have no type of their own among the records for the tests.
    for untyped in ["address", "range", "enabled"] {
        point[untyped] = Value::String(canonical::write(&point[untyped]).unwrap());
    }
    drop(point.as_object_mut().unwrap().remove("tags"));
    drop(point.as_object_mut().unwrap().remove("device"));
    let meaning = json!({
        "class": "Supply_Air_Temperature_Sensor",
        "owner": text_id::<kind::Equipment>(1),
        "source": "naming rule",
        "basis": "the name ends in SAT and the unit is a temperature",
    });
    [point, meaning].map(|row| canonical::write(&row).unwrap())
}

/// A site with this head and a draft with these rows.
fn site_with(head: &[SectionDocument], rows: &[Rows<'_>]) -> (Site, DraftRef) {
    let mut site = Site::empty();
    if !head.is_empty() {
        publish_on(&mut site.writer, None, head).unwrap();
    }
    let draft = site.open(1);
    let mut count = 0;
    for rows in rows {
        count = fill(&site, draft, count, rows);
    }
    (site, draft)
}

/// Plans the draft and works out what is published of it, when somebody else has published `then` meanwhile.
fn measure((mut site, draft): (Site, DraftRef), then: Option<&[SectionDocument]>) {
    let base = site.writer.read(revision::Base::read).unwrap();
    let head = base.weight_with(&[]);
    let load = site
        .writer
        .read(|moment| draft::texts(moment, draft.id))
        .unwrap()
        .weight();
    let (clock, start) = (Clock::system(), Clock::system().now());
    let plan = site.planned(draft);
    let planned = since(&clock, start);
    let plan = plan.map(|plan| (plan.token, plan.findings.first().len()));
    println!(
        "head {head}, changes {load}: {planned:?}, {:?}",
        plan.as_ref().map(|it| it.1)
    );
    let Ok((token, 0)) = plan else { return };
    if let Some(then) = then {
        publish_on(&mut site.writer, Some(1), then).unwrap();
    }
    let start = clock.now();
    let sections = site.sections_for(&token);
    let sections = sections.map(|it| it.sections.len());
    println!("to publish {:?}, {sections:?}", since(&clock, start));
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_nothing() {
    measure(
        site_with(&[], &[new("point", 1, r#"{"name":"Fan"}"#)]),
        None,
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_most_points() {
    measure(most_points(), None);
}

/// 60,000 changes on a site without a revision.
pub(crate) fn most_points() -> (Site, DraftRef) {
    // No section has room for many more of these points.
    let points = 25_000;
    let [point, meaning] = point_and_meaning("AHU-12 supply air temperature 480");
    let rows = [
        new("point", points, &point),
        new("point_meaning", points, &meaning),
        new("allow_list_entry", MOST_IN_A_DRAFT - 2 * points, "{}"),
    ];
    site_with(&[], &rows)
}

/// How many points the head has of which a draft edits most.
const POINTS: usize = 27_000;

/// 24,000 edited points on a head of 27,000 with what they mean.
pub(crate) fn edited_points() -> (Site, DraftRef) {
    let [point, meaning] = point_and_meaning("AHU-12 supply air temperature 480");
    let [after, _] = point_and_meaning("AHU-12 supply air temperature 481");
    let head = [
        section(Section::Drivers, "point", POINTS, &point),
        section(Section::Model, "point_meaning", POINTS, &meaning),
    ];
    let edited = Rows {
        before: Some(&point),
        ..new("point", 24_000, &after)
    };
    site_with(&head, &[edited])
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_edited_points() {
    measure(edited_points(), None);
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_edited_points_on_a_head_that_moved() {
    let [point, _] = point_and_meaning("AHU-12 supply air temperature 480");
    let theirs = section(Section::Drivers, "point", POINTS + 1, &point);
    measure(edited_points(), Some(&[theirs]));
}

/// A row that takes the most memory for its length: objects of one member in each other, as deep as a row may be.
fn heaviest_row(objects: usize) -> String {
    let deep = (0..5).fold("{}".to_owned(), |inside, _| format!("{{\"\":{inside}}}"));
    format!(
        "{{\"range\":[{}]}}",
        vec![deep.as_str(); objects / 5].join(",")
    )
}

/// The heaviest head, and a draft that is new and as heavy as may be beside it.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_head() {
    let row = heaviest_row(1000);
    let each = crate::load::weight(&row);
    let count = (HEAVIEST_HEAD - 1_000_000) / each;
    let sections = [
        (Section::Drivers, "point"),
        (Section::Model, "point_meaning"),
        (Section::Access, "role"),
        (Section::Command, "allow_list_entry"),
    ];
    let head = sections.map(|(it, record)| section(it, record, count / 4, &row));
    let new = new(
        "device",
        (HEAVIEST_LOAD - HEAVIEST_HEAD) / (each + beside()),
        &row,
    );
    measure(site_with(&head, &[new]), None);
}

/// The heaviest draft of new rows, on a site without a revision.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_new_rows() {
    let row = heaviest_row(1000);
    let count = HEAVIEST_LOAD / (crate::load::weight(&row) + beside());
    measure(site_with(&[], &[new("point", count, &row)]), None);
}

/// New rows of nothing but lists, each of which has just grown once more, as the list around them has.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_lists() {
    let row = format!("{{\"range\":[{}]}}", ["[0,0,0,0,0]"; 1025].join(","));
    let count = HEAVIEST_LOAD / (crate::load::weight(&row) + beside());
    measure(site_with(&[], &[new("point", count, &row)]), None);
}

/// New rows with the longest keys, and few of the objects that take the most.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_longest_keys() {
    let (key, row) = (crate::value::LONGEST_TEXT, heaviest_row(5));
    let each = crate::load::weight(&row) + crate::load::beside_the_fields(&"k".repeat(key));
    let rows = Rows {
        key,
        ..new("point", HEAVIEST_LOAD / each, &row)
    };
    measure(site_with(&[], &[rows]), None);
}

/// The heaviest draft of edited rows, which are in memory three times.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_edited_rows() {
    let row = heaviest_row(1000);
    let after = row.replacen("[{", "[1,{", 1);
    let count = HEAVIEST_LOAD / 3 / (crate::load::weight(&row) + beside());
    let head = section(Section::Drivers, "point", count, &row);
    let edited = Rows {
        before: Some(&row),
        ..new("point", count, &after)
    };
    measure(site_with(&[head], &[edited]), None);
}

/// The most rows, each with as many small values as fit.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_most_rows() {
    let of = |members: usize| {
        let members = (0..members).map(|at| format!("\"{}\":1", char::from(b'0' + at as u8)));
        format!("{{{}}}", members.collect::<Vec<_>>().join(","))
    };
    let members = (1..60).take_while(|it| {
        MOST_IN_A_DRAFT * (crate::load::weight(&of(*it)) + beside()) < HEAVIEST_LOAD
    });
    let row = of(members.last().unwrap());
    measure(site_with(&[], &[new("point", MOST_IN_A_DRAFT, &row)]), None);
}

/// A head of nothing but the shortest rows there are, and one of nothing but text.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_a_head_of_the_shortest_rows() {
    let rows = 220_000;
    let head = [
        section(Section::Command, "allow_list_entry", rows, "{}"),
        section(Section::Drivers, "point", rows, "{}"),
    ];
    measure(site_with(&head, &[new("device", 1, "{}")]), None);
}

/// The shortest rows with nothing wrong, which take the most for their length, and other ones for them.
pub(crate) const SHORT: [(Section, &str, [&str; 2]); 2] = [
    (
        Section::Drivers,
        "point",
        [r#"{"name":"F"}"#, r#"{"name":"G"}"#],
    ),
    (
        Section::Access,
        "role",
        [r#"{"rights":["r"]}"#, r#"{"rights":["s"]}"#],
    ),
];

/// So many short rows in each of the two sections.
fn short_rows(count: usize) -> [SectionDocument; 2] {
    SHORT.map(|(it, record, [row, _])| section(it, record, count, row))
}

/// What the rows of [`short_rows`] take for each that both sections have, and what an edit of both takes.
fn weights_of_short_rows() -> [usize; 2] {
    let head = short_rows(1000).map(|it| it.weight()).into_iter();
    let edits = SHORT.iter().flat_map(|(_, _, rows)| rows);
    let edits = edits.map(|row| crate::load::weight(row) + beside() / 2);
    [head.sum::<usize>() / 1000, edits.sum()]
}

/// A site with so many short rows in both sections, and a draft that edits so many in both.
fn edited_short_rows(count: usize, edits: usize) -> (Site, DraftRef) {
    let edits = SHORT.map(|(_, record, [row, after])| Rows {
        before: Some(row),
        ..new(record, edits, after)
    });
    site_with(&short_rows(count), &edits)
}

/// The heaviest head that is right, and a draft that edits as many of its rows as may be.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_head_that_is_right() {
    let [each, edit] = weights_of_short_rows();
    let count = HEAVIEST_HEAD / each;
    let edits = (HEAVIEST_LOAD - count * each) / edit - 1;
    measure(edited_short_rows(count, edits), None);
}

/// The heaviest two heads that are right, which a publish on one that has moved compares, and the draft beside them.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_head_that_moved() {
    let [each, edit] = weights_of_short_rows();
    let edits = 5_000;
    let count = (HEAVIEST_LOAD - edits * edit) / each / 2 - 2;
    measure(
        edited_short_rows(count, edits),
        Some(&short_rows(count + 1)),
    );
}

/// How long the key is of each of the [`SHORT`] rows, and how many of them there are: as many roles with the longest keys as
/// their section has room for, and beside them as many points as there is room for in all when each is edited. A few points
/// less leave room for what somebody else publishes.
pub(crate) fn longest_keys() -> [(usize, usize); 2] {
    let each = |(it, record, [row, after]): (Section, &str, [&str; 2]), key: usize| {
        let head = section_of(it, record, 1000, row, key).weight();
        let drafted = crate::load::weight(row) + crate::load::weight(after);
        head.div_ceil(1000) + drafted + crate::load::beside_the_fields(&"k".repeat(key))
    };
    let [point, role] = SHORT;
    let long = crate::value::LONGEST_TEXT;
    let roles = (canonical::MAX_BYTES - 100) / (long + role.2[0].len() + 4);
    let points = (HEAVIEST_LOAD - roles * each(role, long)) / each(point, KEY) - 10;
    [(KEY, points), (long, roles)]
}

/// These rows, and a draft that edits each.
pub(crate) fn edited_rows_with_the_longest_keys() -> (Site, DraftRef) {
    let [points, roles] = longest_keys();
    let both = [(SHORT[0], points), (SHORT[1], roles)];
    let head =
        both.map(|((it, record, [row, _]), (key, count))| section_of(it, record, count, row, key));
    let edits = both.map(|((_, record, [row, after]), (key, count))| Rows {
        key,
        before: Some(row),
        ..new(record, count, after)
    });
    site_with(&head, &edits)
}

/// What so many rows take in a section, worked out from a few, so that nothing large is made before what is measured.
fn weight_of_rows(it: Section, record: &str, count: usize, row: &str) -> usize {
    section(it, record, 1000, row).weight().div_ceil(1000) * count
}

/// A role with so many rights, of which the first is another one when it is edited.
fn role(rights: usize, is_edited: bool) -> String {
    let first = if is_edited { b'z' } else { b'a' };
    let others = (1..rights).map(|at| b'a' + at as u8);
    let rights = std::iter::once(first).chain(others);
    let rights = rights.map(|it| format!("\"{}\"", char::from(it)));
    format!("{{\"rights\":[{}]}}", rights.collect::<Vec<_>>().join(","))
}

/// A role before and after an edit, so heavy that a draft has just room for the most of them, and how many others there is
/// room for beside those.
pub(crate) fn heaviest_edited_roles() -> ([String; 2], usize) {
    let count = MOST_IN_A_DRAFT;
    let of = |rights| {
        let [row, after] = [false, true].map(|it| role(rights, it));
        let head = weight_of_rows(Section::Access, "role", count, &row);
        let drafted = [&row, &after].map(|row| crate::load::weight(row));
        let load = head + count * (beside() + drafted.iter().sum::<usize>());
        (row, after, head, load)
    };
    let fitting = (1..26).map(of).take_while(|it| it.3 < HEAVIEST_LOAD);
    let (row, after, head, load) = fitting.last().unwrap();
    let others = (HEAVIEST_LOAD - load) / head.div_ceil(count);
    ([row, after], others)
}

/// The most rows that a draft can have, all of them edited roles that are right, on a head with as many others as there is
/// room for.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_edited_rows_that_are_right() {
    let ([row, after], others) = heaviest_edited_roles();
    let count = MOST_IN_A_DRAFT;
    let head = section(Section::Access, "role", count + others, &row);
    let edited = Rows {
        before: Some(&row),
        ..new("role", count, &after)
    };
    measure(site_with(&[head], &[edited]), None);
}

/// The most rows that a draft can have, all of them new and right, as heavy as the head may be that comes of them: half of
/// them roles with the most rights that their section has room for, and half of them points with long names.
#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_heaviest_new_rows_that_are_right() {
    let count = MOST_IN_A_DRAFT / 2;
    let role = role(canonical::MAX_VALUES / count - 3, false);
    let point = |letters: usize| format!("{{\"name\":\"{}\"}}", "n".repeat(letters));
    let head = |letters| {
        weight_of_rows(Section::Drivers, "point", count, &point(letters))
            + weight_of_rows(Section::Access, "role", count, &role)
    };
    let letters = (1..225).take_while(|it| head(*it) < HEAVIEST_HEAD).last();
    let point = point(letters.unwrap());
    let rows = [new("point", count, &point), new("role", count, &role)];
    measure(site_with(&[], &rows), None);
}
