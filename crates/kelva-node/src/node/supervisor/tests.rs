//! What a look makes of the heartbeats, on a clock that each test moves by hand, and what the whole node does with them.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::mpsc;
use std::time::Instant;

use kelva_base::clock::SimulatedClock;
use kelva_base::store::{Store, StoreError};
use serde_json::Value as Json;

use super::*;
use crate::node::journal;
use crate::node::parts::{Parts, Recorded, RunningDriver};
use crate::node::specs;
use crate::node::tests::building::{Building, Folder, Log, SECOND, boot, until};
use crate::node::tests::recording::changes;

/// Parts that only a test marks for, and the clock that their looks go by.
struct Watched {
    children: Children,
    clock: SimulatedClock,
}

impl Watched {
    fn new() -> Self {
        Self {
            children: Children::default(),
            clock: SimulatedClock::starting_at(std::time::UNIX_EPOCH),
        }
    }

    /// Adds the driver, which runs and is stalled after 10 s.
    fn with_driver() -> (Self, Heartbeat) {
        let mut watched = Self::new();
        let heartbeat = watched.watch(Part::Driver, specs::DRIVER);
        watched.look_after(SECOND);
        (watched, heartbeat)
    }

    fn watch(&mut self, part: Part, spec: ChildSpec) -> Heartbeat {
        let heartbeat = Heartbeat::default();
        self.children.add(part, spec, Some(heartbeat.pulse()));
        self.children.go(part, ChildState::Running, Cause::Started);
        heartbeat
    }

    fn look_after(&mut self, time: Duration) {
        self.clock.advance(time);
        self.children.look(self.clock.clock().now().monotonic());
    }

    /// After how many looks in a row, a second apart, `part` is stalled. `None` when it is not after 100 of them.
    fn stalls_after(&mut self, part: Part) -> Option<u32> {
        (1..=100).find(|_| {
            self.look_after(SECOND);
            self.state(part) == ChildState::Stalled
        })
    }

    fn state(&self, part: Part) -> ChildState {
        let mut children = self.children.list.iter();
        children.find(|child| child.part == part).unwrap().state
    }
}

#[test]
fn a_silent_part_is_stalled_after_its_limit_and_runs_again_when_it_moves() {
    let log = Log::new();
    let (mut watched, heartbeat) = Watched::with_driver();
    heartbeat.mark();
    watched.look_after(SECOND);
    assert_eq!(watched.stalls_after(Part::Driver), Some(10));
    for _ in 0..100 {
        watched.look_after(SECOND);
    }
    heartbeat.mark();
    watched.look_after(SECOND);
    assert_eq!(watched.state(Part::Driver), ChildState::Running);
    assert_eq!(watched.stalls_after(Part::Driver), Some(10));

    // Each change has one line, however long it lasts.
    let stalled =
        "ERROR a part has changed part=driver before=running after=stalled cause=\"silent\"";
    let moved =
        "INFO a part has changed part=driver before=stalled after=running cause=\"moved_again\"";
    let started =
        "INFO a part has changed part=driver before=starting after=running cause=\"started\"";
    let lines = log.with("");
    assert_eq!(lines, [started, stalled, moved, stalled]);
}

/// It slept in the middle of a silence that would have been over in time.
#[test]
fn neither_a_machine_that_slept_nor_one_that_is_too_busy_to_look_stalls_anybody() {
    let log = Log::new();
    let (mut watched, heartbeat) = Watched::with_driver();
    heartbeat.mark();
    for _ in 0..9 {
        watched.look_after(SECOND);
    }
    watched.look_after(8 * 3600 * SECOND);
    assert_eq!(watched.state(Part::Driver), ChildState::Running);
    assert_eq!(
        log.with("late"),
        ["INFO a look at the parts came late late_ms=28799000"]
    );
    heartbeat.mark();
    for _ in 0..9 {
        watched.look_after(30 * SECOND);
    }
    assert_eq!(watched.state(Part::Driver), ChildState::Running);
}

/// It has its stop limit for that, and nobody expects a mark. The same is so of a part that is not up yet.
#[test]
fn a_part_that_starts_or_stops_is_never_stalled() {
    let (mut watched, _heartbeat) = Watched::with_driver();
    let pulse = Heartbeat::default().pulse();
    watched.children.add(Part::Api, specs::API, Some(pulse));
    let stopping = (ChildState::Stopping, Cause::NodeStops);
    watched.children.go(Part::Driver, stopping.0, stopping.1);
    assert_eq!(watched.stalls_after(Part::Driver), None);
    assert_eq!(watched.state(Part::Driver), ChildState::Stopping);
    assert_eq!(watched.state(Part::Api), ChildState::Starting);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_task_that_blocks_its_worker_and_one_that_waits_for_a_lock_for_good_are_stalled() {
    let mut watched = Watched::new();
    let blocks = watched.watch(Part::Commands, specs::COMMANDS);
    let waits = watched.watch(Part::Collection, specs::COLLECTION);
    let (go_on, held) = mpsc::channel::<()>();
    let never_free = Arc::new(tokio::sync::Mutex::new(()));
    let _guard = never_free.lock().await;
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();

    let (tells, lock) = (tell.clone(), Arc::clone(&never_free));
    tokio::spawn(async move {
        blocks.while_idle(async { tells.send(()).unwrap() }).await;
        let _ = held.recv();
    });
    tokio::spawn(async move {
        waits.while_idle(async { tell.send(()).unwrap() }).await;
        let _guard = lock.lock().await;
        waits.mark();
    });
    // Both have had work, and the last mark after it may still come.
    let _ = (told.recv().await, told.recv().await);
    std::thread::sleep(SECOND / 10);
    watched.look_after(SECOND);
    let after = watched.stalls_after(Part::Commands).unwrap();
    assert!((10..=12).contains(&after), "{after}");
    assert_eq!(watched.state(Part::Collection), ChildState::Stalled);
    drop(go_on);
}

/// A change at each look, and a store that takes none of them. Each try would wait for the whole time of the store.
#[test]
fn a_store_that_somebody_has_locked_delays_neither_a_look_nor_the_stop() {
    let log = Log::new();
    let folder = Folder::new();
    let store = Store::open(&folder.store()).unwrap();
    let mut watched = Watched::new();
    let started = Journal::start(&store, watched.clock.clock(), boot("first"));
    let (_, mut journal) = started.unwrap();
    let time_of_a_try = SECOND / 4;
    let writer = &mut journal.writer;
    let shorter = writer.read(|store| store.busy_timeout(time_of_a_try).map_err(StoreError::from));
    shorter.unwrap();
    let mut entries = Entries::start().unwrap();
    entries.keep(journal);
    watched.children.entries = Some(entries);
    let spec = ChildSpec {
        stall_limit: SECOND,
        ..specs::DRIVER
    };
    let heartbeat = watched.watch(Part::Driver, spec);
    watched.look_after(SECOND);
    let other = rusqlite::Connection::open(folder.store()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();

    let count = 40;
    let began = Instant::now();
    for number in 0..count {
        if number % 2 == 1 {
            heartbeat.mark();
        }
        watched.look_after(SECOND);
    }
    let entries = watched.children.entries.take().unwrap();
    let last = journal::Stopped::of(journal::Cause::Asked, &[], None);
    assert!(entries.stop(last).is_err());
    let took = began.elapsed();
    // Two tries, and what a busy machine needs. All of them would take ten seconds.
    assert!(took < count / 2 * time_of_a_try, "{took:?}");
    let told = log.with("misses the last changes");
    let missing = format!("ERROR the journal misses the last changes of the parts missing={count}");
    assert_eq!(told, [missing]);
}

fn silence(parts: &Parts, part: Part, passed: Duration) -> Duration {
    let mut children = lock(&parts.supervisor.children);
    let child = children.list.iter_mut().find(|child| child.part == part);
    child.unwrap().pulse.as_mut().unwrap().look(passed)
}

/// Each part that is there marks its own heartbeat, and nobody marks for those that are gone.
async fn only_these_are_silent(parts: &Parts, gone: &[Part]) {
    let all = [
        Part::Scan,
        Part::Recorder,
        Part::Api,
        Part::Commands,
        Part::Collection,
        Part::Driver,
    ];
    for part in all {
        silence(parts, part, SECOND);
    }
    let mut waiting = all.to_vec();
    waiting.retain(|part| !gone.contains(part));
    until("every part that is there marks", || {
        waiting.retain(|part| !silence(parts, *part, SECOND).is_zero());
        waiting.is_empty()
    })
    .await;
    for part in gone {
        assert!(!silence(parts, *part, SECOND).is_zero(), "{part} marks");
    }
}

/// The parts are taken away one after another. The threads wait in real time, so they go first, and the recorder before
/// the scan thread, because it ends with that.
#[tokio::test(start_paused = true)]
async fn each_part_marks_the_heartbeat_that_the_supervisor_has_for_it() {
    let (_building, mut running) = Building::with_node().await;
    let parts = &mut running.node.parts;
    // Its own looks would take the marks away from this test.
    parts.supervisor._stop = channel().0;
    let watching = Arc::clone(&parts.supervisor.children);
    until("the supervisor ends", || Arc::strong_count(&watching) == 2).await;

    only_these_are_silent(parts, &[]).await;
    let Recorded { recording, .. } = parts.recording.take().unwrap();
    let _ = recording.stop().unwrap();
    only_these_are_silent(parts, &[Part::Recorder]).await;
    parts.scan.take().unwrap().stop().unwrap();
    let mut gone = vec![Part::Recorder, Part::Scan];
    only_these_are_silent(parts, &gone).await;

    let path = parts.authority.as_mut().unwrap().path.as_mut().unwrap();
    path.cut_off();
    let _ = path.end().await;
    gone.push(Part::Commands);
    only_these_are_silent(parts, &gone).await;
    let api = &mut parts.api.as_mut().unwrap().task;
    api.cut_off();
    let _ = api.end().await;
    gone.push(Part::Api);
    only_these_are_silent(parts, &gone).await;
    let collection = parts.collection.as_mut().unwrap();
    collection.cut_off();
    let _ = collection.end().await;
    gone.push(Part::Collection);
    only_these_are_silent(parts, &gone).await;
    let RunningDriver { task, .. } = parts.driver.take().unwrap();
    task.stop().await;
    gone.push(Part::Driver);
    only_these_are_silent(parts, &gone).await;
}

/// The node asks how its driver does and waits for the lock of the answer, which somebody holds. The runtime has one
/// thread, so every task of the node hangs with it.
#[tokio::test(start_paused = true)]
async fn a_node_whose_every_task_hangs_behind_the_lock_of_a_part_is_still_watched() {
    let building = Building::new().await;
    let (of_the_driver, told) = (Arc::default(), Arc::default());
    let mut running = building.start_flapping(&of_the_driver, &told).await;
    // So that the test does not take ten seconds. The two threads go on in real time, and keep their limit.
    for child in &mut lock(&running.node.parts.supervisor.children).list {
        if !matches!(child.part, Part::Scan | Part::Recorder) {
            child.spec.stall_limit = 3 * SECOND;
        }
    }
    let hanging = ["api", "collection", "command_authority", "driver"];
    let (clock, store, ask) = (
        building.clock.clone(),
        building.store(),
        running.ask.clone(),
    );
    let holder = std::thread::spawn(move || {
        let _held = of_the_driver.lock().unwrap();
        let store = rusqlite::Connection::open(store).unwrap();
        let stalled = "SELECT count(*) FROM base_journal WHERE kind = 'node.part.changed'";
        let mut entries = 0_u32;
        let began = Instant::now();
        while entries < 4 && began.elapsed() < 30 * SECOND {
            clock.advance(SECOND);
            std::thread::sleep(SECOND / 10);
            entries = store.query_row(stalled, [], |row| row.get(0)).unwrap();
        }
        ask.send_replace(true);
    });
    running.node.until_it_is_to_stop().await;
    holder.join().unwrap();
    let changes = changes(&building);
    let stalled = changes.iter().filter(|change| change["after"] == "stalled");
    let mut stalled: Vec<_> = stalled.map(|change| change["part"].clone()).collect();
    stalled.sort_by_key(Json::to_string);
    assert_eq!(stalled, hanging, "{changes:?}");
    assert!(running.node.stop().await.is_in_order());
}
