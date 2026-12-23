//! That what an entry says is what the store has, that the chain holds, and that nothing gets around it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod appending;
mod by_a_service;
mod checking;
mod entries;
mod exporting;
mod known;
mod reading;
mod trying_again;

use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row, ToSql};
use serde_json::{Value as Json, json};

use super::bytes::{COVERED, Value};
use super::*;
use crate::clock::{BootId, SimulatedClock};
use crate::id::{AgentId, DeviceId, EquipmentId, Id, Kind, PersonId, PointId, ServiceId};
use crate::store::tests::{Folder, other};
use crate::store::{ChangeError, Store, Writer, open_to_read};

/// A record that a test changes along with an entry. It is told apart from another one by its words.
const NOTES: Shape = Shape {
    name: "base_note",
    table: "CREATE TABLE base_note (words TEXT NOT NULL) STRICT",
    indexes: &[],
};

/// The tables of the journal, and the one of the record.
const TABLES: [Shape; 5] = [SHAPE, SUBJECT_SHAPE, SERVICE_SHAPE, IDENTITY_SHAPE, NOTES];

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

/// The columns that may be missing, by the note.
const MAY_MISS: &str = "start source_utc_us operation actor actor_name actor_sponsor actor_session \
    actor_origin actor_known outcome reason";

/// The entry of an act of an agent in which nothing is missing, with two ids beside its subject.
fn full() -> Entry {
    let (agent, person): (AgentId, PersonId) = (id(4), id(5));
    let (point, equipment, device): (PointId, EquipmentId, DeviceId) = (id(1), id(2), id(3));
    let entry = altered(|act| {
        act.source = Some(UNIX_EPOCH + Duration::from_secs(90));
        act.operation = Some("points.command");
        act.actor = Actor {
            who: Who::Agent {
                id: agent,
                name: Name::new("Tuner").unwrap(),
                sponsor: Some(person),
            },
            session: Some(Mark::new("token-1").unwrap()),
            origin: Some(Mark::new("10.0.0.7").unwrap()),
        };
        act.subject = Subject::of(point);
        act.others = vec![Subject::of(equipment), Subject::of(device)];
        act.outcome = Some(Outcome::Refused("out_of_range"));
        act.body = json!({ "asked": 21.5 });
    });
    entry.unwrap()
}

/// The entry of an act in which everything is missing that may be.
fn bare() -> Entry {
    let (clock, _) = stamps();
    let stamps = Stamps::new(clock.clock(), BootId::new("boot-1").unwrap(), None).unwrap();
    Entry::of(act(&stamps, json!({}))).unwrap()
}

/// The entry with the longest body, and with the most ids beside its subject, each as long as an id can be.
fn largest() -> Entry {
    let words = "x".repeat(LONGEST_BODY - r#"{"words":""}"#.len());
    let part = |back| {
        Subject::part(
            id::<crate::id::kind::Point>(1),
            u64::MAX - back,
            PartKind::FaultEpisode,
        )
    };
    let largest = altered(|act| {
        act.body = json!({ "words": words });
        act.others = (0..).take(MOST_OTHERS).map(part).collect();
    });
    largest.unwrap()
}

/// The store of a node that has ended, with these entries. The id of its journal has the number 9.
fn stored(entries: &[Entry]) -> Folder {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let append_all = |change: &Transaction<'_>| -> Result<(), NotAppended> {
        journal_id(change, id(9))?;
        for entry in entries {
            append(change, entry)?;
        }
        Ok(())
    };
    writer.change(append_all).unwrap();
    folder
}

/// Five entries. The first, the middle and the last one have everything, and two side rows each.
fn five() -> Folder {
    stored(&[full(), bare(), full(), bare(), full()])
}

/// A hundred entries on several pages. Each says its number as `<number>`.
fn a_hundred() -> Folder {
    let entries: Vec<Entry> = (1..=100).map(|it| entry(&format!("<{it}>"))).collect();
    stored(&entries)
}

/// The bytes of a page of the file.
const PAGE: usize = 4096;

/// The page of the file with the entry that says `<number>`, and the numbers of all that are on it.
fn page_with(folder: &Folder, number: i64) -> (usize, Vec<i64>) {
    let file = fs::read(folder.file()).unwrap();
    let page_of = |number: i64| {
        let words = format!("<{number}>");
        // The page that was the whole table once still has what was on it.
        let has_rows = |page: &[u8]| page[0] == 13;
        let has_it = |page: &[u8]| page.windows(words.len()).any(|it| it == words.as_bytes());
        let mut pages = file.chunks(PAGE);
        pages.position(|page| has_rows(page) && has_it(page))
    };
    let page = page_of(number);
    let on_it = (1..=100).filter(|it| page_of(*it) == page).collect();
    (page.unwrap(), on_it)
}

/// Damages the page with the entry that says `<number>`, and gives the number of the first entry on it.
fn damage_page_of(folder: &Folder, number: i64) -> i64 {
    let (page, on_it) = page_with(folder, number);
    damage_page(folder, page);
    on_it[0]
}

/// Damages one page of the file. The first has the number 0.
fn damage_page(folder: &Folder, page: usize) {
    let mut file = fs::read(folder.file()).unwrap();
    file[page * PAGE..][..PAGE].fill(0xEE);
    fs::write(folder.file(), file).unwrap();
}

/// Does something to the store that no node does.
fn tamper(folder: &Folder, does: &str) -> Connection {
    let rules = "PRAGMA ignore_check_constraints = ON; PRAGMA foreign_keys = OFF";
    other(folder, &format!("{rules}; {does}"))
}

/// Alters one column of an entry, and gives the entry the hash of what it says then.
fn rewrite(folder: &Folder, sequence: i64, column: &str, value: impl ToSql) {
    let other = tamper(folder, "");
    let set = |column: &str, value: &dyn ToSql| {
        let set = format!("UPDATE base_journal SET {column} = ? WHERE sequence = ?");
        other.execute(&set, (value, sequence)).unwrap();
    };
    set(column, &value);
    let row = "SELECT * FROM base_journal WHERE sequence = ?";
    let hash = other.query_row(row, [sequence], |row| {
        let others = others(&other, sequence);
        Ok(Digest::of(&bytes::of(&covered(row), &others)))
    });
    set("hash", hash.unwrap().as_bytes());
}
