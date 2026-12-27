//! That a difference, filled into a draft and published, makes the head what was wanted and nothing else.

use std::cell::Cell;
use std::collections::BTreeMap;

use kelva_base::id::kind;
use proptest::prelude::*;
use proptest::test_runner::TestRunner;
use rusqlite::Transaction;

use super::node_file::{by_the_file, publishes};
use super::*;
use crate::draft::filling::{Filled, NotFilled};
use crate::draft::tests::all_of_one::of_the_file;
use crate::draft::tests::text_id;
use crate::draft::{DraftRef, NotAChange, Source};
use crate::rows::tests::rows_of;
use crate::rows::{Difference, HeadRows, RowId, SiteRows};
use crate::section::Section;

/// The rows of a site: the record and the key of each, and what it says.
type State = BTreeMap<(&'static str, String), Value>;

/// What each of the rows says. `None` is for one that is not there.
type Picks = Vec<Option<usize>>;

/// The records, each with its section, and how many rows of each there can be.
const RECORDS: [(&str, Section); 4] = [
    ("point", Section::Drivers),
    ("device", Section::Drivers),
    ("point_meaning", Section::Model),
    ("role", Section::Access),
];
const KEYS: usize = 5;
const SAYS: usize = 5;

fn key(record: &str, number: usize) -> String {
    match record {
        "role" => format!("role {number}"),
        "device" => text_id::<kind::Device>(number as u8),
        _ => pt(number as u8),
    }
}

/// The first two are written in two ways and say the same. The others of a role are so long that few of them fit into a
/// call.
fn row(record: &str, says: usize) -> Value {
    let name = format!("Name {}", says.max(1));
    match record {
        "point" => {
            let after = [json!(1), json!(1.0), json!(2), json!(15e2), json!(0)];
            json!({ "name": name, "stale_after_ms": after[says] })
        }
        "device" => json!({ "name": name }),
        "point_meaning" => json!({ "class": name }),
        _ => {
            let right = ["read", "read", "command", "publish", "acknowledge"][says];
            let count = if says < 2 { 1 } else { 1_000 };
            let rights = (1000..1000 + count).map(|it| format!("{right}_{}{it}", "o".repeat(40)));
            json!({ "rights": rights.collect::<Vec<_>>() })
        }
    }
}

/// These rows, but for what a point means that is not there.
fn state(picks: &Picks) -> State {
    let names = RECORDS
        .iter()
        .flat_map(|(record, _)| (0..KEYS).map(move |it| (*record, it)));
    let rows = names.zip(picks);
    let rows = rows.filter_map(|((record, number), says)| {
        Some(((record, key(record, number)), row(record, (*says)?)))
    });
    let mut state: State = rows.collect();
    let points: Vec<_> = state
        .keys()
        .filter(|(record, _)| *record == "point")
        .cloned()
        .collect();
    state.retain(|(record, key), _| {
        *record != "point_meaning" || points.iter().any(|(_, point)| point == key)
    });
    state
}

fn records(state: &State) -> Value {
    let mut records = json!({});
    for ((record, key), row) in state {
        records[record][key] = row.clone();
    }
    records
}

fn is_in(sections: &[Section], record: &str) -> bool {
    let mut of = RECORDS.iter();
    of.any(|(name, section)| *name == record && sections.contains(section))
}

fn difference(site: &mut Site, sections: &[Section], wanted: &SiteRows) -> (HeadRows, Difference) {
    let read = |moment: &Transaction<'_>| HeadRows::read_by(&RULES, moment, sections);
    let head = site.writer.read(read).unwrap();
    let found = Difference::of_by(&RULES, head.clone(), wanted).unwrap();
    (head, found)
}

/// Fills the draft number 1 with all of it, as a start does.
fn fill(site: &mut Site, difference: &Difference) -> Result<DraftRef, NotFilled> {
    let by = site.by_the_file();
    let filler = site.opens_marked(1, of_the_file(difference.rows().len()), &by)?;
    let mut filled = Filled::Partly(filler);
    for call in difference.calls() {
        let Filled::Partly(filler) = filled else {
            panic!("it is whole before the last call");
        };
        filled = filler.add(&mut site.writer, &call, Source::Node, &by)?;
    }
    match filled {
        Filled::Whole(draft) => Ok(draft),
        Filled::Partly(_) => panic!("it is not whole after the last call"),
    }
}

/// How many of the cases have come to each of these.
#[derive(Default)]
struct Ends {
    nothing: Cell<u32>,
    removed: Cell<u32>,
    several_calls: Cell<u32>,
    first_revision: Cell<u32>,
    some_sections: Cell<u32>,
}

#[test]
fn a_difference_that_is_published_makes_the_head_what_was_wanted() {
    const LONG: usize = SAYS - 1;
    let rows = RECORDS.len() * KEYS;
    let ends = Ends::default();
    // These come to each of the ends in every run.
    let (all, access) = (&Section::ALL[..], &[Section::Access][..]);
    for (head, wanted, sections) in [
        (Some(1), None, all),
        (Some(1), Some(None), all),
        (None, Some(Some(LONG)), all),
        (Some(1), Some(Some(LONG)), access),
    ] {
        let head = head.map(|says| vec![Some(says); rows]);
        one_run(head, &vec![wanted; rows], sections, &ends).unwrap();
    }
    let Ends {
        nothing,
        removed,
        several_calls,
        first_revision,
        some_sections,
    } = &ends;
    let found = [
        nothing,
        removed,
        several_calls,
        first_revision,
        some_sections,
    ];
    assert_eq!(found.map(Cell::get), [1, 1, 2, 1, 1]);

    let config = ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let says = || prop::option::of(0..SAYS);
    let head = prop::option::weighted(0.75, prop::collection::vec(says(), rows));
    // `None` leaves the row as it is.
    let wanted = prop_oneof![
        2 => Just(vec![None; rows]),
        // More of the long ones than one call has room for.
        3 => Just(vec![Some(Some(LONG)); rows]),
        4 => prop::collection::vec(prop::option::of(says()), rows),
    ];
    let sections = prop_oneof![
        3 => Just(all.to_vec()),
        1 => Just(vec![Section::Drivers, Section::Model]),
        1 => Just(access.to_vec()),
    ];
    let run = TestRunner::new(config).run(&(head, wanted, sections), |(head, wanted, sections)| {
        one_run(head, &wanted, &sections, &ends)
    });
    run.unwrap();
}

fn one_run(
    picks: Option<Picks>,
    wanted: &[Option<Option<usize>>],
    sections: &[Section],
    ends: &Ends,
) -> Result<(), TestCaseError> {
    let count = |cell: &Cell<u32>, is_so: bool| cell.set(cell.get() + u32::from(is_so));
    let mut site = Site::empty();
    let was = picks.as_ref().map(state).unwrap_or_default();
    if picks.is_some() {
        site.head(None, &records(&was));
    }
    let stays = picks.unwrap_or_else(|| vec![None; wanted.len()]);
    let wanted = wanted.iter().zip(stays);
    let wanted = state(
        &wanted
            .map(|(other, stays)| other.unwrap_or(stays))
            .collect(),
    );
    let is_read = |(record, _): &&(&str, String)| is_in(sections, record);
    let of_these: State = wanted
        .into_iter()
        .filter(|(row, _)| is_read(&row))
        .collect();
    // The rest of the site is as it was.
    let mut expected: State = was.clone();
    expected.retain(|row, _| !is_read(&row));
    expected.extend(of_these.clone());

    let rows = rows_of(&records(&of_these));
    let (head, found) = difference(&mut site, sections, &rows);
    prop_assert_eq!(head.rows().len(), was.keys().filter(is_read).count());
    let is_same = documents(&records(&was)) == documents(&records(&expected));
    prop_assert_eq!(found.rows().is_empty(), is_same);
    count(&ends.nothing, is_same);
    if is_same {
        return Ok(());
    }
    count(
        &ends.removed,
        found.rows().iter().any(|row| row.after.is_none()),
    );
    count(&ends.several_calls, found.calls().count() > 1);
    count(&ends.first_revision, head.digests().is_none());
    count(&ends.some_sections, sections.len() < Section::ALL.len());

    // Another start that finds the same makes the same draft.
    let mut again = site.copy();
    let (_, found_again) = difference(&mut again, sections, &rows);
    prop_assert_eq!(&found_again, &found);
    let drafts = [&mut site, &mut again].map(|site| {
        let draft = fill(site, &found).unwrap();
        let digest = site.writer.read(|moment| draft::digest(moment, draft.id));
        (draft, digest.unwrap())
    });
    prop_assert_eq!(drafts[0], drafts[1]);

    let publisher = Publisher {
        subsystems: None,
        ..willing(&site)
    };
    let planned = publisher.plan(drafts[0].0.id).unwrap();
    prop_assert_eq!(&*planned.plan.rows, found.rows());
    let published = publishes(&publisher, &planned, by_the_file()).unwrap();
    prop_assert_eq!(super::head(&mut site).1, documents(&records(&expected)));
    // The next start finds nothing to do.
    let (head, found) = difference(&mut site, sections, &rows);
    prop_assert_eq!(head.digests(), Some(&published.revision));
    prop_assert!(found.rows().is_empty());
    Ok(())
}

/// Somebody publishes between the reading of the head and the draft. The value of the file does not go over theirs.
#[test]
fn a_difference_from_an_older_head_is_not_drafted_over_a_row_that_somebody_has_changed_since() {
    let points =
        |first: &str| json!({ "point": { pt(1): { "name": first }, pt(2): { "name": "Pump" } } });
    let mut site = Site::empty();
    site.head(None, &points("Fan"));
    let (_, found) = difference(&mut site, &Section::ALL, &rows_of(&points("Blower")));
    site.head(Some(1), &points("Heater"));
    let by = site.by_the_file();
    let mark = of_the_file(1);
    let (writer, declared) = (&mut site.writer, RULES.declared);
    let title = "The node file";
    let filler = crate::draft::filling::Filler::open_of(
        declared,
        writer,
        id(1),
        title,
        mark,
        found.read_in(),
        &by,
    );
    let call = found.calls().next().unwrap();
    let refused = filler
        .unwrap()
        .add(writer, &call, Source::Node, &by)
        .unwrap_err();
    let row = RowId {
        record: "point".to_owned(),
        key: pt(1),
    };
    let why = NotAChange::RowMoved { row, head: 2 };
    let refusal = DraftRefused::Change { at: 0, why };
    assert_eq!(refused.why, ChangeError::NotStored(refusal));
    assert_eq!(super::head(&mut site).1, documents(&points("Heater")));
}
