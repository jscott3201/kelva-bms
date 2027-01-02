//! What a look makes of the heartbeats, on a clock that each test moves by hand, and what the whole node does with them.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::sync::mpsc;
use std::time::Instant;

use kelva_base::clock::SimulatedClock;
use kelva_base::store::Store;
use kelva_base::supervision::RestartRule;
use kelva_base::supervision::faults::{Fault, Injected};
use kelva_bench_device::Point as Simulated;
use serde_json::{Value as Json, json};
use tokio::runtime::Handle;

use super::*;
use crate::node::Why;
use crate::node::api::ApiService;
use crate::node::journal;
use crate::node::parts::{Parts, RunningDriver};
use crate::node::tests::building::{
    Building, Exits, Folder, Log, Running, SECOND, boot, until, untrusted,
};
use crate::node::tests::recording::{changes, runs_before};
use crate::node::tests::watching::lose_for_good;

pub mod blocked_workers;
mod ending;
mod gone;
pub mod hanging;
mod judged;
mod keeps_changing;
mod overruns;
mod pings;
pub mod recorder;
pub mod replacing;
mod restarting;
mod told_later;
mod two_runtimes;

const WITH_A_HEARTBEAT: [Part; 8] = [
    Part::Scan,
    Part::Loader,
    Part::StateWriter,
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

    /// Lets only these parts be stalled, and no runtime. The clock of a node in a test goes on much faster than the time in
    /// which its threads wait for each other.
    pub fn judge_only(&self, parts: &[Part]) {
        let mut children = lock(&self.children);
        children.runtimes.core = None;
        for child in &mut children.list {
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

    /// How many looks have [counted a whole second](Children::seconds_of_the_stop) of the stop, also those that nobody
    /// asked for.
    pub fn seconds_of_the_stop(&self) -> u64 {
        lock(&self.children).seconds_of_the_stop
    }

    /// Looks on this thread, where the test has the lines of it in its log. For a node whose own supervisor [has
    /// ended](end_of_the_supervisor), and that can go on.
    pub fn look_here(&self, time: Duration, clock: &SimulatedClock) {
        clock.advance(time);
        let mut children = lock(&self.children);
        // Nobody sends the runtimes a wake-up any more.
        children.answers = Answers::default();
        let fault = children.round(clock.clock().now().monotonic(), || false);
        assert_eq!(fault, None);
    }

    /// Whether `part` has ended, also when no look has found that yet.
    pub fn has_ended(&self, part: Part) -> bool {
        lock(&self.children).child(part).has_ended_unasked()
    }

    /// Whether the run of `part`, or its start, says that it is at the store.
    pub fn is_at_the_store(&self, part: Part) -> bool {
        let children = lock(&self.children);
        children
            .child(part)
            .served
            .as_ref()
            .unwrap()
            .is_at_the_store()
    }

    /// Whether nothing is left of what was given up of `part`.
    pub fn is_rid_of_all(&self, part: Part) -> bool {
        let children = lock(&self.children);
        children
            .child(part)
            .served
            .as_ref()
            .unwrap()
            .is_rid_of_all()
    }

    /// Asks what starts the API again.
    pub fn api<T>(&self, ask: impl FnOnce(&ApiService) -> T) -> T {
        let children = lock(&self.children);
        let served = children.child(Part::Api).served.as_ref().unwrap();
        ask(served.service().as_the_api().unwrap())
    }
}

/// A supervisor without a node, which nobody can ask for a stop any more. So no part ends its process.
pub fn alone(clock: Clock) -> Supervisor {
    let nobody_asks = watch::channel(false).1;
    let door = Exits::default().door();
    let core = CoreRuntime::of_this_task();
    let services = ServiceRuntime::of(Handle::current());
    let nobody = ServiceManager::default();
    Supervisor::start(clock, &core, &services, nobody_asks, door, nobody).unwrap()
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
    let started = Journal::start(
        &store,
        watched.clock.clock(),
        untrusted(),
        boot("first"),
        None,
    );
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
    // Three tries, and what a busy machine needs: one that ran when the stop was called, the next, and the entry of the
    // stop. One for each change would take ten seconds.
    assert!(took < count / 2 * time_of_a_try, "{took:?}");
    assert_eq!(log.with("misses the last entries").len(), 1);
    watched.children.tell_of_the_untold();
    let untold = format!("have no entry in the journal part=driver count={count}");
    assert_eq!(log.with(&untold).len(), 1);
}

/// It ends when it hears that nobody has it any more. A panic would end it as well.
pub fn end_of_the_supervisor(parts: &mut Parts) -> impl Future<Output = ()> + use<> {
    parts.supervisor.now = channel().0;
    parts.supervisor.end()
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
        child.spec.restart_rule = RestartRule::Never;
        child.spec.stall_limit = Duration::ZERO;
        child.state == ChildState::Stalled
    })
    .await;
    lose_for_good(Part::Api, &mut node).await;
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

/// The parts are taken away one after another. The threads wait in real time, so they go first.
#[tokio::test(start_paused = true)]
async fn each_part_marks_the_heartbeat_that_the_supervisor_has_for_it() {
    let (_building, mut running) = Building::with_node().await;
    let parts = &mut running.node.parts;
    // Its own looks would take the marks away from this test.
    end_of_the_supervisor(parts).await;

    only_these_are_silent(parts, &[]).await;
    let recorder = parts.supervisor.take(Part::Recorder);
    recorder.unwrap().await.unwrap();
    only_these_are_silent(parts, &[Part::Recorder]).await;
    parts.scan.take().unwrap().stop().unwrap();
    let mut gone = vec![Part::Recorder, Part::Scan];
    only_these_are_silent(parts, &gone).await;
    for service in [Part::Loader, Part::StateWriter, Part::Api] {
        parts.supervisor.take(service).unwrap().await.unwrap();
        gone.push(service);
        only_these_are_silent(parts, &gone).await;
    }

    let path = parts.authority.as_mut().unwrap().path.as_mut().unwrap();
    path.cut_off();
    let _ = path.end().await;
    gone.push(Part::Commands);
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
