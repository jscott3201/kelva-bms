//! What is in the store after a stop, and what is not. The snapshots have made-up bytes, which only an engine would look into.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod changes;
mod threads;

use std::path::PathBuf;
use std::{fs, iter};

use kelva_base::clock::SimulatedClock;
use kelva_base::store::faults::At;
use kelva_base::store::{BUSY_TIMEOUT, MOST_BYTES, MOST_STEPS};
use kelva_base::supervision::Pulse;
use rusqlite::Connection;

use super::*;
use crate::record::tests::Folder;
use crate::snapshot::tests::{equipment, name, start, written_by};
use crate::snapshot::{Checked, Refusal, Snapshot, look_up};
use crate::tests::made_up_rule;

/// The start that captures in these tests, and the one before it.
const THIS: u64 = 7;
const EARLIER: u64 = 6;

/// A store, and the state writer of the start [`THIS`] with its captures.
struct Site {
    folder: Folder,
    clock: SimulatedClock,
    captures: Captures,
}

impl Site {
    /// One in which an earlier start has stored a snapshot of each of these instances.
    fn with_earlier(instances: impl IntoIterator<Item = u16>) -> Self {
        let site = Self::of(EARLIER, Folder::new());
        for number in instances {
            let snapshot = written_by(EARLIER, &name(number), b"earlier");
            site.captures.put(snapshot);
        }
        site.stops();
        assert_eq!(site.captures.lost(), None);
        Self::of(THIS, site.folder)
    }

    /// One whose start has this number.
    fn of(number: u64, folder: Folder) -> Self {
        Self {
            folder,
            clock: SimulatedClock::starting_at(made_up_rule::start()),
            captures: Captures::of(start(number)),
        }
    }

    fn store(&self) -> Store {
        Store::open(&self.folder.file()).unwrap()
    }

    fn writer(&self) -> StateWriter {
        self.writer_on(&self.store())
    }

    /// One that a test can put faults into, by this `store`.
    fn writer_on(&self, store: &Store) -> StateWriter {
        StateWriter::open(store, &self.captures, &self.clock.clock()).unwrap()
    }

    /// Puts a snapshot of this instance in, which takes about so many bytes.
    fn captures(&self, instance: u16, bytes: usize) {
        self.captures.put(of_bytes(instance, bytes));
    }

    /// A stop that nothing is in the way of, on the thread of the test.
    fn stops(&self) {
        self.writer().finish(self.now());
    }

    fn now(&self) -> MonotonicTime {
        self.clock.clock().now().monotonic()
    }

    fn by_hand(&self, does: &str) {
        self.folder.by_hand(does);
    }

    fn found(&self, instance: u16) -> Result<Checked, Refusal> {
        found(&self.folder, instance, THIS + 1)
    }

    /// What there is of the next start's, among these instances.
    fn found_of(&self, instances: impl IntoIterator<Item = u16>) -> Vec<u16> {
        let instances = instances.into_iter();
        instances.filter(|it| self.found(*it).is_ok()).collect()
    }
}

/// More than a third of a change, and less than half of one.
const LARGE: usize = MOST_BYTES * 2 / 5;

/// What the start with this number finds of the instance.
fn found(folder: &Folder, instance: u16, number: u64) -> Result<Checked, Refusal> {
    let store = Store::open(&folder.file()).unwrap();
    let mut writer = store.writer(&[snapshot::SHAPE]).unwrap();
    writer.read(|moment| look_up(moment, &name(instance), &start(number)))
}

/// How many rows the start with this number has in the store.
fn rows_of(folder: &Folder, number: u64) -> usize {
    let reader = Connection::open(folder.file()).unwrap();
    let count = "SELECT count(*) FROM runtime_snapshot WHERE start = ?";
    let count = reader.query_row(count, [number.cast_signed()], |row| row.get::<_, i64>(0));
    usize::try_from(count.unwrap()).unwrap()
}

/// One of [`THIS`] start that takes so many bytes of a change.
fn of_bytes(instance: u16, bytes: usize) -> Snapshot {
    let (name, empty) = (name(instance), written_by(THIS, &name(instance), b""));
    let snapshot = written_by(THIS, &name, &vec![0xAB; bytes - empty.bytes()]);
    assert_eq!(snapshot.bytes(), bytes);
    snapshot
}

/// Makes the store refuse every row of this instance, as it refuses all of them when the disk is full.
fn refuses(instance: u16) -> String {
    format!(
        "CREATE TRIGGER refuses BEFORE INSERT ON runtime_snapshot WHEN NEW.equipment = '{}'
         BEGIN SELECT RAISE(ABORT, 'no'); END",
        equipment(instance)
    )
}

/// The store has no number left for the next state writer, and refuses it as a busy one does. That needs no wait here.
const NO_MORE_GENERATIONS: &str = "UPDATE base_writer SET generation = 9223372036854775807";

const ROOM_AGAIN: &str = "UPDATE base_writer SET generation = 1";
