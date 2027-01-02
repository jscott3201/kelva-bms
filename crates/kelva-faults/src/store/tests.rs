//! That an event is stored once and with its row, and what is said when somebody has been at the file.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fs;
use std::num::NonZeroUsize;
use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kelva_base::journal::{Body, EntryKind, NodeService, PageEnd};
use kelva_base::store::{ChangeError, Done};
use kelva_runtime::frame::Answer;
use rusqlite::Connection;

use super::*;
use crate::event::AnswerEvent;
use crate::reader::EventReader;
use crate::tests::events::{append, by_hand, event, found, others, read_after, store};
use crate::tests::fan::{Folder, equipment, recorder_id, start};

fn clear() -> AnswerEvent {
    event(Answer::Clear)
}

fn numbers(folder: &Folder) -> Vec<u64> {
    let events = read_after(&folder.file(), 0).unwrap();
    events.iter().map(|stored| stored.sequence).collect()
}

/// Of the page after `sequence`: its numbers, that of the newest event and why it ends.
fn page(reader: &EventReader, sequence: u64) -> Result<(Vec<u64>, u64, PageEnd), StoreError> {
    let page = reader.after(sequence, NonZeroUsize::MAX)?;
    let numbers = page.events.iter().map(|stored| stored.sequence);
    Ok((numbers.collect(), page.newest, page.end))
}

/// The number that each row names, in the order of the rules.
fn named(folder: &Folder) -> Vec<u64> {
    let file = open_to_read(&folder.file()).unwrap();
    let rows = file.read(|moment| Newest::all(moment)).unwrap();
    rows.iter().map(|(.., newest)| newest.entry).collect()
}

#[test]
fn an_event_is_an_entry_of_the_recorder_about_its_equipment_and_its_row_has_the_number_of_that() {
    let folder = Folder::new();
    let mut writer = open_to_record(&folder.store()).unwrap();
    assert_eq!(store(&mut writer, &clear()), Done::Stored(Some(1)));
    assert_eq!(named(&folder), [1]);
    others(&folder, 5);
    assert_eq!(store(&mut writer, &clear()), Done::Stored(Some(7)));
    assert_eq!(named(&folder), [7]);
    assert_eq!(numbers(&folder), [1, 7]);

    let mut file = Connection::open(folder.file()).unwrap();
    let moment = file.transaction().unwrap();
    let entry = journal::entry_of_kind(&moment, "faults.rule.answered", 7).unwrap();
    assert_eq!(entry.subject, journal::Subject::of(equipment(1)));
    let by = journal::Who::Service {
        service: journal::NodeService::EventRecorder,
        id: recorder_id(),
    };
    assert_eq!(entry.actor, by.into());
    let (others, outcome) = (entry.others, entry.outcome);
    assert_eq!((others, outcome, entry.operation), (Vec::new(), None, None));
    assert_eq!((entry.civil, entry.start), (start(), Some(3)));
    assert!(!entry.recorded_late);
}

#[test]
fn a_second_try_stores_nothing_twice_also_when_a_newer_event_is_stored_by_then() {
    let folder = Folder::new();
    let mut writer = open_to_record(&folder.store()).unwrap();
    let [first, second] = [clear(), event(Answer::Fault)];
    assert_eq!(store(&mut writer, &first), Done::Stored(Some(1)));
    assert_eq!(store(&mut writer, &first), Done::AlreadyThere);
    assert_eq!(store(&mut writer, &second), Done::Stored(Some(2)));
    for event in [&first, &second, &first] {
        assert_eq!(store(&mut writer, event), Done::AlreadyThere);
    }
    assert_eq!((numbers(&folder), named(&folder)), (vec![1, 2], vec![2]));

    // A session counts its time anew, so its first event was due before the last one of the session before it.
    let next = AnswerEvent {
        session: 2,
        due: Duration::ZERO,
        ..clear()
    };
    assert_eq!(store(&mut writer, &next), Done::Stored(Some(3)));
    for event in [&next, &first, &second] {
        assert_eq!(store(&mut writer, event), Done::AlreadyThere);
    }
    assert_eq!((numbers(&folder), named(&folder)), (vec![1, 2, 3], vec![3]));
}

#[test]
fn an_event_that_was_refused_leaves_neither_an_entry_nor_a_row() {
    for table in ["base_journal", "faults_newest_event"] {
        let folder = Folder::new();
        let mut writer = open_to_record(&folder.store()).unwrap();
        let first = clear();
        store(&mut writer, &first);
        let refuses = format!(
            "CREATE TRIGGER refuses BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'no'); END"
        );
        let file = Connection::open(folder.file()).unwrap();
        file.execute_batch(&refuses).unwrap();
        let change = insertion(&clear(), &found(), recorder_id(), false).unwrap();
        let refused = writer.change(&change);
        assert!(
            matches!(refused, Err(ChangeError::NotStored(_))),
            "{refused:?}"
        );
        file.execute_batch("DROP TRIGGER refuses").unwrap();
        assert_eq!((numbers(&folder), named(&folder)), (vec![1], vec![1]));
        let latest = EventReader::open(&folder.file()).unwrap().latest();
        assert_eq!(latest.unwrap()[0].event, first);
    }
}

/// The disk holds what was written of the log until then.
#[test]
fn a_kill_after_any_page_of_the_change_leaves_the_entry_and_its_row_or_neither() {
    let folder = Folder::new();
    let mut writer = open_to_record(&folder.store()).unwrap();
    let [first, second] = [clear(), event(Answer::Fault)];
    let log = |folder: &Folder| folder.path().join("node.db-wal");
    let length = || fs::metadata(log(&folder)).unwrap().len();
    store(&mut writer, &first);
    let before = length();
    store(&mut writer, &second);
    let whole = length();
    assert!(whole > before + 2 * 4_096, "{before} to {whole}");
    let mut left_with = Vec::new();
    // Half a page of the log at a time, with the 24 bytes that each has before it.
    for length in (before..=whole).step_by((4_096 + 24) / 2) {
        let left = Folder::new();
        fs::copy(folder.file(), left.file()).unwrap();
        fs::copy(log(&folder), log(&left)).unwrap();
        let cut = fs::OpenOptions::new().write(true).open(log(&left)).unwrap();
        cut.set_len(length).unwrap();
        let mut writer = open_to_record(&left.store()).unwrap();
        let events = numbers(&left);
        assert_eq!(named(&left), [events.len() as u64]);
        // Whoever tries again after the start has it once.
        let again = store(&mut writer, &second);
        assert_eq!(again == Done::AlreadyThere, events == [1, 2]);
        assert_eq!((numbers(&left), named(&left)), (vec![1, 2], vec![2]));
        left_with.push(events.len());
    }
    assert!(left_with.is_sorted(), "{left_with:?}");
    assert_eq!((left_with[0], left_with.last()), (1, Some(&2)));
}

#[test]
fn without_its_row_a_rule_has_no_newest_event_until_the_next_one_and_the_ones_before_are_there() {
    let folder = Folder::new();
    let file = by_hand(&folder, &[clear(), clear()]);
    file.execute_batch("DELETE FROM faults_newest_event")
        .unwrap();
    let reader = EventReader::open(&folder.file()).unwrap();
    assert_eq!(reader.latest(), Ok(Vec::new()));
    assert_eq!(numbers(&folder), [1, 2]);
    // The recorder of the next start begins at the first session again.
    let mut writer = open_to_record(&folder.store()).unwrap();
    assert_eq!(store(&mut writer, &clear()), Done::Stored(Some(3)));
    let latest = reader.latest().unwrap();
    assert_eq!((latest.len(), latest[0].sequence), (1, 3));
}

/// Nobody has a row to compare with then.
#[test]
fn an_event_whose_row_is_taken_away_before_its_second_try_is_stored_once_more() {
    let folder = Folder::new();
    let event = clear();
    let file = by_hand(&folder, slice::from_ref(&event));
    file.execute_batch("DELETE FROM faults_newest_event")
        .unwrap();
    let mut writer = open_to_record(&folder.store()).unwrap();
    assert_eq!(store(&mut writer, &event), Done::Stored(Some(2)));
    assert_eq!(store(&mut writer, &event), Done::AlreadyThere);
}

#[test]
fn without_its_entry_the_newest_event_is_an_error_and_the_next_one_is_stored_behind_it() {
    let folder = Folder::new();
    let events = [clear(), clear(), clear()];
    let file = by_hand(&folder, &events);
    others(&folder, 1);
    file.execute_batch("DELETE FROM base_journal WHERE sequence = 3")
        .unwrap();
    let reader = EventReader::open(&folder.file()).unwrap();
    let missing = StoreError::Unreadable {
        sequence: 3,
        what: "entry",
    };
    assert_eq!(reader.latest(), Err(missing));
    assert_eq!((numbers(&folder), reader.newest()), (vec![1, 2], Ok(2)));
    let mut writer = open_to_record(&folder.store()).unwrap();
    assert_eq!(store(&mut writer, &events[2]), Done::AlreadyThere);
    assert_eq!(store(&mut writer, &clear()), Done::Stored(Some(5)));
    assert_eq!(reader.latest().unwrap()[0].sequence, 5);
}

#[test]
fn a_row_that_names_another_event_is_an_error_and_never_an_answer() {
    for (change, sequence, what) in [
        ("entry = 1", 1, "row"),
        ("entry = 3", 3, "row"),
        ("entry = 9", 9, "entry"),
        ("session = 7", 2, "row"),
        ("due_ns = 7", 2, "row"),
        ("rule = 'AHU-0040'", 2, "row"),
        ("equipment = 'eq_'", 2, "row"),
    ] {
        let folder = Folder::new();
        let file = by_hand(&folder, &[clear(), clear()]);
        others(&folder, 1);
        let changed = file.execute(&format!("UPDATE faults_newest_event SET {change}"), []);
        assert_eq!(changed, Ok(1));
        let latest = EventReader::open(&folder.file()).unwrap().latest();
        let error = StoreError::Unreadable { sequence, what };
        assert_eq!(latest, Err(error), "{change}");
    }
}

/// The store has no number for the session after it. With the same one again every event would count as stored.
#[test]
fn a_session_after_which_there_is_none_is_an_error_and_no_event_is_dropped_for_it() {
    let folder = Folder::new();
    let file = by_hand(&folder, &[clear()]);
    let highest = format!("UPDATE faults_newest_event SET session = {}", i64::MAX);
    let of = |file: &Connection| Newest::of(file, &clear().subject).unwrap().unwrap();
    assert_eq!(of(&file).next_session(), Ok(2));
    file.execute_batch(&highest).unwrap();
    let error = StoreError::Unreadable {
        sequence: 1,
        what: "session",
    };
    assert_eq!(of(&file).next_session(), Err(error));
}

#[test]
fn an_event_that_cannot_be_read_hides_none_of_the_others() {
    let folder = Folder::new();
    let file = by_hand(&folder, &[clear()]);
    others(&folder, 2);
    drop(by_hand(&folder, &[clear(), clear()]));
    file.execute_batch("UPDATE base_journal SET body = '{}' WHERE sequence = 4")
        .unwrap();
    let reader = EventReader::open(&folder.file()).unwrap();
    let after = |sequence| page(&reader, sequence);
    let unreadable = |sequence| StoreError::Unreadable {
        sequence,
        what: "entry",
    };
    assert_eq!(after(0), Ok((vec![1], 5, PageEnd::Damage)));
    assert_eq!(after(1), Err(unreadable(4)));
    assert_eq!(after(4), Ok((vec![5], 5, PageEnd::Newest)));
    // And back, from event to event.
    let up_to = |sequence| reader.up_to(sequence).map(|it| it.map(|it| it.sequence));
    assert_eq!(up_to(u64::MAX), Ok(Some(5)));
    assert_eq!(up_to(4), Err(unreadable(4)));
    assert_eq!((up_to(3), up_to(0)), (Ok(Some(1)), Ok(None)));
    // The last one can be read, and is the only one that is needed here.
    assert_eq!(reader.latest().unwrap()[0].sequence, 5);
    file.execute_batch("UPDATE base_journal SET body = '{}' WHERE sequence = 5")
        .unwrap();
    assert_eq!(reader.latest(), Err(unreadable(5)));
    assert_eq!(reader.newest(), Ok(5));
}

/// An event as another build may write it, with a field that this one does not know.
#[derive(serde::Serialize)]
struct OfAnotherBuild {
    said: &'static str,
}

impl Body for OfAnotherBuild {
    const KIND: EntryKind = EntryKind::listed("faults.rule.answered");
}

/// Nothing is wrong with its hash.
#[test]
fn an_event_whose_body_this_build_does_not_know_hides_none_of_the_others_and_is_named() {
    let folder = Folder::new();
    drop(by_hand(&folder, &[clear(), clear()]));
    let body = OfAnotherBuild { said: "clear" };
    append(&folder, NodeService::EventRecorder, [body]);
    drop(by_hand(&folder, &[clear()]));
    let reader = EventReader::open(&folder.file()).unwrap();
    let unreadable = StoreError::Unreadable {
        sequence: 3,
        what: "body",
    };
    assert_eq!(page(&reader, 0), Ok((vec![1, 2], 4, PageEnd::Damage)));
    assert_eq!(page(&reader, 2), Err(unreadable.clone()));
    assert_eq!(page(&reader, 3), Ok((vec![4], 4, PageEnd::Newest)));
    assert_eq!(reader.up_to(3), Err(unreadable));
}

#[test]
fn two_rules_on_one_piece_of_equipment_have_a_latest_event_each() {
    let folder = Folder::new();
    let by = |rule: &str, answer| {
        let mut event = event(answer);
        event.subject.rule = rule.to_owned();
        event
    };
    let events = [
        by("B", Answer::Fault),
        by("A", Answer::Fault),
        by("A", Answer::Clear),
    ];
    drop(by_hand(&folder, &events));
    let reader = EventReader::open(&folder.file()).unwrap();
    let latest = reader.latest().unwrap().into_iter();
    let latest: Vec<_> = latest
        .map(|stored| (stored.event.subject.rule, stored.event.answer))
        .collect();
    let expected = [("A", Answer::Clear), ("B", Answer::Fault)];
    assert_eq!(
        latest,
        expected.map(|(rule, answer)| (rule.to_owned(), answer))
    );
}

/// Nothing is wrong with the events then, and nobody may go on after them.
#[test]
fn a_table_that_was_altered_while_the_node_runs_is_named_and_no_event_is() {
    for (table, column) in [
        ("faults_newest_event", "session"),
        ("base_journal", "body"),
        ("base_journal", "kind"),
    ] {
        let folder = Folder::new();
        let file = by_hand(&folder, &[clear()]);
        let reader = EventReader::open(&folder.file()).unwrap();
        let stored = reader.latest();
        assert_eq!(stored.as_ref().map(Vec::len), Ok(1));
        let rename = |from: &str, to: &str| {
            let rename = format!("ALTER TABLE {table} RENAME COLUMN {from} TO {to}");
            file.execute_batch(&rename).unwrap();
        };
        rename(column, "aside");
        let altered = StoreError::OtherShape(table);
        assert_eq!(reader.latest(), Err(altered.clone()), "{column}");
        if table == "base_journal" {
            let page = reader.after(0, NonZeroUsize::MIN);
            assert_eq!(page.err(), Some(altered), "{column}");
        }
        rename("aside", column);
        assert_eq!(reader.latest(), stored);
    }
}

/// How the two are compared is tested where that is done.
#[test]
fn a_table_of_another_shape_is_refused() {
    let other_shape = Err(StoreError::OtherShape("faults_newest_event"));
    for (shape, expected) in [
        (TABLE.to_owned(), Ok(())),
        (TABLE.replace(" CHECK (session > 0)", ""), other_shape),
    ] {
        let folder = Folder::new();
        let store = folder.store();
        let other = Connection::open(folder.file()).unwrap();
        for table in [journal::SHAPE, journal::SUBJECT_SHAPE] {
            other.execute_batch(table.table).unwrap();
            for (_, index) in table.indexes {
                other.execute_batch(index).unwrap();
            }
        }
        other.execute_batch(&shape).unwrap();
        assert_eq!(open_to_record(&store).map(drop), expected);
        assert_eq!(open_to_read(&folder.file()).map(drop), expected);
    }
}

#[test]
fn a_reader_changes_nothing_and_finds_no_table_where_nobody_recorded() {
    let folder = Folder::new();
    let store = folder.store();
    let missing = open_to_read(&folder.file()).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    drop(open_to_record(&store).unwrap());
    let reader = open_to_read(&folder.file()).unwrap();
    let change = "UPDATE faults_newest_event SET session = 2";
    let refused = reader.read(|moment| Ok::<_, StoreError>(moment.execute(change, [])?));
    assert_eq!(refused, Err(StoreError::ReadOnly));
}

#[test]
fn whoever_reads_the_events_is_listed_by_the_store_as_faults_each_time() {
    let folder = Folder::new();
    drop(by_hand(&folder, &[clear()]));
    let store = folder.store();
    store.a_long_read_is(Duration::ZERO);
    let reader = EventReader::open(&folder.file()).unwrap();
    assert_eq!(reader.newest(), Ok(1));
    assert_eq!(reader.after(0, NonZeroUsize::MAX).unwrap().events.len(), 1);
    assert_eq!(reader.up_to(u64::MAX).unwrap().unwrap().sequence, 1);
    assert_eq!(reader.latest().unwrap().len(), 1);
    let long = store.read_times().long;
    let by: Vec<_> = long.iter().map(|read| read.by).collect();
    // The first one is the look at the tables.
    assert_eq!(by, ["faults"; 5]);
}

/// How many steps SQLite takes for the number of the newest event, for a page and for the way back from it.
fn steps(folder: &Folder) -> [u64; 3] {
    let steps = Arc::new(AtomicU64::new(0));
    let mut reader = EventReader::open(&folder.file()).unwrap();
    let counted = Arc::clone(&steps);
    let count = move || _ = counted.fetch_add(1, Ordering::Relaxed);
    reader.reader_mut().at_each_step(count).unwrap();
    let after = |ask: &dyn Fn()| {
        ask();
        steps.swap(0, Ordering::Relaxed)
    };
    [
        after(&|| assert_eq!(reader.newest(), Ok(3))),
        after(&|| assert_eq!(reader.after(1, NonZeroUsize::MAX).unwrap().events.len(), 2)),
        after(&|| assert_eq!(reader.up_to(u64::MAX).unwrap().unwrap().sequence, 3)),
    ]
}

#[test]
fn ten_thousand_entries_of_other_kinds_after_the_newest_event_cost_no_step_more() {
    // It begins with one, because the first is a neighbour of the events in the index and SQLite takes one step to look at it.
    // From then on the count must not grow.
    let [one, many] = [1, 10_000].map(|count| {
        let folder = Folder::new();
        drop(by_hand(&folder, &[clear(), clear(), clear()]));
        others(&folder, count);
        steps(&folder)
    });
    assert_eq!(one, many);
}

#[test]
fn the_tables_of_the_other_crates_are_left_alone() {
    let folder = Folder::new();
    let store = folder.store();
    let other = Connection::open(folder.file()).unwrap();
    other
        .execute_batch("CREATE TABLE points_claim (x); INSERT INTO points_claim VALUES (1)")
        .unwrap();
    drop(open_to_record(&store).unwrap());
    drop(open_to_record(&store).unwrap());
    let rows: i64 = other
        .query_row("SELECT count(*) FROM points_claim", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn an_error_says_what_is_wrong_in_words() {
    let errors = [
        StoreError::Busy,
        StoreError::Full,
        StoreError::ReadOnly,
        StoreError::Gone,
        StoreError::OtherProgram,
        StoreError::OtherShape("faults_newest_event"),
        StoreError::NoTable,
        StoreError::Setting("synchronous"),
        StoreError::NotOpen(Box::new(StoreError::NoTable)),
        StoreError::HeldTooLong(Duration::from_millis(1_500)),
        StoreError::TooMuch,
        StoreError::NoGeneration(Box::new(StoreError::NoTable)),
        StoreError::Replaced,
        StoreError::Unreadable {
            sequence: 7,
            what: "body",
        },
        StoreError::Sqlite("disk I/O error".to_owned()),
    ];
    let words: std::collections::BTreeSet<_> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(words.len(), errors.len());
    let too_long = StoreError::HeldTooLong(Duration::from_millis(1_500)).to_string();
    assert!(too_long.contains(" longer than 1.5 s "), "{too_long}");
    // The reason of the node's store is the reason here.
    let gone = || Box::new(store::StoreError::Gone);
    for (error, expected) in [
        (
            store::StoreError::NotOpen(gone()),
            StoreError::NotOpen(Box::new(StoreError::Gone)),
        ),
        (
            store::StoreError::NoGeneration(gone()),
            StoreError::NoGeneration(Box::new(StoreError::Gone)),
        ),
    ] {
        let error = StoreError::from(error);
        assert_eq!(error, expected);
        let words = error.to_string();
        assert!(words.ends_with(&StoreError::Gone.to_string()), "{words}");
    }
}
