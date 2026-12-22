//! Random heads and drafts, against rows that are kept by hand.

use std::cell::Cell;
use std::ops::Range;

use proptest::prelude::*;
use proptest::test_runner::TestRunner;

use super::*;

/// The record and the key of a row.
type Key = (&'static str, String);

type Rows = BTreeMap<Key, Fields>;

/// What becomes of a row: which record, which key, and what it says then. `None` takes it away.
type Edit = (usize, u8, Option<u8>);

/// How many devices, points and meanings of points there are at most.
const KEYS: u8 = 6;

/// What a row can say. The last one leaves out what is needed.
const SAYS: u8 = 7;

fn key(record: usize, number: u8) -> Key {
    match record {
        0 => ("device", text_id::<kind::Device>(number)),
        1 => ("point", pt(number)),
        _ => ("point_meaning", pt(number)),
    }
}

/// A row that says something else for each `says`.
fn row(record: usize, says: u8) -> Fields {
    let (_, device) = key(0, says);
    fields(match record {
        1 if says == SAYS - 1 => json!({ "unit": "K" }),
        1 => json!({ "name": format!("Point {says}"), "device": device }),
        0 => json!({ "name": format!("Device {says}") }),
        _ => json!({ "class": format!("Class {says}") }),
    })
}

fn put(rows: &mut Rows, key: Key, after: Option<Fields>) {
    match after {
        Some(after) => rows.insert(key, after),
        None => rows.remove(&key),
    };
}

/// A site with every device, every point and what the first half of them mean, after these edits. Without any it is
/// valid.
fn site_of(edits: &[Edit]) -> Rows {
    let numbers =
        |record| (0..if record == 2 { KEYS / 2 } else { KEYS }).map(move |it| (record, it));
    let rows = (0..3).flat_map(numbers);
    let mut rows = rows
        .map(|(record, it)| (key(record, it), row(record, it % KEYS)))
        .collect();
    after(&mut rows, edits);
    rows
}

fn after(rows: &mut Rows, edits: &[Edit]) {
    for (record, number, says) in edits {
        put(
            rows,
            key(*record, *number),
            says.map(|says| row(*record, says)),
        );
    }
}

fn as_json(rows: &Rows) -> Value {
    let mut records = json!({});
    for ((record, key), row) in rows {
        records[record][key] = Value::Object(row.clone());
    }
    records
}

/// Whether every point and device has a name, and everything that a row names is there.
fn is_valid(rows: &Rows) -> bool {
    rows.iter().all(|((record, key), row)| {
        let device = row.get("device").and_then(Value::as_str);
        let has_device = device.is_none_or(|id| rows.contains_key(&("device", id.to_owned())));
        match *record {
            "point_meaning" => rows.contains_key(&("point", key.clone())),
            _ => row.contains_key("name") && has_device,
        }
    })
}

/// Edits of which few break a site: one that takes a device or a point away, or a point without a name.
fn edits(count: Range<usize>) -> impl Strategy<Value = Vec<Edit>> {
    let right = (0..3_usize, 0..KEYS, (0..SAYS - 1).prop_map(Some));
    let no_meaning = (Just(2_usize), 0..KEYS, Just(None));
    let breaks = prop_oneof![
        (0..2_usize, 0..KEYS, Just(None)),
        (Just(1_usize), 0..KEYS, Just(Some(SAYS - 1))),
    ];
    let edit = prop_oneof![20 => right, 3 => no_meaning, 1 => breaks];
    prop::collection::vec(edit, count)
}

/// How many of the cases have come to each end.
#[derive(Default)]
struct Ends {
    shared: Cell<u32>,
    not_valid: Cell<u32>,
    nothing: Cell<u32>,
    sections: Cell<u32>,
}

/// The sections that come out are those of the new head with the changes of the draft and nothing else. A row that both
/// changed is always refused, and so is a site that is not valid.
#[test]
fn what_is_published_is_the_new_head_with_the_changes_of_the_draft() {
    let config = ProptestConfig {
        cases: 256,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let ends = Ends::default();
    let cases = (edits(0..4), edits(1..5), edits(0..4));
    let run = TestRunner::new(config).run(&cases, |(first, drafted, theirs)| {
        let end = publish_one(&site_of(&first), &drafted, &theirs, &ends)?;
        end.set(end.get() + 1);
        Ok(())
    });
    run.unwrap();
    // So that this does not go quiet when the edits are other ones one day. Far more than these come to each end.
    let Ends {
        shared,
        not_valid,
        nothing,
        sections,
    } = &ends;
    let found = [shared, not_valid, nothing, sections].map(Cell::get);
    let enough = [5, 5, 1, 80];
    let is_enough = found
        .iter()
        .zip(enough)
        .all(|(found, least)| *found >= least);
    assert!(is_enough, "{found:?} of {enough:?}");
}

fn publish_one<'a>(
    old: &Rows,
    drafted: &[Edit],
    theirs: &[Edit],
    ends: &'a Ends,
) -> Result<&'a Cell<u32>, TestCaseError> {
    let mut site = Site::empty();
    site.head(None, &as_json(old));
    let mut draft = site.open(1);
    let (mut wanted, mut touched) = (old.clone(), Rows::new());
    let mut gone = BTreeSet::new();
    for (record, number, says) in drafted {
        let (key, after) = (key(*record, *number), says.map(|says| row(*record, says)));
        // A draft takes no change that changes nothing.
        if wanted.get(&key) == after.as_ref() {
            continue;
        }
        draft = site.change(draft, &json!([[key.0, key.1, after]]));
        put(&mut wanted, key.clone(), after.clone());
        put(&mut touched, key.clone(), after.clone());
        if after.is_none() {
            gone.insert(key);
        } else {
            gone.remove(&key);
        }
    }
    let token = site.plan(draft).token;
    let mut new = old.clone();
    after(&mut new, theirs);
    site.head(Some(1), &as_json(&new));

    let answer = site.sections_for(&token);
    let rows: BTreeSet<_> = touched.keys().chain(&gone).collect();
    // Of each row, what its author read, what the head has now, and what comes of it.
    let expected = rows.iter().map(|key| {
        let of = |rows: &Rows| rows.get(*key).cloned();
        (key.1.clone(), Some(1), of(old), of(&new), of(&touched))
    });
    let planned = site.plan(draft).rows.into_iter();
    let planned = planned.map(|it| (it.row.key, it.read_in, it.read, it.before, it.after));
    prop_assert!(planned.eq(expected));
    let shared = rows.iter().filter(|row| old.get(**row) != new.get(**row));
    let shared: Vec<_> = shared
        .map(|row| (row.0.to_owned(), row.1.clone()))
        .collect();
    if !shared.is_empty() {
        let Err(PlanRefused::SameRows {
            head: Some(2),
            rows,
        }) = answer
        else {
            return Err(TestCaseError::fail(format!("{answer:?}")));
        };
        let rows = rows
            .first()
            .iter()
            .map(|row| (row.record.clone(), row.key.clone()));
        prop_assert_eq!(rows.collect::<Vec<_>>(), shared);
        return Ok(&ends.shared);
    }
    let mut merged = new.clone();
    merged.retain(|key, _| !gone.contains(key));
    merged.extend(touched);
    if !is_valid(&merged) {
        let is_refused = matches!(answer, Err(PlanRefused::NotValid { head: Some(2), .. }));
        prop_assert!(is_refused, "{:?}", answer);
        return Ok(&ends.not_valid);
    }
    if merged == new {
        prop_assert_eq!(answer, Err(PlanRefused::NothingToChange));
        return Ok(&ends.nothing);
    }
    let was = documents(&as_json(&new));
    let mut sections = documents(&as_json(&merged));
    sections.retain(|section| !was.contains(section));
    prop_assert_eq!(
        answer,
        Ok(ToPublish {
            draft,
            base: Some(2),
            sections
        })
    );
    Ok(&ends.sections)
}
