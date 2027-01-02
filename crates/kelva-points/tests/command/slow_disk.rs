//! Claims that end while the disk answers late or never. The time is the real one: a call that waits for a disk
//! does not care for a simulated clock.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, UNIX_EPOCH};

use kelva_base::clock::Clock;
use kelva_base::id::{DeviceId, PointId};
use kelva_base::store::{Shape, Store, StoreError};
use kelva_base::supervision::{Calls, Heartbeat};
use kelva_drivers::contract::{
    DeviceIdentity, Levels, NotSent, Pending, PointAddress, ReleaseOrder, Report, StationAddress,
    Value, WriteAnswer, WriteBlocked, WriteHalf, WriteOrder, WritePlace,
};
use kelva_points::command::{
    AskedEnd, ClaimState, CommandPath, CommandSettings, Commands, EndCause, NodeCommands, Outcome,
    ReleaseRefused, WriteRequest,
};
use kelva_points::point::Point;
use rusqlite::Connection;
use tokio::runtime::{Builder, Runtime};
use tokio::time::{sleep, timeout};

use crate::support::{Folder, SECOND, boot, end_of, id, set, setpoint, settings};

/// How many claims end together.
pub const COUNT: u8 = 8;

/// A device that does at once what it is asked. Its slots outlive the node.
#[derive(Clone, Default)]
pub struct Slots {
    pub held: Arc<Mutex<BTreeMap<String, Value>>>,
    released: Arc<Mutex<Vec<Instant>>>,
    /// The point that is on another device than the others, and where that one is.
    pub elsewhere: Option<(PointId, Option<StationAddress>)>,
    /// Whether that point has moved to the device of the others since. What it left stays where it was.
    pub has_moved_since: bool,
    /// How long it takes for each call of an order, on Tokio's clock.
    takes: Duration,
    /// How long it takes for a release beside that.
    release_takes: Duration,
    /// How long the driver says that a call may take.
    at_most: Duration,
    /// How many calls the driver makes for an order beside the first.
    pub more_calls: u32,
    /// How long the driver does nothing after the last of them, before it says what came of the order.
    pub hangs: Duration,
    calls: Calls,
    /// The clock of the node, when that is not the one of the system.
    pub clock: Option<Clock>,
}

impl Slots {
    /// The same on a device that `takes` so long for each call, and may take `at_most`.
    pub fn slow(takes: Duration, at_most: Duration) -> Self {
        Self {
            takes,
            at_most,
            ..Self::default()
        }
    }

    fn levels(&self, place: &WritePlace) -> Levels {
        let held = self.held.lock().unwrap().get(&place.to_string()).cloned();
        Levels {
            in_use: held.clone().map(|held| (8, Ok(held))).into_iter().collect(),
            present: Ok(held.unwrap_or(Value::Number(0.0))),
            read: self.clock.clone().unwrap_or_else(Clock::system).now(),
        }
    }

    /// Does `change` to the slots, and reports it as the driver does.
    fn report(
        &self,
        place: &WritePlace,
        takes: Duration,
        change: impl FnOnce(&mut BTreeMap<String, Value>),
    ) -> Pending<'static, Result<Report, NotSent>> {
        let before = self.levels(place);
        change(&mut self.held.lock().unwrap());
        let after = Ok(self.levels(place));
        let calls = self.make_calls(takes);
        Box::pin(async move {
            calls.await;
            Ok(Report {
                before,
                taken: true,
                answer: WriteAnswer::Accepted,
                after,
            })
        })
    }

    /// Makes the calls of an order one after the other, and says when each begins.
    fn make_calls(&self, takes: Duration) -> impl Future<Output = ()> + Send + 'static {
        let (calls, number) = (self.calls.clone(), 1 + self.more_calls);
        let (at_most, hangs) = (self.at_most, self.hangs);
        async move {
            for _ in 0..number {
                let _call = calls.begin(at_most);
                pass(takes).await;
            }
            pass(hangs).await;
        }
    }

    fn released(&self) -> Vec<Instant> {
        self.released.lock().unwrap().clone()
    }
}

/// A device that takes no time answers at once. A sleep of no time still lets others go first.
async fn pass(time: Duration) {
    if !time.is_zero() {
        sleep(time).await;
    }
}

impl WriteHalf for Slots {
    fn may_write(&self, _: DeviceId) -> Result<(), WriteBlocked> {
        Ok(())
    }

    fn may_release(&self, _: &WritePlace) -> Result<(), WriteBlocked> {
        Ok(())
    }

    fn losses(&self, _: DeviceId) -> u64 {
        0
    }

    fn in_flight(&self) -> Duration {
        6 * SECOND
    }

    fn calls(&self) -> Calls {
        self.calls.clone()
    }

    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent> {
        let mut numbers = 1..=COUNT + 1;
        let number = numbers.find(|number| id(*number) == point);
        let number = number.ok_or(NotSent::NotCommandable)?;
        let is_elsewhere = self.elsewhere.as_ref().is_some_and(|(it, _)| *it == point);
        let has_moved = is_elsewhere && self.has_moved_since;
        let number = if has_moved { 77 } else { number };
        Ok(WritePlace {
            device: device(is_elsewhere && !has_moved),
            identity: DeviceIdentity::Bacnet(1001),
            address: PointAddress::present_value(2, number.into()),
        })
    }

    fn place_named(&self, name: &str) -> Result<WritePlace, NotSent> {
        let before = Self {
            has_moved_since: false,
            ..self.clone()
        };
        let mut places = (1..=COUNT + 1).map(|number| before.place_of(id(number)).unwrap());
        let place = places.find(|place| place.to_string() == name);
        place.ok_or(NotSent::OtherDevice)
    }

    fn address_of(&self, of: DeviceId) -> Option<StationAddress> {
        if of == device(true) {
            return self.elsewhere.as_ref()?.1.clone();
        }
        Some(StationAddress::Ip("127.0.0.2:47808".parse().unwrap()))
    }

    fn as_sent(&self, _: PointId, value: &Value) -> Result<Value, NotSent> {
        Ok(value.clone())
    }

    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.report(&order.place, self.takes, |held| {
            held.insert(order.place.to_string(), order.value);
        })
    }

    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>> {
        self.released.lock().unwrap().push(Instant::now());
        self.report(&order.place, self.takes + self.release_takes, |held| {
            held.remove(&order.place.to_string());
        })
    }

    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>> {
        let (levels, calls) = (self.levels(&place), self.make_calls(self.takes));
        Box::pin(async move {
            calls.await;
            Ok(levels)
        })
    }
}

fn device(is_elsewhere: bool) -> DeviceId {
    DeviceId::mint(UNIX_EPOCH, [1 + u8::from(is_elsewhere); 10]).unwrap()
}

/// Starts a node on `slots`.
pub fn start(folder: &Folder, slots: &Slots) -> NodeCommands {
    let store = Store::open(&folder.file()).unwrap();
    let points = (1..=COUNT + 1).map(|number| Point {
        id: id(number),
        ..setpoint()
    });
    let settings = CommandSettings {
        allowed: points.collect(),
        ..settings(boot("first", false))
    };
    let (device, clock) = (Box::new(slots.clone()), Clock::system());
    let opened = CommandPath::open(settings, device, &store, clock, Heartbeat::default());
    let (path, commands) = opened.unwrap();
    tokio::spawn(async move {
        path.run().await;
    });
    commands
}

/// Starts a node on `slots`, and writes to as many points as [`COUNT`]. All of them end at the instant that this
/// gives.
async fn claims_that_end_together(folder: &Folder, slots: &Slots) -> (NodeCommands, Instant) {
    let commands = start(folder, slots);
    let end = Instant::now() + 3 * SECOND;
    for number in 1..=COUNT {
        let left = end.duration_since(Instant::now());
        let answer = commands.write(request(number, AskedEnd::After(left))).await;
        assert_eq!(answer.outcome, Outcome::Applied);
    }
    (commands, end)
}

pub fn request(number: u8, end: AskedEnd) -> WriteRequest {
    WriteRequest {
        point: id(number),
        end,
        ..set(&format!("key-{number}"), 21.0)
    }
}

/// Waits until every claim is released, and looks how long each has waited for that. Nothing else is on the device.
async fn all_are_released(slots: &Slots, end: Instant) {
    all_go_out(slots, end).await;
    assert!(slots.held.lock().unwrap().is_empty());
}

async fn all_go_out(slots: &Slots, end: Instant) {
    // One second for the disk, up to another until the worker looks, and what a busy machine needs.
    let longest = 4 * SECOND;
    while slots.released().len() < COUNT.into() {
        assert!(end.elapsed() < longest, "{:?}", slots.released());
        sleep(SECOND / 50).await;
    }
}

pub fn refused_with(outcome: &Outcome) -> &'static str {
    let Outcome::Refused(why) = outcome else {
        panic!("{outcome:?}");
    };
    why.rule.code()
}

/// Asks for one write after another, without a pause between two, and notes when each has its answer.
fn asks_all_the_time(commands: &Commands) -> Arc<Mutex<Vec<Instant>>> {
    let answers: Arc<Mutex<Vec<Instant>>> = Arc::default();
    let (commands, notes) = (commands.clone(), Arc::clone(&answers));
    tokio::spawn(async move {
        for number in 0..u32::MAX {
            let request = WriteRequest {
                point: id(COUNT + 1),
                ..set(&format!("more-{number}"), 21.0)
            };
            commands.write(request).await;
            notes.lock().unwrap().push(Instant::now());
        }
    });
    answers
}

/// How many writes have an answer between the first release and the last one. The one right before the first is none of
/// them, although whoever asked for it may note its answer when the device has the release.
fn answered_between(answers: &Mutex<Vec<Instant>>, slots: &Slots) -> usize {
    let released = slots.released();
    let (first, last) = (released[0] + SECOND / 10, released[released.len() - 1]);
    let answers = answers.lock().unwrap();
    answers
        .iter()
        .filter(|at| first < **at && **at < last)
        .count()
}

/// Each write waits 0.8 s for the store before it is refused. An end that had to wait for one of them each time would
/// go out after 7 s.
#[test]
fn claims_that_end_together_do_not_wait_for_the_writes_that_find_the_store_busy() {
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let (commands, end) = claims_that_end_together(&folder, &slots).await;
        let other = Connection::open(folder.file()).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let answers = asks_all_the_time(&commands);
        all_are_released(&slots, end).await;
        let between = answered_between(&answers, &slots);
        assert!(between <= 1, "{between} writes: {:?}", slots.released());
    });
}

/// The device takes 0.3 s for each release, so more ends are always due than there is time for.
#[test]
fn a_write_has_its_answer_between_the_ends_that_go_first_while_the_store_is_busy() {
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let folder = Folder::new();
        let slots = Slots {
            release_takes: 3 * SECOND / 10,
            at_most: SECOND,
            ..Slots::default()
        };
        let (commands, end) = claims_that_end_together(&folder, &slots).await;
        let other = Connection::open(folder.file()).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let answers = asks_all_the_time(&commands);
        while slots.released().len() < COUNT.into() {
            assert!(end.elapsed() < 20 * SECOND, "{:?}", slots.released());
            sleep(SECOND / 50).await;
        }
        let between = answered_between(&answers, &slots);
        assert!((1..COUNT.into()).contains(&between), "{between} writes");
    });
}

const OF_ANOTHER_CRATE: Shape = Shape {
    name: "faults_bulk",
    table: "CREATE TABLE faults_bulk (x INTEGER) STRICT",
    indexes: &[],
};

/// Another crate of the node makes changes that take 0.6 s each, one after another, until this is dropped.
struct LongTurns {
    /// How many have begun.
    begun: Arc<AtomicUsize>,
    turns: Option<(Sender<()>, JoinHandle<()>)>,
}

impl LongTurns {
    fn of(folder: &Folder) -> Self {
        let store = Store::open(&folder.file()).unwrap();
        let mut writer = store.writer(&[OF_ANOTHER_CRATE]).unwrap();
        let (ends, is_over) = mpsc::channel();
        let begun = Arc::new(AtomicUsize::new(0));
        let counts = Arc::clone(&begun);
        let turns = thread::spawn(move || {
            while is_over.try_recv() == Err(TryRecvError::Empty) {
                let changed = writer.change(|_| {
                    counts.fetch_add(1, Ordering::SeqCst);
                    thread::sleep(6 * SECOND / 10);
                    Ok::<_, StoreError>(())
                });
                changed.unwrap();
            }
        });
        Self {
            begun,
            turns: Some((ends, turns)),
        }
    }
}

impl Drop for LongTurns {
    fn drop(&mut self) {
        if let Some((ends, turns)) = self.turns.take() {
            drop(ends);
            let _ = turns.join();
        }
    }
}

/// The store takes every change of the ledger, each after 0.6 s. An end needs two of them, and a write as many.
#[test]
fn claims_that_end_together_wait_for_a_slow_store_once_and_not_each_for_itself() {
    for is_asked in [false, true] {
        let runtime = Builder::new_current_thread().enable_time().build().unwrap();
        runtime.block_on(async {
            let (folder, slots) = (Folder::new(), Slots::default());
            let (commands, end) = claims_that_end_together(&folder, &slots).await;
            let _turns = LongTurns::of(&folder);
            let answers = is_asked.then(|| asks_all_the_time(&commands));
            all_go_out(&slots, end).await;
            assert_eq!(commands.storage_error(), None);
            if let Some(answers) = answers {
                let between = answered_between(&answers, &slots);
                assert!(between <= 1, "{between} writes: {:?}", slots.released());
                return;
            }
            // Every end is stored, when the store has had its rest.
            while !commands.unrecorded_claims().is_empty() {
                assert!(end.elapsed() < 20 * SECOND);
                sleep(SECOND / 50).await;
            }
        });
    }
}

/// The write that is under way waits for the store twice. The release has waited as long then, and does not wait for
/// each of its own changes after that.
#[test]
fn a_release_that_somebody_waits_for_does_not_wait_for_a_slow_store_after_the_write_under_way() {
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let commands = start(&folder, &slots);
        let answer = commands.write(request(1, AskedEnd::Default)).await;
        let claim = answer.claim.unwrap().id;
        let turns = LongTurns::of(&folder);
        let answers = asks_all_the_time(&commands);
        while answers.lock().unwrap().is_empty() {
            sleep(SECOND / 50).await;
        }
        // The next write waits for its first turn.
        let before = turns.begun.load(Ordering::SeqCst);
        while turns.begun.load(Ordering::SeqCst) == before {
            sleep(SECOND / 50).await;
        }
        let ended = commands.release(end_of(claim)).await.unwrap();
        let waited = turns.begun.load(Ordering::SeqCst) - before;
        assert_eq!(ended.state, ClaimState::Over(EndCause::Released));
        assert!(waited <= 4, "{waited} turns of another crate");
        // Its end went on without the store.
        assert!(!ended.is_recorded);
    });
}

#[test]
fn claims_that_end_together_are_released_in_seconds_while_another_connection_keeps_the_disk_busy() {
    let runtime = Builder::new_current_thread().enable_time().build().unwrap();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let (commands, end) = claims_that_end_together(&folder, &slots).await;
        let other = Connection::open(folder.file()).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        all_are_released(&slots, end).await;
        assert!(commands.storage_error().is_some());
        // Nothing new is made meanwhile, and whoever asks need not wait for long.
        let asked = Instant::now();
        let answer = commands.write(request(COUNT + 1, AskedEnd::Default)).await;
        // It is known not to be stored: it did not get its turn or the lock.
        assert_eq!(refused_with(&answer.outcome), "storage_failed");
        assert!(asked.elapsed() < 2 * SECOND);
        assert!(slots.held.lock().unwrap().is_empty());

        let open = "SELECT count(*) FROM points_claim WHERE state NOT IN ('over', 'refused')";
        let open = || -> u8 { other.query_row(open, [], |row| row.get(0)).unwrap() };
        assert_eq!(open(), COUNT);
        other.execute_batch("ROLLBACK").unwrap();
        let free = Instant::now();
        while open() > 0 || commands.storage_error().is_some() {
            assert!(free.elapsed() < 20 * SECOND);
            sleep(SECOND / 20).await;
        }
        let ended = "SELECT count(*) FROM points_claim WHERE over_cause = 'expired'";
        let ended: u8 = other.query_row(ended, [], |row| row.get(0)).unwrap();
        assert_eq!(ended, COUNT);
    });
}

/// A runtime that waits for no thread when it goes, also when an assertion fails. A thread that never comes back
/// ends with the process.
pub struct Unwaited(Option<Runtime>);

impl Unwaited {
    pub fn new() -> Self {
        Self(Some(
            Builder::new_current_thread().enable_time().build().unwrap(),
        ))
    }

    pub fn block_on(&self, test: impl Future<Output = ()>) {
        self.0.as_ref().unwrap().block_on(test);
    }
}

impl Drop for Unwaited {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// From here on a change of a claim never ends.
const NEVER_ENDS: &str = "\
    CREATE VIEW forever AS WITH RECURSIVE number (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM number) \
        SELECT count(*) AS all_of_them FROM number; \
    CREATE TRIGGER changed AFTER UPDATE ON points_claim BEGIN SELECT all_of_them FROM forever; END";

#[test]
fn claims_end_also_while_a_call_to_the_disk_never_returns() {
    let runtime = Unwaited::new();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let (commands, end) = claims_that_end_together(&folder, &slots).await;
        let other = Connection::open(folder.file()).unwrap();
        other.execute_batch(NEVER_ENDS).unwrap();
        all_are_released(&slots, end).await;
        // The device had taken the last release before the path took its answer.
        while !commands.open_claims().is_empty() {
            assert!(end.elapsed() < 10 * SECOND, "{:?}", commands.open_claims());
            sleep(SECOND / 50).await;
        }
        assert!(commands.storage_error().is_some());
        let answer = commands.write(request(COUNT + 1, AskedEnd::Default)).await;
        assert_eq!(refused_with(&answer.outcome), "storage_failed");
        // A person gets an answer too.
        let claim = answer.claim.map(|claim| claim.id);
        let asked = Instant::now();
        if let Some(claim) = claim {
            let refused = commands.release(end_of(claim)).await;
            assert_eq!(refused, Err(ReleaseRefused::NotOpen(claim)));
        }
        assert!(asked.elapsed() < 2 * SECOND);
        assert!(slots.held.lock().unwrap().is_empty());
    });
}

/// From here on a read of a claim never ends.
pub const NEVER_READ: &str = "\
    ALTER TABLE points_claim RENAME TO claims; \
    CREATE VIEW points_claim AS SELECT * FROM claims WHERE ( \
        WITH RECURSIVE number (x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM number) \
        SELECT count(*) FROM number) > 0";

/// From here on it ends again, but for one that has begun, and the table is the one of the node to the letter.
pub const READ_AGAIN: &str = "\
    DROP VIEW points_claim; \
    ALTER TABLE claims RENAME TO points_claim; \
    PRAGMA writable_schema = ON; \
    UPDATE sqlite_schema SET sql = replace(sql, '\"points_claim\"', 'points_claim'); \
    PRAGMA writable_schema = RESET";

#[test]
fn a_release_is_answered_also_while_a_read_of_the_disk_never_returns() {
    let runtime = Unwaited::new();
    runtime.block_on(async {
        let (folder, slots) = (Folder::new(), Slots::default());
        let commands = start(&folder, &slots);
        // These last for hours. On a busy machine a claim of a few seconds can end by its own time before the test
        // releases it, and the right answer is `Ending` or `NotOpen` then.
        let over = commands.write(request(1, AskedEnd::Default)).await;
        let open = commands.write(request(2, AskedEnd::Default)).await;
        let [over, open] = [over, open].map(|answer| {
            assert_eq!(answer.outcome, Outcome::Applied);
            answer.claim.unwrap().id
        });
        let ended = commands.release(end_of(over)).await.unwrap();
        assert_eq!(ended.state, ClaimState::Over(EndCause::Released));
        let other = Connection::open(folder.file()).unwrap();
        other.execute_batch(NEVER_READ).unwrap();

        let looked_up = commands.claim(over);
        assert!(timeout(SECOND / 2, looked_up).await.is_err());
        let again = timeout(SECOND, commands.release(end_of(over))).await;
        assert_eq!(again, Ok(Err(ReleaseRefused::NotOpen(over))));
        // Its end cannot be stored, and whoever ended it is given the claim all the same.
        let ended = timeout(4 * SECOND, commands.release(end_of(open))).await;
        let ended = ended.unwrap().unwrap();
        assert_eq!(ended.state, ClaimState::Over(EndCause::Released));
        assert!(!ended.is_recorded);
    });
}
