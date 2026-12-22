//! The largest drafts: an honest one is planned, and one that is made to fill the memory is refused.
//!
//! The tests that are ignored measure the memory of a plan. It is that of the whole process, so each runs alone, and the
//! first one says how much there is without a plan. On macOS, in the release build and from the folder of the crate:
//!
//! ```text
//! /usr/bin/time -l <the test program> --exact plan::tests::size::memory_of_the_most_values --ignored
//! ```
//!
//! They measure the draft alone, on a site without a revision. The head comes on top, and it has a bound of its own: no
//! section is larger than one document.

use std::ops::RangeInclusive;

use kelva_base::clock::Clock;

use super::*;
use crate::canonical;
use crate::draft::{Bound, LARGEST_DRAFT, MOST_IN_A_DRAFT, MOST_VALUES_IN_A_DRAFT};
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

/// Drafts changes without this crate, each of a row of its own that says the same.
fn fill(site: &Site, draft: DraftRef, ordinals: RangeInclusive<usize>, row: (&str, &str)) {
    let ((record, after), id) = (row, draft.id);
    let (first, last) = ordinals.into_inner();
    let does = format!(
        "WITH RECURSIVE number (n) AS (SELECT {first} UNION ALL SELECT n + 1 FROM number WHERE n < {last}) \
         INSERT INTO model_draft_change (draft, ordinal, at_utc_us, actor, source, record, key, after) \
         SELECT '{id}', n, 0, '{{\"kind\":\"at_the_device\"}}', 'node', '{record}', \
         printf('pt_%026d', n - {first}), '{after}' FROM number"
    );
    by_hand(&site.folder, &does);
}

/// Neither the most changes nor the most bytes of such rows has more values than a plan reads.
#[test]
fn a_draft_full_of_ordinary_points_has_fewer_values_than_a_plan_reads() {
    let row = fields(ordinary("AHU-12 supply air temperature 480"));
    let (bytes, values) = (
        canonical::write_row(&row, canonical::MAX_BYTES)
            .unwrap()
            .len(),
        canonical::values_of(&row),
    );
    assert!((280..=320).contains(&bytes), "{bytes}");
    assert!(
        values * MOST_IN_A_DRAFT <= MOST_VALUES_IN_A_DRAFT,
        "{values}"
    );
    assert!(
        LARGEST_DRAFT / bytes * values <= MOST_VALUES_IN_A_DRAFT,
        "{values}"
    );
}

/// Each value is two bytes of text and takes many times that in memory.
#[test]
fn a_draft_with_more_values_than_a_plan_reads_is_refused_until_enough_is_taken_back() {
    let list = |values: usize| format!(r#"{{"range":[{}1]}}"#, "1,".repeat(values - 3));
    let mut site = Site::empty();
    let draft = site.open(1);
    let each = 32_000;
    fill(&site, draft, 1..=31, ("point", &list(each)));
    let rest = MOST_VALUES_IN_A_DRAFT - 31 * each;
    fill(&site, draft, 32..=32, ("device", &list(rest)));
    assert!(site.planned(draft).is_ok());
    // One value more. A row of only one, which is the row itself.
    fill(&site, draft, 33..=33, ("point_meaning", "{}"));
    let too_much = PlanRefused::Draft(DraftRefused::TooMuch(Bound::ValuesInADraft));
    assert_eq!(site.planned(draft), Err(too_much));
    let draft = site.take_back(draft, 33);
    assert!(site.planned(draft).is_ok());
}

/// What a row was takes as much memory as what it is to be.
#[test]
fn the_values_that_a_row_had_before_count_as_well() {
    let row = format!(r#"{{"range":[{}1]}}"#, "1,".repeat(29_997));
    let most = MOST_VALUES_IN_A_DRAFT / 30_000;
    let mut site = Site::empty();
    let draft = site.open(1);
    fill(&site, draft, 1..=most, ("point", &row));
    assert!(site.planned(draft).is_ok());
    by_hand(
        &site.folder,
        "UPDATE model_draft_change SET before = replace(after, '1]', '2]') WHERE ordinal = 1",
    );
    let too_much = PlanRefused::Draft(DraftRefused::TooMuch(Bound::ValuesInADraft));
    assert_eq!(site.planned(draft), Err(too_much));
}

/// Each row is right, and all of them together are more than a section has room for. The plan says so before anybody
/// wants to publish it.
#[test]
fn a_draft_that_makes_a_section_too_large_is_refused_until_enough_is_taken_back() {
    let text = "n".repeat(crate::value::LONGEST_TEXT);
    let row = json!({ "name": text, "address": text, "range": text, "unit": text });
    let row = canonical::write(&row).unwrap();
    // With its key, two quotation marks, a colon and a comma. Around all of them is `{"point":{` and `}}`, with one comma
    // less.
    let each = row.len() + pt(1).len() + 4;
    let most = (canonical::MAX_BYTES - 11) / each;
    let mut site = Site::empty();
    let draft = site.open(1);
    fill(&site, draft, 1..=most + 1, ("point", &row));
    let (section, reason) = (Section::Drivers, canonical::Reason::TooLong);
    let refused = DocumentRefused::Form(canonical::Refused { reason, at: None });
    let too_large = PlanRefused::Content { section, refused };
    assert_eq!(site.planned(draft), Err(too_large));
    let draft = site.take_back(draft, most as u64 + 1);
    let plan = site.plan(draft);
    assert_eq!(plan.rows.len(), most);
    let sections = site.sections_for(&plan.token).unwrap().sections;
    assert!(sections[0].text().len() > canonical::MAX_BYTES - each);
}

/// Plans a draft with this many new points, as many rows that say what they mean, and an entry of the allow list for
/// some of them. All of it is right.
fn plan_of_new_points(count: usize, allowed: usize) {
    let mut site = Site::empty();
    site.head(
        None,
        &json!({ "device": { text_id::<kind::Device>(1): { "name": "AHU-12" } } }),
    );
    let draft = site.open(1);
    let mut point = ordinary("AHU-12 supply air temperature 480");
    // These have no type of their own among the records for the tests.
    for untyped in ["address", "range", "enabled"] {
        point[untyped] = Value::String(canonical::write(&point[untyped]).unwrap());
    }
    drop(point.as_object_mut().unwrap().remove("tags"));
    let meaning = json!({
        "class": "Supply_Air_Temperature_Sensor",
        "owner": text_id::<kind::Equipment>(1),
        "source": "naming rule",
        "basis": "the name ends in SAT and the unit is a temperature",
    });
    let [point, meaning] = [point, meaning].map(|row| canonical::write(&row).unwrap());
    fill(&site, draft, 1..=count, ("point", &point));
    fill(
        &site,
        draft,
        count + 1..=2 * count,
        ("point_meaning", &meaning),
    );
    let all = 2 * count + allowed;
    fill(
        &site,
        draft,
        2 * count + 1..=all,
        ("allow_list_entry", "{}"),
    );
    let (clock, start) = (Clock::system(), Clock::system().now());
    let plan = site.plan(draft);
    assert_eq!(plan.rows.len(), all);
    assert!(plan.findings.is_empty(), "{}", plan.findings);
    let planned = since(&clock, start);
    assert_eq!(site.sections_for(&plan.token).unwrap().sections.len(), 3);
    println!(
        "{all} rows, {count} of them points: plan {planned:?}, with sections {:?}",
        since(&clock, start)
    );
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_nothing() {
    plan_of_new_points(1, 1);
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_most_points() {
    // No section has room for many more of these points.
    let points = 25_000;
    plan_of_new_points(points, MOST_IN_A_DRAFT - 2 * points);
}

#[test]
#[ignore = "it measures and checks nothing"]
fn memory_of_the_most_values() {
    let mut site = Site::empty();
    let draft = site.open(1);
    // Objects of one member in each other: nothing takes more for a value.
    let deep = (0..27).fold("{}".to_owned(), |inside, _| format!("{{\"a\":{inside}}}"));
    let values = 28;
    let row = format!("{{\"range\":[{}]}}", vec![deep.as_str(); 300].join(","));
    let rows = MOST_VALUES_IN_A_DRAFT / (300 * values + 2);
    let half = rows / 2;
    fill(&site, draft, 1..=half, ("point", &row));
    fill(
        &site,
        draft,
        half + 1..=2 * half,
        ("point_meaning", &row.replace("range", "tags")),
    );
    let (clock, start) = (Clock::system(), Clock::system().now());
    let answer = site.planned(draft);
    println!(
        "{} values, {} bytes: {:?}, {:?}",
        2 * half * (300 * values + 2),
        2 * half * row.len(),
        since(&clock, start),
        answer.map(|plan| (plan.rows.len(), plan.findings.first().len()))
    );
}
