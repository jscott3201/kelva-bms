//! What a prepared change does, and what it may hold.

use std::cell::Cell;

use rusqlite::types::Value;

use super::guard::{PART, all, note, notes_with, refused, service, text};
use super::*;
use crate::journal::NotAppended;

/// Stores a note once, however often it is asked to.
fn note_once(words: &str) -> Statement {
    let sql = "INSERT INTO base_note (words) SELECT :words \
        WHERE NOT EXISTS (SELECT * FROM base_note WHERE words = :words) RETURNING number";
    Statement::new(sql, vec![(":words", text(words))])
}

/// Every note gets one more letter. It gives no number back.
fn letter() -> Step {
    Step::Run(Statement::new(
        "UPDATE base_note SET words = words || :letter",
        vec![(":letter", text("!"))],
    ))
}

fn opened() -> (Folder, Store, ServiceWriter) {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let writer = service(&store, PATIENCE);
    (folder, store, writer)
}

#[test]
fn a_condition_that_changes_no_row_keeps_every_step_from_being_done() {
    let (folder, _store, mut writer) = opened();
    let change = Prepared::of(Some(note_once("one")), vec![letter()]).unwrap();
    assert_eq!(writer.change(&change), Ok(Done::Stored(None)));
    assert_eq!(notes(&folder), ["one!"]);
    let once = Prepared::of(Some(note_once("one!")), vec![letter()]).unwrap();
    assert_eq!(writer.change(&once), Ok(Done::AlreadyThere));
    // One that only looks changes no row either, whatever it finds.
    let looks = Statement::new("SELECT number FROM base_note", Vec::new());
    let looks = Prepared::of(Some(looks), vec![letter()]).unwrap();
    assert_eq!(writer.change(&looks), Ok(Done::AlreadyThere));
    assert_eq!(notes(&folder), ["one!"]);
}

#[test]
fn the_answer_has_the_number_of_the_last_thing_that_was_stored() {
    let (_folder, _store, mut writer) = opened();
    let mut stored = |condition, steps| {
        let change = Prepared::of(condition, steps).unwrap();
        writer.change(&change)
    };
    let step = |words| Step::Run(note(words));
    let number = |number| Ok(Done::Stored(number));
    assert_eq!(stored(Some(note("one")), Vec::new()), number(Some(1)));
    assert_eq!(
        stored(None, vec![step("two"), step("three")]),
        number(Some(3))
    );
    assert_eq!(
        stored(Some(note("four")), vec![step("five")]),
        number(Some(5))
    );
    assert_eq!(stored(None, vec![step("six"), letter()]), number(None));
    assert_eq!(stored(None, Vec::new()), number(None));
}

/// The file goes away in the last step, and is back.
#[test]
fn a_second_try_after_nobody_knew_stores_nothing_twice() {
    let (folder, store, mut writer) = opened();
    let (from, to) = (folder.log(), folder.0.join("away"));
    let goes = (from.clone(), to.clone());
    store.0.checkpointer.seams.at_a_commit(move || {
        let _ = fs::rename(&goes.0, &goes.1);
    });
    let change = Prepared::of(Some(note_once("one")), vec![Step::Run(note("two"))]).unwrap();
    assert_eq!(
        writer.change(&change),
        Err(ChangeError::NotKnown(StoreError::Gone))
    );
    store.0.checkpointer.seams.at_a_commit(|| ());
    fs::rename(&to, &from).unwrap();
    assert_eq!(writer.change(&change), Ok(Done::AlreadyThere));
    assert_eq!(notes(&folder), ["one", "two"]);
    assert_eq!(all(&writer.trips()), 0);
}

#[test]
fn a_change_holds_as_much_as_it_may_and_nothing_more() {
    let (_folder, _store, mut writer) = opened();
    let steps = |count| vec![Step::Run(note("one")); count];
    let most = Prepared::of(None, steps(MOST_STEPS)).unwrap();
    assert_eq!(writer.change(&most), Ok(Done::Stored(Some(4_096))));
    let too_many = Prepared::of(Some(note("one")), steps(MOST_STEPS));
    assert_eq!(too_many.map(drop), Err(StoreError::TooMuch));

    let long = |bytes| note(&"x".repeat(bytes));
    let half = MOST_BYTES / 2;
    assert!(Prepared::of(Some(long(half)), vec![Step::Run(long(half))]).is_ok());
    let blob = Statement::new("", vec![(":blob", Value::Blob(vec![0; half + 1]))]);
    let too_long = Prepared::of(Some(long(half)), vec![Step::Run(blob)]);
    assert_eq!(too_long.map(drop), Err(StoreError::TooMuch));
}

#[test]
fn a_statement_whose_values_are_not_those_of_its_parameters_stores_nothing() {
    let (folder, _store, mut writer) = opened();
    let sql = "INSERT INTO base_note (number, words) VALUES (:number, :words)";
    let (number, words) = ((":number", Value::Integer(7)), (":words", text("one")));
    for values in [
        vec![words.clone()],
        vec![number.clone(), words.clone(), (":more", Value::Null)],
        vec![number.clone(), (":word", text("one"))],
        vec![words.clone(), words.clone()],
    ] {
        let statement = Step::Run(Statement::new(sql, values.clone()));
        let change = Prepared::of(None, vec![Step::Run(note("before")), statement]);
        let changed = writer.change(&change.unwrap());
        assert!(
            matches!(
                changed,
                Err(ChangeError::NotStored(NotAppended::Store(
                    StoreError::Sqlite(_)
                )))
            ),
            "{values:?}: {changed:?}"
        );
    }
    // In any order.
    let right = Step::Run(Statement::new(sql, vec![words, number]));
    let right = Prepared::of(None, vec![right]).unwrap();
    assert_eq!(writer.change(&right), Ok(Done::Stored(None)));
    let numbers = open_to_read(&folder.file(), &[NOTES]).unwrap().query_row(
        "SELECT number, words FROM base_note",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    );
    assert_eq!(numbers, Ok((7, "one".to_owned())));
}

/// Its time can be over before any of them.
#[test]
fn nothing_is_done_after_a_look_that_says_no() {
    let (_folder, store, _writer) = opened();
    let mut core = store.writer(&[NOTES]).unwrap();
    let steps = ["two", "three"].map(|words| Step::Run(note(words)));
    let change = Prepared::of(Some(note("one")), steps.to_vec()).unwrap();
    for may in 0..=3 {
        let asked = Cell::new(0);
        let look = || {
            asked.set(asked.get() + 1);
            if asked.get() > may {
                Err(StoreError::Full)
            } else {
                Ok(())
            }
        };
        let done = core.change(|transaction| {
            let done = change.run(transaction, &[NOTES], &look);
            assert_eq!(notes_of(transaction)?.len(), may);
            // Nothing of it is kept, so that the next one begins with none.
            assert_eq!(done.is_ok(), may == 3);
            Err::<(), _>(StoreError::NoTable)
        });
        assert_eq!(done, Err(ChangeError::NotStored(StoreError::NoTable)));
    }
}

#[test]
fn a_table_that_somebody_altered_is_named() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let both = [LETTERS, NOTES];
    let mut writer = store.service_writer(PART, &both, PATIENCE).unwrap();
    for (alters, table) in [
        (
            "ALTER TABLE base_note RENAME COLUMN words TO letters",
            "base_note",
        ),
        (
            "ALTER TABLE base_writer RENAME COLUMN generation TO age",
            "base_writer",
        ),
    ] {
        drop(other(&folder, alters));
        let changed = writer.change(&notes_with(&["one"]));
        assert_eq!(changed, refused(StoreError::OtherShape(table)));
    }
}
