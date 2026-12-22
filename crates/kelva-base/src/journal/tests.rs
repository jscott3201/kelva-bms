//! That what an entry says is what the store has, that the chain holds, and that nothing gets around it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod appending;
mod entries;
mod known;
mod trying_again;

use std::time::{Duration, UNIX_EPOCH};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};
use serde_json::{Value as Json, json};

use super::bytes::{COVERED, Value};
use super::*;
use crate::clock::{BootId, SimulatedClock};
use crate::id::{DeviceId, EquipmentId, Id, Kind, PointId, ServiceId};
use crate::store::tests::{Folder, other};
use crate::store::{ChangeError, Store, Writer, open_to_read};

/// A record that a test changes along with an entry. It is told apart from another one by its words.
const NOTES: Shape = Shape {
    name: "base_note",
    table: "CREATE TABLE base_note (words TEXT NOT NULL) STRICT",
    indexes: &[],
};

/// The tables of the journal, and the one of the record.
const TABLES: [Shape; 4] = [SHAPE, SUBJECT_SHAPE, SERVICE_SHAPE, NOTES];

/// The id number `number` of its kind.
fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The store of a node that starts, and its writer.
fn open(folder: &Folder) -> (Store, Writer) {
    let store = Store::open(&folder.file()).unwrap();
    let writer = store.writer(&TABLES).unwrap();
    (store, writer)
}

/// A connection that only reads.
fn read(folder: &Folder) -> Connection {
    open_to_read(&folder.file(), &TABLES).unwrap()
}

/// The answers to a question for one text.
fn ask(folder: &Folder, question: &str) -> Vec<String> {
    let reader = read(folder);
    let mut question = reader.prepare(question).unwrap();
    let answers = question.query_map([], |row| row.get(0)).unwrap();
    answers.map(Result::unwrap).collect()
}

/// A clock that stands 100 seconds after 1970, and the stamps of the start number 7 by it.
fn stamps() -> (SimulatedClock, Stamps) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(100));
    let stamps = Stamps::new(clock.clock(), BootId::new("boot-1").unwrap(), Some(7)).unwrap();
    (clock, stamps)
}

/// An act with nothing that may be missing, and this body.
fn act(stamps: &Stamps, body: Json) -> Act<Json> {
    Act {
        stamp: stamps.now(),
        kind: "base.example.seen",
        source: None,
        operation: None,
        actor: Who::AtTheDevice.into(),
        subject: Subject::of(id::<crate::id::kind::Device>(3)),
        others: Vec::new(),
        outcome: None,
        body,
    }
}

/// The entry of that act after `alter` has changed something in it.
fn altered(alter: impl FnOnce(&mut Act<Json>)) -> Result<Entry, NotAnEntry> {
    let mut act = act(&stamps().1, json!({}));
    alter(&mut act);
    Entry::of(act)
}

/// The entry of an act that says this.
fn entry(words: &str) -> Entry {
    altered(|act| act.body = json!({ "words": words })).unwrap()
}

/// Stores `words` and the entry of them in one change.
fn store_both(writer: &mut Writer, words: &str) -> Result<u64, ChangeError<NotAppended>> {
    let entry = entry(words);
    writer.change(|change| {
        note(change, words)?;
        append(change, &entry)
    })
}

fn note(change: &Transaction<'_>, words: &str) -> Result<(), StoreError> {
    change.execute("INSERT INTO base_note (words) VALUES (?)", [words])?;
    Ok(())
}

/// Every entry of the journal: its number and its body, after its hash and that of the one before it were worked out
/// again from what the store has.
fn checked(folder: &Folder) -> Vec<(i64, Json)> {
    let reader = read(folder);
    let mut all = reader
        .prepare("SELECT * FROM base_journal ORDER BY sequence")
        .unwrap();
    let mut rows = all.query([]).unwrap();
    let (mut found, mut previous) = (Vec::new(), [0; 32]);
    while let Some(row) = rows.next().unwrap() {
        let sequence = row.get("sequence").unwrap();
        assert_eq!(row.get::<_, [u8; 32]>("previous_hash").unwrap(), previous);
        previous = row.get("hash").unwrap();
        let hash = Digest::of(&bytes::of(&covered(row), &others(&reader, sequence)));
        assert_eq!(*hash.as_bytes(), previous, "the hash of {sequence}");
        let body: String = row.get("body").unwrap();
        found.push((sequence, serde_json::from_str(&body).unwrap()));
    }
    found
}

/// The columns of a row that its hash covers.
fn covered<'a>(row: &'a Row<'_>) -> [Value<'a>; COVERED] {
    std::array::from_fn(|column| match row.get_ref(column).unwrap() {
        ValueRef::Null => Value::Missing,
        ValueRef::Integer(number) => Value::Integer(number),
        ValueRef::Text(text) => std::str::from_utf8(text).unwrap().into(),
        ValueRef::Blob(blob) => Value::Blob(blob),
        ValueRef::Real(real) => panic!("{real}"),
    })
}

/// The rows of the side table for an entry.
fn others(reader: &Connection, sequence: i64) -> Vec<Subject> {
    let rows = "SELECT subject, subject_kind FROM base_journal_subject WHERE sequence = ? ORDER BY subject";
    let mut rows = reader.prepare(rows).unwrap();
    let rows = rows.query_map([sequence], |row| {
        Ok(Subject::as_stored(row.get(0)?, row.get(1)?))
    });
    rows.unwrap().map(Result::unwrap).collect()
}

/// The bodies' words, with the numbers, that [`store_both`] has stored.
fn words(folder: &Folder) -> Vec<(i64, String)> {
    let words = |(number, body): (i64, Json)| (number, body["words"].as_str().unwrap().to_owned());
    checked(folder).into_iter().map(words).collect()
}

/// The words of the records.
fn notes(folder: &Folder) -> Vec<String> {
    ask(folder, "SELECT words FROM base_note ORDER BY rowid")
}

fn numbered(words: &[&str]) -> Vec<(i64, String)> {
    let words = words.iter().map(|it| (*it).to_owned());
    (1..).zip(words).collect()
}
