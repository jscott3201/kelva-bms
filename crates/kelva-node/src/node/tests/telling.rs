//! What the log says of the parts while a node runs.

use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::cases::{Failure, UnderTest, after, at_once, run};
use kelva_base::clock::{BootId, Clock, MonotonicTime, SimulatedClock};
use kelva_base::id::{DeviceId, PointId};
use kelva_base::store::{Checkpoints, LongHold, Shape, Store, StoreError};
use kelva_bench_device::{DeviceOptions, SimulatedDevice};
use kelva_drivers::bacnet::start_on;
use kelva_drivers::contract::{
    CallError, Cause, CollectionState, DeviceState, FoundDevice, HealthCopy, Inventory, LastError,
    NetworkHealth, NetworkState, Pending, PointSource, ReadHalf, Sample, ScanScope, Updates,
    WatchRefused,
};
use kelva_faults::event::Evaluated;
use kelva_faults::recorder::{Now, Status, Unknown, WriteError};
use kelva_faults::store::StoreError as EventsError;
use kelva_points::command::Orphans;
use tokio::sync::watch;
use tokio::time::timeout;

use super::building::{Building, DEVICE, Log, Running, SECOND};
use crate::node::Why;
use crate::node::health::{
    Ledger, Pace, held_back, tell_checkpoints, tell_device, tell_ledger, tell_long_holds, tell_rule,
};

impl Running {
    /// Lets the node run for a while.
    pub async fn run_for(&mut self, seconds: u32) {
        let why = timeout(seconds * SECOND, self.node.until_it_is_to_stop()).await;
        assert!(why.is_err(), "{why:?}");
    }

    pub async fn end(self) {
        self.ask.send_replace(true);
        let Self { mut node, .. } = self;
        assert_eq!(node.until_it_is_to_stop().await, Why::Asked);
        let _ = node.stop().await;
    }
}

/// The node reads three points each five seconds, and runs the rule as often.
#[tokio::test(start_paused = true)]
async fn an_hour_in_which_nothing_changes_has_one_line_for_each_part() {
    let log = Log::new();
    let (_building, mut node) = Building::with_node().await;
    node.run_for(3600).await;
    let samples = node.node.health().values.samples;
    assert!(samples > 2000, "{samples}");
    for part in ["network", "device", "values", "ledger"] {
        let told = log.with(&format!("INFO {part} "));
        assert_eq!(told.len(), 1, "{told:?}");
    }
    // The clock of this test goes faster than the scan thread can, so its frames fall silent now and then. There is
    // a line when they do and one when they come, and none in between.
    let mut told = log.with(" fault rule ");
    let lines = told.len();
    // That the first frame waits for its instant is nothing to look into.
    assert!(told[0].starts_with("INFO"), "{told:?}");
    told.dedup();
    assert_eq!(told.len(), lines, "{told:?}");
    node.end().await;
}

#[test]
fn a_checkpoint_that_fails_or_takes_long_has_one_line_until_one_succeeds_again() {
    let well = Checkpoints {
        last: Some(SECOND),
        longest: SECOND,
        ..Checkpoints::default()
    };
    let fails = Checkpoints {
        failed: Some(StoreError::Full),
        ..well.clone()
    };
    let runs_after_it = Checkpoints {
        running: Some(SECOND),
        ..fails.clone()
    };
    let is_long = Checkpoints {
        running: Some(61 * SECOND),
        ..well.clone()
    };
    let was_long = Checkpoints {
        last: Some(300 * SECOND),
        ..well.clone()
    };
    const FAILS: &str = "ERROR the store cannot move its log into the database, and the log grows \
                         last_s=1 error=\"the disk with the node store is full\"";
    const LONG: &str =
        "WARN the store takes long to move its log into the database last_s=1 running_s=61";
    const AGAIN: &str = "INFO the store moves its log into the database again last_s=1";
    let looks = [
        (&Checkpoints::default(), None),
        (&well, None),
        (&fails, Some(FAILS)),
        (&fails, None),
        (&runs_after_it, None),
        (&well, Some(AGAIN)),
        (&is_long, Some(LONG)),
        (&was_long, None),
        (&well, Some(AGAIN)),
        (&well, None),
        (&is_long, Some(LONG)),
        (&fails, Some(FAILS)),
    ];
    let mut before = None;
    for (number, (now, line)) in looks.into_iter().enumerate() {
        let log = Log::new();
        tell_checkpoints(before, now);
        let line: Vec<_> = line.into_iter().map(str::to_owned).collect();
        assert_eq!(log.with(""), line, "look {number}");
        before = Some(now);
    }
}

#[test]
fn each_hold_of_the_store_that_is_told_has_one_line_with_the_crate_and_the_time() {
    let hold = |by, told, seconds: u32| LongHold {
        by,
        told,
        lasted: seconds * SECOND,
    };
    let [model, again] = [1, 2].map(|told| hold(Some("model"), told, 12));
    let [outside, faults] = [hold(None, 1, 5), hold(Some("faults"), 1, 3)];
    const MODEL: &str = "WARN a part of the node held the store for long by=\"model\" held_s=12";
    const FAULTS: &str = "WARN a part of the node held the store for long by=\"faults\" held_s=3";
    const OUTSIDE: &str = "WARN a program outside of the node held the store for long held_s=5";
    let looks: [(&[LongHold], &[&str]); 6] = [
        (&[], &[]),
        (&[model], &[MODEL]),
        (&[model], &[]),
        (&[outside, model], &[OUTSIDE]),
        (&[outside, faults, again], &[FAULTS, MODEL]),
        (&[outside, faults, again], &[]),
    ];
    let mut before: &[LongHold] = &[];
    for (number, (now, lines)) in looks.into_iter().enumerate() {
        let log = Log::new();
        tell_long_holds(before, now);
        assert_eq!(log.with(""), lines, "look {number}");
        before = now;
    }
}

/// The guide tells people to go by the error.
#[test]
fn a_ledger_that_cannot_store_has_a_line_for_each_reason_and_none_while_that_stays() {
    let ledger = |storage_error| Ledger {
        open: 1,
        unrecorded: 1,
        storage_error,
        orphans: Orphans::default(),
    };
    let well = ledger(None);
    let busy = ledger(Some(StoreError::Busy));
    let full = ledger(Some(StoreError::Full));
    let again = "INFO ledger open=1 orphans=0 not_read=0";
    let cannot = |error: &StoreError| {
        format!(
            "ERROR the ledger cannot store open=1 unrecorded=1 orphans=0 not_read=0 error=\"{error}\""
        )
    };
    let looks = [
        (&well, Some(again.to_owned())),
        (&well, None),
        (&busy, Some(cannot(&StoreError::Busy))),
        (&busy, None),
        (&full, Some(cannot(&StoreError::Full))),
        (&full, None),
        (&busy, Some(cannot(&StoreError::Busy))),
        (&well, Some(again.to_owned())),
    ];
    let mut before = None;
    for (number, (now, line)) in looks.into_iter().enumerate() {
        let log = Log::new();
        tell_ledger(before, now);
        assert_eq!(log.with(""), Vec::from_iter(line), "look {number}");
        before = Some(now);
    }
}

/// Without a session it has no writer that stores. It knows that from its first try on, before there is an event.
#[test]
fn a_recorder_that_cannot_store_or_has_ended_does_not_say_that_storing_works_also_when_no_event_waits()
 {
    let runs = (Unknown::NoFrameYet, "none yet");
    let ended = (Unknown::Ended, "ended");
    for ((why, frames), session, events_waiting, fails, is_gone, level, storage) in [
        (runs, Some(1), 0, false, false, "INFO", "works"),
        // It failed once, and this one came later.
        (runs, Some(1), 1, false, false, "INFO", "works"),
        (runs, Some(1), 1, true, false, "ERROR", "fails"),
        (runs, Some(1), 1, true, true, "ERROR", "file is gone"),
        // It has just taken the place of another one, and has not tried yet.
        (runs, None, 0, false, false, "INFO", "works"),
        (runs, None, 0, true, false, "ERROR", "fails"),
        (runs, None, 1, true, false, "ERROR", "fails"),
        // None runs, whatever the last one found.
        (ended, Some(1), 0, false, false, "ERROR", "ended"),
        (ended, Some(1), 1, false, false, "ERROR", "ended"),
        (ended, Some(1), 1, true, false, "ERROR", "ended"),
        (ended, Some(1), 1, true, true, "ERROR", "ended"),
    ] {
        let log = Log::new();
        tell_rule(&Status {
            session,
            now: Now::Unknown(why),
            evaluated: Evaluated::default(),
            frames_dropped: 0,
            frames_refused: 0,
            events_waiting,
            events_lost: 0,
            storage_fails: fails,
            last_error: Some(WriteError {
                error: EventsError::Busy,
                at: UNIX_EPOCH,
            }),
            file_is_gone: is_gone,
        });
        let line = log.with("").pop().unwrap();
        let says = format!("{level} fault rule frames=\"{frames}\" storage=\"{storage}\"");
        assert!(line.starts_with(&says), "{says}: {line}");
    }
}

/// The health has what the store tells, and its thread is gone when the node has stopped.
#[tokio::test(start_paused = true)]
async fn the_health_of_a_node_has_the_checkpoints_of_its_store() {
    let (building, node) = Building::with_node().await;
    assert_eq!(node.node.health().checkpoints, Checkpoints::default());
    // The store of the node: a process has one for each file.
    let store = Store::open(&building.store()).unwrap();
    let shape = Shape {
        name: "node_filler",
        table: "CREATE TABLE node_filler (x BLOB) STRICT",
        indexes: &[],
    };
    let mut writer = store.writer(&[shape]).unwrap();
    let fills = "INSERT INTO node_filler VALUES (zeroblob(5000000))";
    let filled = writer.change(|change| Ok::<_, StoreError>(change.execute_batch(fills)?));
    filled.unwrap();
    let began = std::time::Instant::now();
    while node.node.health().checkpoints.last.is_none() {
        assert!(began.elapsed() < 30 * SECOND, "none has run");
        std::thread::sleep(SECOND / 1000);
    }
    assert_eq!(node.node.health().checkpoints.failed, None);
    drop((writer, store));
    node.end().await;
    let log = building.store().with_extension("db-wal");
    assert!(!log.exists(), "somebody still has the store open");
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_lost_and_comes_back_has_a_line_each_time() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.run_for(10).await;
    assert_eq!(log.with("device ").len(), 1);

    building.device.stop_answering();
    node.run_for(600).await;
    let device = format!("state=\"offline\" identity=\"{DEVICE}\" points=3 points_down=3");
    let told = log.with(&device);
    assert_eq!(told.len(), 1, "{:?}", log.with("device"));
    assert!(told[0].starts_with("WARN") && told[0].contains("error="));
    assert_eq!(
        log.with("network network").len(),
        2,
        "{:?}",
        log.with("network")
    );
    assert_eq!(log.with("state=\"degraded\"").len(), 1);

    building.device.resume_answering();
    node.run_for(600).await;
    let last = log.with("device device").pop().unwrap();
    assert!(
        last.starts_with("INFO") && last.contains("state=\"online\""),
        "{last}"
    );
    let last = log.with("network network").pop().unwrap();
    assert!(
        last.starts_with("INFO") && last.contains("state=\"up\""),
        "{last}"
    );
    node.end().await;
}

/// An order that hangs in the driver can hold its lock for good, and whoever asks the driver itself waits for that.
#[tokio::test(start_paused = true)]
async fn the_log_tells_of_the_driver_by_the_copy_that_it_leaves_and_never_asks_it() {
    let log = Log::new();
    let building = Building::new().await;
    let asked = Arc::new(AtomicU64::new(0));
    let (connect, asks) = (building.connect(), Arc::clone(&asked));
    let connect = move |port, settings, clock, heartbeat| {
        let mut driver = connect(port, settings, clock, heartbeat)?;
        let count = move |health| {
            asks.fetch_add(1, Ordering::Relaxed);
            health
        };
        driver.read = answered(driver.read, count, |copy| copy);
        Ok(driver)
    };
    let (ask, asked_to_stop) = watch::channel(false);
    let node = building.start_with("first", connect, ask, asked_to_stop);
    let mut node = node.await.unwrap();
    node.until_it_has_read().await;
    node.run_for(10).await;
    building.device.stop_answering();
    node.run_for(60).await;
    assert_eq!(log.with("state=\"offline\"").len(), 1);
    assert_eq!(asked.load(Ordering::Relaxed), 0);
    // The end of a part goes by what the driver says itself.
    node.end().await;
    assert_eq!(asked.load(Ordering::Relaxed), 1);
}

#[tokio::test(start_paused = true)]
async fn another_device_in_the_place_of_the_configured_one_is_named() {
    let log = Log::new();
    let (mut building, mut node) = Building::with_node().await;
    node.run_for(10).await;
    let other = DeviceOptions {
        instance: 77,
        clock: None,
    };
    building.device.stop_answering();
    let other = SimulatedDevice::start_on(&building.link, other).await;
    let first = std::mem::replace(&mut building.device, other.unwrap());
    first.stop().await.unwrap();
    node.run_for(600).await;
    // It is found out first that it is another one, and then which one it is.
    let told = log.with("state=\"replaced\"");
    let names = format!("identity=\"{DEVICE}\" points=3 points_down=3");
    let [found, named] = &*told else {
        panic!("{told:?}");
    };
    assert!(
        found.starts_with("WARN") && found.contains(&names),
        "{found}"
    );
    assert!(
        named.contains("replacements=1 replaced_by=\"77\""),
        "{named}"
    );
    node.end().await;
}

/// The two parts that store each say so, and the node goes on.
#[tokio::test(start_paused = true)]
async fn a_store_that_is_gone_has_a_line_for_each_part_that_stores() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.run_for(10).await;
    building.take_store_away();
    let words = ["storage=\"file is gone\"", "the ledger cannot store"];
    // The recorder is a thread, which waits in real time.
    let end = std::time::Instant::now() + 30 * SECOND;
    while words.iter().any(|words| log.with(words).is_empty()) {
        assert!(std::time::Instant::now() < end, "{:?}", log.with("ERROR"));
        std::thread::sleep(SECOND / 1000);
        node.run_for(5).await;
    }
    for words in words {
        assert!(log.with(words)[0].starts_with("ERROR"));
    }
    node.end().await;
}

/// How long each state of a driver that [flaps](Building::start_flapping) lasts.
const FLAP: Duration = Duration::from_millis(100);

/// The read half of a driver that a test answers for when it is asked how it is.
struct Answered<Health, Copied> {
    read: Arc<dyn ReadHalf>,
    health: Health,
    copied: Copied,
}

/// This read half, with `health` in the place of its own answer, which `health` gets, and `copied` in the same way for the
/// copy that the driver leaves of it.
pub fn answered(
    read: Arc<dyn ReadHalf>,
    health: impl Fn(NetworkHealth) -> NetworkHealth + Send + Sync + 'static,
    copied: impl Fn(NetworkHealth) -> NetworkHealth + Send + Sync + 'static,
) -> Arc<dyn ReadHalf> {
    Arc::new(Answered {
        read,
        health,
        copied,
    })
}

impl<Health, Copied> ReadHalf for Answered<Health, Copied>
where
    Health: Fn(NetworkHealth) -> NetworkHealth + Send + Sync,
    Copied: Fn(NetworkHealth) -> NetworkHealth + Send + Sync,
{
    fn health(&self) -> NetworkHealth {
        (self.health)(self.read.health())
    }

    fn health_copy(&self) -> Arc<HealthCopy> {
        let HealthCopy { health, at } = HealthCopy::clone(&self.read.health_copy());
        let health = (self.copied)(health);
        Arc::new(HealthCopy { health, at })
    }

    fn scan(
        &self,
        scope: ScanScope,
        cause: Cause,
    ) -> Pending<'_, Result<Vec<FoundDevice>, CallError>> {
        self.read.scan(scope, cause)
    }

    fn inventory(
        &self,
        device: DeviceId,
        cause: Cause,
    ) -> Pending<'_, Result<Inventory, CallError>> {
        self.read.inventory(device, cause)
    }

    fn watch(&self, points: Vec<PointSource>) -> Result<Updates, WatchRefused> {
        self.read.watch(points)
    }

    fn unwatch(&self, points: &[PointId]) {
        self.read.unwatch(points);
    }

    fn read_now(
        &self,
        points: &[PointId],
        cause: Cause,
    ) -> Pending<'_, Result<Vec<Sample>, CallError>> {
        self.read.read_now(points, cause)
    }

    fn collection(&self, point: PointId) -> Option<CollectionState> {
        self.read.collection(point)
    }

    fn memory(&self) -> u64 {
        self.read.memory()
    }
}

impl Building {
    /// Starts a node on a driver whose device goes down and comes back all the time, and its network half as often, for
    /// whoever asks how they are. That begins `from` the time that the test says, and `told` has the changes of the device
    /// that it told of last. Waits until the node has read its points.
    pub async fn start_flapping(
        &self,
        from: &Arc<Mutex<Option<MonotonicTime>>>,
        told: &Arc<AtomicU64>,
    ) -> Running {
        let connect = self.connect();
        let (from, told) = (Arc::clone(from), Arc::clone(told));
        let connect = move |port, settings, clock: Clock, heartbeat| {
            let mut driver = connect(port, settings, clock.clone(), heartbeat)?;
            let flaps = Arc::new(move |mut health: NetworkHealth| {
                let Some(from) = *from.lock().unwrap() else {
                    return health;
                };
                let since = clock.now().monotonic().checked_duration_since(from);
                let flaps = since.unwrap().as_nanos() / FLAP.as_nanos();
                let flaps = u64::try_from(flaps).unwrap();
                told.store(flaps, Ordering::Relaxed);
                let of_network = flaps / 2;
                if of_network % 2 == 1 {
                    health.state = NetworkState::Degraded;
                }
                if flaps % 2 == 1 {
                    health.devices[0].state = DeviceState::Offline;
                }
                health.changes += of_network;
                health.devices[0].changes += flaps;
                health
            });
            let is_the_same = Arc::clone(&flaps);
            driver.read = answered(
                driver.read,
                move |health| flaps(health),
                move |copy| is_the_same(copy),
            );
            Ok(driver)
        };
        let (ask, asked) = watch::channel(false);
        let node = self.start_with("first", connect, ask, asked).await;
        let node = node.unwrap();
        node.until_it_has_read().await;
        node
    }
}

/// Ten changes a second have one line a second, and each of the others is counted in one. The network changes half as
/// often as its device, and each has its own count.
#[tokio::test(start_paused = true)]
async fn a_device_that_flaps_ten_times_a_second_has_a_line_a_second_that_counts_the_rest() {
    let log = Log::new();
    let building = Building::new().await;
    let (from, told) = (Arc::default(), Arc::default());
    let mut node = building.start_flapping(&from, &told).await;
    node.run_for(10).await;
    let parts = [("device device=", 1), ("network network=", 2)];
    let before = parts.map(|(part, _)| log.with(part).len());

    *from.lock().unwrap() = Some(building.clock.clock().now().monotonic());
    node.run_for(60).await;
    let flaps = told.load(Ordering::Relaxed);
    assert!((580..=600).contains(&flaps), "{flaps}");
    for ((part, flaps_for_each), before) in parts.into_iter().zip(before) {
        let lines = log.with(part).split_off(before);
        assert!((55..=61).contains(&lines.len()), "{part} {}", lines.len());
        let held_back = |line: &String| {
            let count = line.split_once("held_back=");
            let count = count.map_or("0", |(_, rest)| rest.split(' ').next().unwrap());
            count.parse::<u64>().unwrap()
        };
        let all: u64 = lines.iter().map(|line| 1 + held_back(line)).sum();
        assert_eq!(all, flaps / flaps_for_each, "{part}");
    }
    node.end().await;
}

/// Whether there is a line, and the changes that it counts beside its own.
#[derive(Debug, PartialEq)]
struct Line {
    held_back: Option<u64>,
}

/// A device that has changed so many times.
struct Changing {
    pace: Pace,
    told: Option<u64>,
}

impl UnderTest for Changing {
    type Stored = ();
    type Inputs = u64;
    type Output = Line;

    fn start((): (), clock: Clock, _: BootId) -> Self {
        let pace = Pace::by(clock);
        Self { pace, told: None }
    }

    fn stop(self) {}

    fn step(&mut self, changes: &mut u64) -> Option<Line> {
        if !self.pace.left().is_zero() {
            return None;
        }
        let before = self.told.replace(*changes);
        (before != self.told).then(|| Line {
            held_back: held_back(before, *changes),
        })
    }
}

/// A change waits for the end of the second in which there was a look, and is not lost. What came about before the
/// first look was never held back.
#[test]
fn a_line_waits_for_the_end_of_the_second_and_counts_what_it_stands_for() -> Result<(), Failure> {
    let changes = |count: u64| move |changes: &mut u64| *changes = count;
    let line = |held_back| Line { held_back };
    let part = Duration::from_millis;
    let rows = [
        at_once().set(changes(7)).expect(line(None)),
        at_once().set(changes(8)).expect_nothing(),
        after(part(999)).set(changes(10)).expect_nothing(),
        after(part(1)).expect(line(Some(2))).because("8 and 9"),
        after(part(500)).expect_nothing(),
        after(part(500))
            .expect_nothing()
            .because("nothing is new, and this was a look"),
        after(part(999)).set(changes(11)).expect_nothing(),
        after(part(1)).expect(line(None)).because("one change"),
        after(3600 * SECOND).set(changes(13)).expect(line(Some(1))),
        after(part(999)).set(changes(14)).expect_nothing(),
    ];
    run::<Changing>(UNIX_EPOCH + 1_800_000_000 * SECOND, (), rows)
}

/// The clock that the node was given stands still, and the timers of the process go on. Nothing says that a second is
/// over, so there is no line more.
#[tokio::test(start_paused = true)]
async fn a_second_between_two_lines_is_one_of_the_clock_that_the_node_was_given() {
    let log = Log::new();
    let building = Building::new().await;
    let (from, told) = (Arc::default(), Arc::default());
    let mut node = building.start_flapping(&from, &told).await;
    let still = SimulatedClock::starting_at(UNIX_EPOCH + 1_800_000_000 * SECOND);
    node.node.health.pace = Pace::by(still.clock());
    node.run_for(1).await;
    let before = log.with("device device=").len();

    *from.lock().unwrap() = Some(building.clock.clock().now().monotonic());
    node.run_for(60).await;
    assert_eq!(log.with("device device=").len(), before);
    still.advance(SECOND);
    node.run_for(2).await;
    let lines = log.with("device device=").split_off(before);
    let flaps = told.load(Ordering::Relaxed);
    assert!(flaps > 590, "{flaps}");
    let [line] = &*lines else {
        panic!("{lines:?}");
    };
    let held_back = format!(" held_back={}", flaps - 1);
    assert!(line.contains(&held_back), "{line} without{held_back}");
    node.end().await;
}

/// The node waits for its network. An interface can come up later than the node does.
#[tokio::test(start_paused = true)]
async fn a_link_that_does_not_open_has_a_line_and_the_node_runs() {
    let log = Log::new();
    let building = Building::new().await;
    let link = building.link.clone();
    let tries = AtomicU32::new(0);
    let connect = move |_, settings, clock, heartbeat| {
        start_on(settings, clock, heartbeat, move || {
            if tries.fetch_add(1, Ordering::Relaxed) < 2 {
                return Err(io::Error::from(io::ErrorKind::AddrNotAvailable).into());
            }
            Ok(link.node_port())
        })
    };
    let (ask, asked) = watch::channel(false);
    let node = building.start_with("first", connect, ask, asked).await;
    let mut node = node.unwrap();
    node.run_for(600).await;
    let told = log.with("state=\"down\"");
    assert!(!told.is_empty(), "{:?}", log.with("network"));
    assert!(
        told[0].starts_with("WARN") && told[0].contains("failure=\"the link\""),
        "{told:?}"
    );
    node.until_it_has_read().await;
    let last = log.with("network network").pop().unwrap();
    assert!(last.contains("state=\"up\""), "{last}");
    node.end().await;
}

/// A device can put anything into the text of an error.
#[tokio::test(start_paused = true)]
async fn a_text_of_a_device_cannot_write_a_line_of_its_own_or_move_the_cursor() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let mut device = node.node.health().network.devices.remove(0);
    device.points_down = 1;
    device.last_error = Some(LastError {
        at: building.clock.clock().now(),
        text: "bad\nERROR the node has stopped\r\u{1b}[2J\u{9b}2J\u{202e}".to_owned(),
    });
    let before = log.with("").len();
    tell_device(&device, None);
    let lines = log.with("").split_off(before);
    let [line] = &*lines else {
        panic!("{lines:?}");
    };
    assert!(line.contains("error=\"bad\\nERROR the node"), "{line}");
    let is_harmless = |it: char| !it.is_control() && it != '\u{202e}';
    assert!(line.chars().all(is_harmless), "{line:?}");
    node.end().await;
}
