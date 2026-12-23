//! What a look makes of the heartbeats, on a clock that each test moves by hand, and what the whole node does with them.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::future::poll_fn;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::task::Poll;
use std::time::Instant;

use kelva_base::clock::SimulatedClock;
use kelva_base::store::Store;
use kelva_base::supervision::faults::{Fault, Injected};
use kelva_bench_device::Point as Simulated;
use serde_json::{Value as Json, json};

use super::*;
use crate::node::Why;
use crate::node::journal;
use crate::node::parts::{Parts, Recorded, RunningDriver};
use crate::node::tests::building::{Building, Exits, Folder, Log, SECOND, boot, until};
use crate::node::tests::recording::{changes, runs_before};

mod blocked_workers;
mod ending;
pub mod hanging;
mod keeps_changing;
mod told_later;

const WITH_A_HEARTBEAT: [Part; 7] = [
    Part::Scan,
    Part::Loader,
    Part::Recorder,
    Part::Api,
    Part::Commands,
    Part::Collection,
    Part::Driver,
];

impl Children {
    fn child(&self, part: Part) -> &Child {
        let mut children = self.list.iter();
        children.find(|child| child.part == part).unwrap()
    }

    fn put_in(&self, part: Part, fault: Fault) -> Injected {
        self.child(part).pulses[0].put_in(fault)
    }
}

impl Supervisor {
    /// Makes a part fail at its next mark. It is the first thread of one that has several.
    pub fn put_in(&self, part: Part, fault: Fault) -> Injected {
        lock(&self.children).put_in(part, fault)
    }

    /// Lets only these parts be stalled. The clock of a node in a test goes on much faster than the time in which its
    /// threads wait for each other.
    pub fn judge_only(&self, parts: &[Part]) {
        for child in &mut lock(&self.children).list {
            if !parts.contains(&child.part) {
                child.spec.stall_limit = Duration::MAX;
            }
        }
    }

    /// What has the thread look, for a test that has the node do something at the same time.
    pub fn looker(&self) -> Looker {
        Looker {
            children: Arc::clone(&self.children),
            now: self.now.clone(),
        }
    }
}

/// Has the thread of a supervisor look, so that a test need not wait for the second between two looks.
pub struct Looker {
    children: Arc<Mutex<Children>>,
    now: Sender<()>,
}

impl Looker {
    /// Makes a part fail, as [the supervisor](Supervisor::put_in) does.
    pub fn put_in(&self, part: Part, fault: Fault) -> Injected {
        lock(&self.children).put_in(part, fault)
    }

    /// Has it look at once, and does not wait for that.
    pub fn look_now(&self) {
        self.now.send(()).unwrap();
    }

    /// Lets this time pass on the clock of the node, and waits until the thread has looked after that. Gives false when it
    /// looks no more, because it ends the process.
    pub fn look_after(&self, time: Duration, clock: &SimulatedClock, exits: &Exits) -> bool {
        clock.advance(time);
        let now = clock.clock().now().monotonic();
        self.look_now();
        let began = Instant::now();
        while lock(&self.children).looked < Some(now) {
            if exits.has_one() {
                return false;
            }
            assert!(began.elapsed() < 30 * SECOND, "nobody looks");
            thread::sleep(SECOND / 10_000);
        }
        !exits.has_one()
    }
}

/// A supervisor without a node, which nobody can ask for a stop any more. So no part ends its process.
pub fn alone(clock: Clock) -> Supervisor {
    let nobody_asks = watch::channel(false).1;
    let door = Exits::default().door();
    Supervisor::start(clock, Handle::current(), nobody_asks, door).unwrap()
}

/// Parts that only a test marks for, and the clock that their looks go by.
pub struct Watched {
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
        self.children.add(part, spec);
        let heartbeat = self.children.heartbeat(part);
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
        self.children.child(part).state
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

/// As in a pool of scan threads. It makes no difference which one hangs.
#[test]
fn a_part_with_several_threads_is_stalled_when_one_of_them_is_silent_and_the_others_work() {
    for hangs in 0..3 {
        let mut watched = Watched::new();
        let mut threads = vec![watched.watch(Part::Scan, specs::SCAN)];
        threads.extend([Part::Scan; 2].map(|part| watched.children.heartbeat(part)));
        let mut look_while = |marks: &dyn Fn(usize) -> bool| {
            let marked = threads.iter().enumerate().filter(|(at, _)| marks(*at));
            marked.for_each(|(_, heartbeat)| heartbeat.mark());
            watched.look_after(SECOND);
            watched.state(Part::Scan)
        };
        assert_eq!(look_while(&|_| true), ChildState::Running);
        for _ in 0..9 {
            assert_eq!(look_while(&|at| at != hangs), ChildState::Running);
        }
        assert_eq!(look_while(&|at| at != hangs), ChildState::Stalled);
        // Each of them has to go on.
        assert_eq!(look_while(&|at| at != hangs), ChildState::Stalled);
        assert_eq!(look_while(&|at| at == hangs), ChildState::Running);
    }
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
    watched.children.add(Part::Api, specs::API);
    let _silent = watched.children.heartbeat(Part::Api);
    let stopping = (ChildState::Stopping, Cause::NodeStops);
    watched.children.go(Part::Driver, stopping.0, stopping.1);
    assert_eq!(watched.stalls_after(Part::Driver), None);
    assert_eq!(watched.state(Part::Driver), ChildState::Stopping);
    assert_eq!(watched.state(Part::Api), ChildState::Starting);
}

#[test]
fn a_stalled_part_that_ends_was_stalled_before_also_when_its_stop_finds_that() {
    let (mut watched, _heartbeat) = Watched::with_driver();
    assert!(watched.stalls_after(Part::Driver).is_some());
    let stopping = (ChildState::Stopping, Cause::NodeStops);
    watched.children.go(Part::Driver, stopping.0, stopping.1);
    // The second time it is as before.
    let now = watched.clock.clock().now().monotonic();
    for _ in 0..2 {
        let before = watched.children.ended(Part::Driver, now);
        assert_eq!(before, Some(ChildState::Stalled));
    }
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

    // Each of them has had work, and says so after its last mark.
    let (tells, lock) = (tell.clone(), Arc::clone(&never_free));
    tokio::spawn(async move {
        blocks.while_idle(async {}).await;
        tells.send(()).unwrap();
        let _ = held.recv();
    });
    tokio::spawn(async move {
        waits.while_idle(async {}).await;
        tell.send(()).unwrap();
        let _guard = lock.lock().await;
        waits.mark();
    });
    let _ = (told.recv().await, told.recv().await);
    watched.look_after(SECOND);
    let after = watched.stalls_after(Part::Commands).unwrap();
    assert!((10..=12).contains(&after), "{after}");
    assert_eq!(watched.state(Part::Collection), ChildState::Stalled);
    drop(go_on);
}

/// A change at each look, and a store that takes no entry. Each try waits for the whole time of the store.
#[test]
fn a_store_that_somebody_has_locked_delays_neither_a_look_nor_the_stop() {
    let log = Log::new();
    let folder = Folder::new();
    let store = Store::open(&folder.store()).unwrap();
    let mut watched = Watched::new();
    let started = Journal::start(&store, watched.clock.clock(), boot("first"));
    let (_, mut journal) = started.unwrap();
    let time_of_a_try = SECOND / 4;
    journal.writer.wait_at_most(time_of_a_try);
    let mut entries = Entries::start(watched.clock.clock()).unwrap();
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
        watched.look_after(60 * SECOND);
    }
    let entries = watched.children.entries.take().unwrap();
    let last = journal::Stopped::of(journal::Cause::Asked, &[], None);
    assert!(entries.stop(last).is_err());
    let took = began.elapsed();
    // Two tries, and what a busy machine needs. One for each change would take ten seconds.
    assert!(took < count / 2 * time_of_a_try, "{took:?}");
    assert_eq!(log.with("misses the last entries").len(), 1);
    watched.children.tell_of_the_untold();
    let untold = format!("have no entry in the journal part=driver count={count}");
    assert_eq!(log.with(&untold).len(), 1);
}

/// It ends when it hears that nobody has it any more. A panic would end it as well.
fn end_of_the_supervisor(parts: &mut Parts) -> impl Future<Output = ()> + use<> {
    parts.supervisor.now = channel().0;
    parts.supervisor.end()
}

/// Nobody would see a part that hangs, so this counts as a part that the node cannot go on without.
#[tokio::test(start_paused = true)]
async fn a_node_whose_supervisor_is_gone_ends_the_process_and_keeps_its_claims() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    end_of_the_supervisor(&mut node.node.parts).await;
    // The task of the node takes this exit, and it is cut off there.
    {
        let mut runs = std::pin::pin!(node.node.until_it_is_to_stop());
        let ended = poll_fn(|context| {
            let runs = AssertUnwindSafe(|| runs.as_mut().poll(context));
            match catch_unwind(runs) {
                Ok(why) => why.map(Some),
                Err(_) => Poll::Ready(None),
            }
        });
        assert_eq!(ended.await, None);
    }
    assert_eq!(building.exits.take(), [CoreFault::Unwatched]);
    let told = "ERROR nobody watches the parts of the node any more, so it ends now and keeps its claims; start it again";
    assert_eq!(log.with("nobody watches"), [told]);
    assert_eq!(building.ledger(), ["applied - - -"]);
    node.crash().await;

    let next = building.start("second").await;
    building.until_slot(Simulated::SupplyFanCommand, None).await;
    assert!(next.node.stop().await.is_in_order());
    let before = runs_before(&building);
    assert_eq!(before[1], json!({"ended": "without_notice"}));
}

/// The stop needs nobody who watches.
#[tokio::test(start_paused = true)]
async fn a_stop_that_was_asked_for_goes_before_the_end_of_the_supervisor() {
    let (building, mut node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    end_of_the_supervisor(&mut node.node.parts).await;
    node.ask.send_replace(true);
    assert_eq!(node.node.until_it_is_to_stop().await, Why::Asked);
    assert!(node.node.stop().await.is_in_order());
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, None);
}

/// Each look finds its limit over, as if it hung. It is a service, so the node runs on.
#[tokio::test(start_paused = true)]
async fn a_node_tells_of_a_stalled_part_that_ends_with_that_state() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let mut node = node.node;
    let children = Arc::clone(&node.parts.supervisor.children);
    until("the API is stalled", || {
        let mut children = lock(&children);
        let mut all = children.list.iter_mut();
        let child = all.find(|child| child.part == Part::Api).unwrap();
        child.spec.stall_limit = Duration::ZERO;
        child.state == ChildState::Stalled
    })
    .await;
    node.parts.api.as_ref().unwrap().task.cut_off();
    assert!(matches!(node.until_it_is_to_stop().await, Why::Ended(_)));
    let told = log.with("ended without being asked");
    let words = "part=API before=stalled cause=";
    assert!(told.len() == 1 && told[0].contains(words), "{told:?}");
    let _ = node.stop().await;
    let changes = changes(&building);
    let state = |change: &Json| ["part", "before", "after"].map(|it| change[it].clone());
    let states: Vec<_> = changes.iter().map(state).collect();
    let expected = [
        ["api", "running", "stalled"],
        ["api", "stalled", "stopping"],
    ];
    assert_eq!(states, expected.map(|states| states.map(Json::from)));
}

fn silence(parts: &Parts, part: Part, passed: Duration) -> Duration {
    let mut children = lock(&parts.supervisor.children);
    let child = children.list.iter_mut().find(|child| child.part == part);
    child.unwrap().silence(passed).unwrap()
}

/// Each part that is there marks its own heartbeat, and nobody marks for those that are gone.
async fn only_these_are_silent(parts: &Parts, gone: &[Part]) {
    for part in WITH_A_HEARTBEAT {
        silence(parts, part, SECOND);
    }
    let mut waiting = WITH_A_HEARTBEAT.to_vec();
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
    end_of_the_supervisor(parts).await;

    only_these_are_silent(parts, &[]).await;
    let Recorded { recording, .. } = parts.recording.take().unwrap();
    let _ = recording.stop().unwrap();
    only_these_are_silent(parts, &[Part::Recorder]).await;
    parts.scan.take().unwrap().stop().unwrap();
    let mut gone = vec![Part::Recorder, Part::Scan];
    only_these_are_silent(parts, &gone).await;
    parts.loader.take().unwrap().stop().unwrap();
    gone.push(Part::Loader);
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
