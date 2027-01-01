//! That what an entry says is what the store has, that the chain holds, and that nothing gets around it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod appending;
mod by_a_service;
mod checking;
mod entries;
mod exporting;
mod kinds;
mod known;
mod listed;
mod newest;
mod of_kind;
mod reading;
mod trying_again;

use std::fs::{self, OpenOptions};
use std::time::{Duration, UNIX_EPOCH};

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row, ToSql};
use serde_json::{Value as Json, json};

use super::bytes::{COVERED, Value};
use super::check::Entries;
use super::*;
use crate::clock::trust::{ClockTrust, SimulatedTrust};
use crate::clock::{BootId, SimulatedClock};
use crate::id::{AgentId, DeviceId, EquipmentId, Id, Kind, PersonId, PointId, ServiceId};
use crate::redacted::Personal;
use crate::store::tests::{self as store_tests, Folder, other};
use crate::store::{self, ChangeError, Store, Writer, open_to_read};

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

/// Whoever checks the journal or exports it.
fn read(folder: &Folder) -> store::Reader {
    open_to_read(&folder.file(), "base", &TABLES).unwrap()
}

/// A plain connection that only reads.
fn plain(folder: &Folder) -> Connection {
    store_tests::plain(folder, &TABLES)
}

/// The answers to a question for one text.
fn ask(folder: &Folder, question: &str) -> Vec<String> {
    let reader = plain(folder);
    let mut question = reader.prepare(question).unwrap();
    let answers = question.query_map([], |row| row.get(0)).unwrap();
    answers.map(Result::unwrap).collect()
}

/// The answer for a clock that nobody trusts.
fn untrusted() -> ClockTrust {
    SimulatedTrust::untrusted().trust()
}

/// A clock that stands 100 seconds after 1970, and the stamps of the start number 7 by it.
fn stamps() -> (SimulatedClock, Stamps) {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(100));
    let boot = BootId::new("boot-1").unwrap();
    let stamps = Stamps::new(clock.clock(), untrusted(), boot, Some(7)).unwrap();
    (clock, stamps)
}

/// The kind of most entries here, with any body.
impl Body for Json {
    const KIND: EntryKind = EntryKind::listed("base.example.seen");
}

/// Kinds beside that one.
const KINDS: [&str; 3] = ["base.example.a", "base.example.b", "base.example.c"];

/// The body of the kind with this place in [`KINDS`].
struct Of<const PLACE: usize>(Json);

impl<const PLACE: usize> serde::Serialize for Of<PLACE> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<const PLACE: usize> Body for Of<PLACE> {
    const KIND: EntryKind = EntryKind::listed(KINDS[PLACE]);
}

/// The entry of the kind with this place in [`KINDS`] that says `<number>`.
fn of_kind(place: usize, number: usize) -> Entry {
    let body = json!({ "words": format!("<{number}>") });
    let stamps = stamps().1;
    let entry = match place {
        0 => Entry::of(act(&stamps, Of::<0>(body))),
        1 => Entry::of(act(&stamps, Of::<1>(body))),
        _ => Entry::of(act(&stamps, Of::<2>(body))),
    };
    entry.unwrap()
}

/// An act with nothing that may be missing, and this body.
fn act<B: Body>(stamps: &Stamps, body: B) -> Act<B> {
    Act {
        stamp: stamps.now(),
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

const SECOND: Duration = Duration::from_secs(1);

/// A check from the beginning to the end, for which no time passes.
fn check(folder: &Folder) -> Checked {
    check_by(&read(folder))
}

fn check_by(reader: &store::Reader) -> Checked {
    let clock = stamps().0.clock();
    check_chain(reader, ChainPlace::BEGINNING, SECOND, &clock)
}

/// Every entry of the journal: its number and its body, after its hash and that of the one before it were worked out
/// again from what the store has.
fn checked(folder: &Folder) -> Vec<(i64, Json)> {
    let reader = plain(folder);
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
            origin: Some(Personal::new(Mark::new("10.0.0.7").unwrap())),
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
    let stamps = Stamps::new(
        clock.clock(),
        untrusted(),
        BootId::new("boot-1").unwrap(),
        None,
    )
    .unwrap();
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
    let has = |page: &[u8], number: i64| {
        let words = format!("<{number}>");
        page.windows(words.len()).any(|it| it == words.as_bytes())
    };
    // The page that was the whole table once still has what was on it.
    let mut pages = file.chunks(PAGE);
    let page = pages.position(|page| page[0] == 13 && has(page, number));
    let page = page.unwrap();
    let on_it = (1..=500).filter(|it| has(&file[page * PAGE..][..PAGE], *it));
    (page, on_it.collect())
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

/// The page of the file from which all the others of a table or an index are found.
fn root_of(folder: &Folder, name: &str) -> usize {
    let root = format!("SELECT CAST(rootpage AS TEXT) FROM sqlite_schema WHERE name = '{name}'");
    ask(folder, &root)[0].parse::<usize>().unwrap() - 1
}

/// Damages the page of the index by the kinds from which all the others are found.
fn damage_the_index_by_kind(folder: &Folder) {
    damage_page(folder, root_of(folder, "base_journal_by_kind"));
}

/// So many entries on one page. Each says its number as `<number>`.
fn so_many(count: u8) -> Folder {
    let entries: Vec<Entry> = (1..=count).map(|it| entry(&format!("<{it}>"))).collect();
    stored(&entries)
}

/// Gives the row at this place of a page of the table another number, as the disk would. The first has the place 1.
fn renumber(folder: &Folder, page: usize, place: u8, number: u8) {
    let mut file = fs::read(folder.file()).unwrap();
    let page = &mut file[page * PAGE..][..PAGE];
    // The places of the rows are after the eight bytes of the head, and a row begins with two bytes for its length.
    let at = 6 + 2 * usize::from(place);
    let row = usize::from(page[at]) * 256 + usize::from(page[at + 1]);
    // A number above that takes two bytes.
    assert!(page[row + 2].max(number) < 128);
    page[row + 2] = number;
    fs::write(folder.file(), file).unwrap();
}

/// The numbers for which SQLite finds a row with the right hash.
fn that_can_be_found(folder: &Folder) -> Vec<u64> {
    let raw = plain(folder);
    let moment = raw.unchecked_transaction().unwrap();
    let mut entries = Entries::of(&moment).unwrap();
    let mut can_be = |it: &i64| matches!(entries.read(*it, |_| ()), Ok(Some(())));
    let found = (1..=130).filter(|it| can_be(it));
    found.map(i64::unsigned_abs).collect()
}

/// The entries 1 to 4 and 85 to 100 on one page, with its number and theirs.
fn with_a_wide_hole() -> (Folder, usize, Vec<i64>) {
    let folder = a_hundred();
    let hole = "DELETE FROM base_journal WHERE sequence BETWEEN 5 AND 84; VACUUM";
    drop(tamper(&folder, hole));
    let (page, on_it) = page_with(&folder, 90);
    assert_eq!(on_it.len(), 20);
    (folder, page, on_it)
}

/// What `opens` opens to read, of which the disk gives an error for the page with the entry `number` and for no other.
fn with_a_bad_page<R>(
    folder: &Folder,
    number: i64,
    opens: impl FnOnce(&Folder) -> R,
) -> (R, Writer, Store) {
    let write = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE sequence =";
    with_a_bad_page_after(folder, &format!("{write} {number}"), opens)
}

/// The same for the one page that `write` alters. The log has only this page, and is cut short under a reader that is open.
/// SQLite does not say that the file is damaged. The writer has the page in its memory. Whoever opens the store later finds
/// the page as it was before.
fn with_a_bad_page_after<R>(
    folder: &Folder,
    write: &str,
    opens: impl FnOnce(&Folder) -> R,
) -> (R, Writer, Store) {
    let (store, mut writer) = open(folder);
    does_with(&mut writer, write);
    let reader = opens(folder);
    let log = OpenOptions::new().write(true).open(folder.log()).unwrap();
    log.set_len(log.metadata().unwrap().len() - 1).unwrap();
    (reader, writer, store)
}

fn does_with(writer: &mut Writer, does: &str) {
    let done = writer.change(|change| Ok::<_, StoreError>(change.execute_batch(does)?));
    done.unwrap();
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
