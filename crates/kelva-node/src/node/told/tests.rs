//! What the journal and the rows have of the health over looks and starts, with a store that takes changes, refuses them or
//! gives no answer.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod bodies;
mod by_hand;
mod closed;
mod damage;
mod gone;
mod histories;
mod looks;
mod lost;
mod many;
mod states;
mod table;
mod unreadable;

use std::time::UNIX_EPOCH;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::id::{DeviceId, ID_LEN, NetworkId};
use kelva_base::journal::{SHAPE as JOURNAL, SUBJECT_SHAPE};
use kelva_base::store::{Done, Prepared, SERVICE_LIMIT, ServiceWriter, Store, StoreError};
use kelva_drivers::contract::{
    DeviceHealth, DeviceIdentity, DeviceState, NetworkHealth, NetworkState, Replacement, Usage,
};
use rusqlite::Connection;
use serde_json::Value as Json;

use super::*;
use crate::node::journal::Journal;
use crate::node::tests::building::{Folder, Log};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

fn network_id() -> NetworkId {
    NetworkId::mint(UNIX_EPOCH, [1; 10]).unwrap()
}

/// The device with this number. They are in the order of their numbers.
fn device_id(number: u16) -> DeviceId {
    let [high, low] = number.to_be_bytes();
    DeviceId::mint(UNIX_EPOCH, [high, low, 0, 0, 0, 0, 0, 0, 0, 1]).unwrap()
}

/// A device that nothing is wrong with.
fn device(number: u16, at: Moment) -> DeviceHealth {
    DeviceHealth {
        device: device_id(number),
        identity: None,
        state: DeviceState::Online,
        since: at,
        changes: 0,
        last_answer: None,
        missed: 0,
        last_error: None,
        replacements: 0,
        last_replacement: None,
        points: 1,
        points_down: 0,
    }
}

/// A network that is up, with the devices 0 to `count`.
fn network(count: u16, at: Moment) -> NetworkHealth {
    NetworkHealth {
        network: network_id(),
        state: NetworkState::Up,
        since: at,
        changes: 0,
        restarts: 0,
        reopened: 0,
        last_failure: None,
        usage: Usage::default(),
        late_polls: 0,
        superseded: 0,
        unrecorded: 0,
        devices: (0..count).map(|number| device(number, at)).collect(),
    }
}

/// What the tests need of an entry.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    number: i64,
    subject: String,
    body: Json,
    is_late: bool,
    /// When it was told, in seconds since the site began.
    at: i64,
}

impl Told {
    /// From which state to which one, the second of the trouble, and the count of the changes.
    fn says(&self) -> (&str, &str, i64, u64) {
        let word = |field: &str| self.body[field].as_str().unwrap();
        let since = self.body["since_utc_us"].as_i64().unwrap() / 1_000_000;
        let changes = self.body["changes"].as_u64().unwrap();
        (word("before"), word("after"), since, changes)
    }

    fn says_owned(&self) -> (String, String, i64, u64) {
        let (before, after, since, changes) = self.says();
        (before.to_owned(), after.to_owned(), since, changes)
    }
}

/// The store of a service, in a folder of its own.
struct Kept {
    writer: ServiceWriter,
    store: Store,
    /// It is below the store, which has to close first.
    folder: Folder,
}

fn service(store: &Store) -> ServiceWriter {
    let shapes = [rows::SHAPE, JOURNAL, SUBJECT_SHAPE];
    let writer = store.service_writer("health_events", &shapes, SERVICE_LIMIT);
    writer.unwrap()
}

impl Kept {
    fn new() -> Self {
        Self::open(Folder::new())
    }

    /// The store that is in this folder, or a new one.
    fn open(folder: Folder) -> Self {
        let store = Store::open(&folder.store()).unwrap();
        let writer = service(&store);
        Self {
            writer,
            store,
            folder,
        }
    }

    /// Does this to the file as somebody does who passes over the rules of the table.
    fn by_hand(&self, does: &str) {
        let other = Connection::open(self.folder.store()).unwrap();
        other
            .pragma_update(None, "ignore_check_constraints", true)
            .unwrap();
        other.execute_batch(does).unwrap();
    }

    /// Every row, as subject, state and number.
    fn rows(&self) -> Vec<(String, String, i64)> {
        let other = Connection::open(self.folder.store()).unwrap();
        let sql = "SELECT subject, state, entry FROM node_told_health ORDER BY subject";
        let mut query = other.prepare(sql).unwrap();
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)));
        rows.unwrap().map(Result::unwrap).collect()
    }

    /// Every entry of the two kinds.
    fn told(&self) -> Vec<Told> {
        let other = Connection::open(self.folder.store()).unwrap();
        let sql = "SELECT sequence, subject, body, recorded_late, at_utc_us / 1000000 FROM base_journal
            WHERE kind IN ('node.network.health_changed', 'node.device.health_changed') ORDER BY sequence";
        let mut query = other.prepare(sql).unwrap();
        let entries = query.query_map([], |row| {
            Ok(Told {
                number: row.get(0)?,
                subject: row.get(1)?,
                body: serde_json::from_str(&row.get::<_, String>(2)?).unwrap(),
                is_late: row.get(3)?,
                at: row.get(4)?,
            })
        });
        entries.unwrap().map(Result::unwrap).collect()
    }
}

/// What becomes of the next changes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Answer {
    Stored,
    NotStored,
    LostButStored,
    LostAndNotStored,
}

/// A store that answers as the test says. What it stores is in the real one.
struct Answers {
    kept: Kept,
    next: Answer,
    /// Why the rows cannot be read now.
    cannot_read: Option<StoreError>,
    readings: usize,
    tries: usize,
}

impl Keeps for Answers {
    fn change(&mut self, change: &Prepared) -> Result<Done, ChangeError<NotAppended>> {
        self.tries += 1;
        let mut stores = || Keeps::change(&mut self.kept.writer, change);
        match self.next {
            Answer::Stored => stores(),
            Answer::NotStored => Err(ChangeError::NotStored(StoreError::Busy.into())),
            Answer::LostButStored => {
                stores()?;
                Err(ChangeError::NotKnown(StoreError::Full))
            }
            Answer::LostAndNotStored => Err(ChangeError::NotKnown(StoreError::Full)),
        }
    }

    fn rows(&mut self) -> Result<Rows, StoreError> {
        self.readings += 1;
        match &self.cannot_read {
            Some(error) => Err(error.clone()),
            None => Keeps::rows(&mut self.kept.writer),
        }
    }
}

/// A site with one network, and whoever tells of its health.
struct Site {
    clock: SimulatedClock,
    health: NetworkHealth,
    /// How the network itself counts, and how often that has changed.
    counts_as: Option<NetworkTold>,
    changes: u64,
    /// Whose rows somebody has made unreadable, each with the number of its newest entry at that time.
    spoiled: BTreeSet<(String, i64)>,
    store: Answers,
    telling: Telling,
}

/// A start of the node with this store, whose journal gives the stamps and the one who writes the entries.
fn start(store: &Store, clock: &SimulatedClock) -> Telling {
    let boot = BootId::new("first").unwrap();
    let trust = SimulatedTrust::untrusted().trust();
    let (_, journal) = Journal::start(store, clock.clock(), trust, boot, None).unwrap();
    Telling::new(journal.health_events(), journal.stamps(), true)
}

impl Site {
    /// The first start of a site with the devices 0 to `count`, which are all online.
    fn new(count: u16) -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let kept = Kept::new();
        Self {
            health: network(count, clock.clock().now()),
            counts_as: None,
            changes: 0,
            spoiled: BTreeSet::new(),
            telling: start(&kept.store, &clock),
            store: Answers {
                kept,
                next: Answer::Stored,
                cannot_read: None,
                readings: 0,
                tries: 0,
            },
            clock,
        }
    }

    /// The device `number` is in this state from now on, and the driver counts that.
    fn says(&mut self, number: usize, state: DeviceState) {
        let device = &mut self.health.devices[number];
        device.changes += u64::from(device.state != state);
        device.state = state;
    }

    /// Another device answers for the device 0 from now on. The driver never forgets that.
    fn is_replaced(&mut self) {
        self.says(0, DeviceState::Replaced);
        self.health.devices[0].last_replacement = Some(Replacement {
            at: self.clock.clock().now(),
            by: Some(DeviceIdentity::Bacnet(77)),
        });
    }

    /// The other device that each entry names.
    fn others(&self) -> Vec<Json> {
        let told = self.told().into_iter();
        told.map(|it| it.body["other_device"]["bacnet_instance"].clone())
            .collect()
    }

    fn look(&mut self) -> Result<(), ChangeError<NotAppended>> {
        let site = [SeenNetwork {
            health: &self.health,
            counts_as: self.counts_as,
            changes: self.changes,
        }];
        let now = self.clock.clock().now();
        self.telling.look(&mut self.store, now, &site)
    }

    /// Lets `time` pass, with a look after each `step` of it. The store may refuse what it is asked to take.
    fn run(&mut self, time: Duration, step: Duration) {
        let mut passed = Duration::ZERO;
        while passed < time {
            passed += step;
            self.clock.advance(step);
            let _ = self.look();
        }
    }

    /// The device 0 is in this state, and stays so until that is told.
    fn becomes(&mut self, state: DeviceState) {
        self.says(0, state);
        self.run(11 * MINUTE, 30 * SECOND);
    }

    /// The node starts again, on a machine that was without power. The driver counts from 0.
    fn starts_again(&mut self) {
        self.clock = SimulatedClock::starting_at(self.clock.clock().now().civil());
        for device in &mut self.health.devices {
            device.changes = 0;
        }
        self.store.kept.writer = service(&self.store.kept.store);
        self.telling = start(&self.store.kept.store, &self.clock);
    }

    /// The service starts again alone.
    fn service_starts_again(&mut self) {
        self.store.kept.writer = service(&self.store.kept.store);
        self.telling = Telling::new(self.telling.by, self.telling.stamps.clone(), false);
    }

    /// The network counts as this from now on, which is counted.
    fn network_is(&mut self, state: NetworkTold) {
        self.changes += u64::from(self.counts_as != Some(state));
        self.counts_as = Some(state);
    }

    /// Somebody does this to the row of `subject`, if it has one, and nobody can read it then.
    fn spoils(&mut self, subject: &str, does: &str) {
        self.store.kept.by_hand(&format!(
            "UPDATE node_told_health SET {does} WHERE subject = '{subject}'"
        ));
        let told = self.store.kept.told().into_iter().rev();
        let newest = told.map(|it| (it.subject, it.number));
        self.spoiled.extend({ newest }.find(|it| it.0 == subject));
    }

    /// Every entry so far. Each goes on from the one before it of the same network or device, so none is there twice, and the
    /// rows have what the last ones say. After one whose row was made unreadable it is as if there had been none.
    fn told(&self) -> Vec<Told> {
        let is_best = |word: &str| ["up", "online"].contains(&word);
        let told = self.store.kept.told();
        let mut last = BTreeMap::new();
        for entry in &told {
            let (before, after, ..) = entry.says();
            let known = last.insert(entry.subject.clone(), (after.to_owned(), entry.number));
            let goes_on = known.map_or(is_best(before), |(state, _)| state == before);
            assert!(goes_on, "{told:?}");
            if self
                .spoiled
                .contains(&(entry.subject.clone(), entry.number))
            {
                last.remove(&entry.subject);
            }
        }
        last.retain(|_, (state, _)| !is_best(state));
        let is_one = |row: &(String, String, i64)| row.0.len() == ID_LEN && row.1 != "lost";
        let rows = self.store.kept.rows().into_iter().filter(is_one);
        let rows = rows.map(|(subject, state, entry)| (subject, (state, entry)));
        assert_eq!(rows.collect::<BTreeMap<_, _>>(), last, "{told:?}");
        told
    }

    /// What those say.
    fn says_all(&self) -> Vec<(String, String, i64, u64)> {
        let told = self.told();
        told.iter().map(Told::says_owned).collect()
    }

    /// What the entries of `subject` say, whatever somebody has done to its row.
    fn says_of(&self, subject: &str) -> Vec<(String, String, i64, u64)> {
        let mut told = self.store.kept.told();
        told.retain(|it| it.subject == subject);
        told.iter().map(Told::says_owned).collect()
    }
}

/// The same as [`Site::says_all`] gives.
fn says(expected: &[(&str, &str, i64, u64)]) -> Vec<(String, String, i64, u64)> {
    let expected = expected.iter();
    let says = expected.map(|(before, after, since, changes)| {
        ((*before).to_owned(), (*after).to_owned(), *since, *changes)
    });
    says.collect()
}
