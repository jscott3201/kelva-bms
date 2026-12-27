//! The node journal, which has the events: what else is in it, and what a disk or a person does to it.

use std::time::UNIX_EPOCH;

use kelva_base::clock::Clock;
use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::id::ServiceId;
use kelva_base::journal::{self, Act, Body, Entry, EntryKind, NodeService, Stamps, Subject, Who};
use kelva_base::store::Store;
use serde::Serialize;
use serde_json::value::RawValue;

use super::{FAN_STATUS, Folder, Site, equipment, nowhere};

/// The times that the recorder of the events writes, on this clock.
pub fn stamps(clock: Clock) -> Stamps {
    let trust = SimulatedTrust::untrusted().trust();
    Stamps::new(clock, trust, nowhere::boot(), Some(1)).unwrap()
}

pub fn recorder_id() -> ServiceId {
    ServiceId::mint(UNIX_EPOCH, [7; 10]).unwrap()
}

/// What another part of the node has to say.
#[derive(Serialize)]
struct Other {
    number: u64,
}

impl Body for Other {
    const KIND: EntryKind = EntryKind::listed("api.other.said");
}

/// The text of an event.
#[derive(Clone, Serialize)]
#[serde(transparent)]
struct Told(Box<RawValue>);

impl Body for Told {
    const KIND: EntryKind = EntryKind::listed("faults.rule.answered");
}

/// Appends as many entries of another kind.
pub fn others(folder: &Folder, clock: Clock, count: u64) {
    let bodies = (0..count).map(|number| Other { number });
    append(folder, clock, NodeService::Node, bodies);
}

/// Appends entries about the fan, by this part of the node.
fn append<B: Body>(
    folder: &Folder,
    clock: Clock,
    service: NodeService,
    bodies: impl IntoIterator<Item = B>,
) {
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store
        .writer(&[journal::SHAPE, journal::SUBJECT_SHAPE])
        .unwrap();
    let stamps = stamps(clock);
    let entry = |body| {
        Entry::of(Act {
            stamp: stamps.now(),
            source: None,
            operation: None,
            actor: Who::Service {
                service,
                id: recorder_id(),
            }
            .into(),
            subject: Subject::of(equipment(1)),
            others: Vec::new(),
            outcome: None,
            body,
        })
    };
    let entries = bodies.into_iter().map(|body| entry(body).unwrap());
    let entries: Vec<_> = entries.collect();
    let appended = writer.change(|change| {
        entries
            .iter()
            .try_for_each(|entry| journal::append(change, entry).map(drop))
    });
    appended.unwrap();
}

/// The highest number that any entry has, and 0 when there is none.
pub fn last_entry(folder: &Folder) -> u64 {
    let last = "SELECT coalesce(max(sequence), 0) FROM base_journal";
    let store = rusqlite::Connection::open(folder.file()).unwrap();
    let last: i64 = store.query_row(last, [], |row| row.get(0)).unwrap();
    last.unsigned_abs()
}

/// Each of them is for the entries that a condition of SQLite says, such as `sequence = 2`.
impl Site {
    /// Appends as many entries of another kind, now.
    pub fn others(&self, count: u64) {
        others(&self.folder, self.clock.clock(), count);
    }

    /// Appends the last event as many times again, each with as many bytes. The name of an input is longer for it.
    pub fn events_again(&self, count: usize, bytes: usize) {
        let last = "SELECT body FROM base_journal WHERE kind = 'faults.rule.answered' \
                    ORDER BY sequence DESC LIMIT 1";
        let body: String = self.sqlite().query_row(last, [], |row| row.get(0)).unwrap();
        let longer = format!("{}{FAN_STATUS}", "x".repeat(bytes - body.len()));
        let body = body.replacen(FAN_STATUS, &longer, 1);
        assert_eq!(body.len(), bytes);
        let event = Told(RawValue::from_string(body).unwrap());
        let events = vec![event; count];
        append(
            &self.folder,
            self.clock.clock(),
            NodeService::EventRecorder,
            events,
        );
    }

    /// The highest number that any entry has, and 0 when there is none.
    pub fn last_entry(&self) -> u64 {
        last_entry(&self.folder)
    }

    /// Makes some entries unreadable, as a disk does that goes bad.
    pub fn spoil(&self, which: &str) {
        self.change_by_hand(&format!(
            "UPDATE base_journal SET body = 'nonsense' || body WHERE {which}"
        ));
    }

    /// Makes them as they were before [`spoil`](Self::spoil).
    pub fn mend(&self, which: &str) {
        self.change_by_hand(&format!(
            "UPDATE base_journal SET body = substr(body, 9) WHERE {which}"
        ));
    }

    /// Takes some entries away. What a rule said last is still known by its number.
    pub fn remove(&self, which: &str) {
        self.change_by_hand(&format!("DELETE FROM base_journal WHERE {which}"));
    }

    /// Puts an older copy of the store in place, in which this was the newest event.
    pub fn go_back_to(&self, sequence: u64) {
        self.remove(&format!("sequence > {sequence}"));
        self.change_by_hand(&format!(
            "UPDATE faults_newest_event SET (entry, session, due_ns)
            = (SELECT sequence, body ->> 'session', body ->> 'due_ns' FROM base_journal
                WHERE sequence = {sequence})"
        ));
    }

    /// Puts those of another life of the node in place of some entries.
    pub fn replace(&self, which: &str, other: &Self) {
        let file = other.folder.file();
        let file = file.to_str().unwrap();
        self.change_by_hand(&format!(
            "ATTACH '{file}' AS other;
            DELETE FROM base_journal WHERE {which};
            INSERT INTO base_journal SELECT * FROM other.base_journal WHERE {which};
            INSERT OR REPLACE INTO faults_newest_event SELECT * FROM other.faults_newest_event
                WHERE entry IN (SELECT sequence FROM base_journal WHERE {which})"
        ));
    }

    /// Makes the index by the kinds have an entry at the place of another number, as a disk does that goes bad. The entry itself
    /// stays as it is.
    pub fn misplace(&self, sequence: u64, place: u64) {
        let index = "base_journal_by_kind";
        let schema = "SELECT sql FROM sqlite_schema WHERE name = ?";
        let right: String = self
            .sqlite()
            .query_row(schema, [index], |row| row.get(0))
            .unwrap();
        let of_place = format!("iif(sequence = {sequence}, {place}, sequence))");
        let wrong = right.replace("sequence)", &of_place);
        assert_ne!(wrong, right);
        self.change_by_hand(&format!(
            "BEGIN; DROP INDEX {index}; {wrong}; PRAGMA writable_schema = ON;
            UPDATE sqlite_schema SET sql = '{right}' WHERE name = '{index}'; COMMIT"
        ));
    }

    /// Does what the node never does to its file.
    pub fn change_by_hand(&self, statements: &str) {
        self.sqlite().execute_batch(statements).unwrap();
    }
}
