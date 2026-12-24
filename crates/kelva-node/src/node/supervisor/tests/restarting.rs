//! A child of the test that is started again. The test makes each look, and says how each start goes and when it goes on.

use std::future::pending;
use std::panic::panic_any;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;

use kelva_base::supervision::{Place, RestartRule};
use tokio::sync::Notify;
use tokio::task::{AbortHandle, spawn};
use tokio::time::{sleep, timeout};

use super::hanging::wait_until;
use super::*;

/// How a start goes.
enum Way {
    /// It waits at the store until the test lets go, and the part is there then.
    AtTheStore(Receiver<()>),
    /// It waits somewhere else.
    Elsewhere(Receiver<()>),
    /// It waits at the store, lets go of the sender when that is over, and waits somewhere else then.
    AtBoth(Receiver<()>, Sender<()>, Receiver<()>),
    Fails,
    Panics,
    /// It panics, and so does dropping what that panic carries.
    PanicsTwice,
    Works,
}

/// What the child of the test has seen.
#[derive(Default)]
struct Seen {
    /// The starts to come, the next one last. One that is not named works.
    starts: Vec<Way>,
    /// How many starts have begun, on a helper.
    begun: usize,
    given_up: usize,
    /// Every run that was handed over, in its order.
    runs: Vec<Arc<Run>>,
}

/// One run, which ends when the test says so.
#[derive(Default)]
struct Run {
    heartbeat: Heartbeat,
    has_begun: AtomicBool,
    has_ended: AtomicBool,
    /// How often it has held the store for too long.
    own_trips: AtomicU64,
    /// It holds the store for too long and ends for that, right when somebody asks whether it has ended.
    ends_when_asked: AtomicBool,
    is_at_the_store: AtomicBool,
    is_gone: AtomicBool,
}

/// What a start dies of here.
struct Panicking;

impl Drop for Panicking {
    fn drop(&mut self) {
        panic!("a test wanted this panic, in what the first one carried");
    }
}

type Shared = Arc<Mutex<Seen>>;

struct Kit(Shared);

struct OfTheKit(Arc<Run>);

fn seen(shared: &Shared) -> MutexGuard<'_, Seen> {
    shared.lock().unwrap()
}

impl Service for Kit {
    /// What is given up can leave the store at once.
    fn give_up(&mut self) {
        let mut seen = seen(&self.0);
        seen.given_up += 1;
        let run = seen.runs.last().unwrap();
        run.is_at_the_store.store(false, Ordering::Relaxed);
    }

    fn start(&mut self, heartbeat: Heartbeat) -> Start {
        let shared = Arc::clone(&self.0);
        Box::new(move |place: &Place| {
            let way = {
                let mut seen = seen(&shared);
                seen.begun += 1;
                seen.starts.pop().unwrap_or(Way::Works)
            };
            match way {
                Way::AtTheStore(held) => drop(place.at_the_store(|| held.recv())),
                Way::Elsewhere(held) => drop(held.recv()),
                Way::AtBoth(store, leaves, held) => {
                    let _ = place.at_the_store(|| store.recv());
                    drop(leaves);
                    let _ = held.recv();
                }
                Way::Fails => return Err("a test wanted this".to_owned()),
                Way::Panics => panic!("a test wanted this panic"),
                Way::PanicsTwice => panic_any(Panicking),
                Way::Works => {}
            }
            let run = Arc::new(Run {
                heartbeat,
                ..Run::default()
            });
            seen(&shared).runs.push(Arc::clone(&run));
            Ok(Box::new(OfTheKit(run)))
        })
    }
}

impl super::super::Running for OfTheKit {
    fn begin(&self) {
        self.0.has_begun.store(true, Ordering::Relaxed);
    }

    fn has_ended(&self) -> bool {
        if self.0.ends_when_asked.load(Ordering::Relaxed) {
            self.0.own_trips.store(1, Ordering::Relaxed);
            self.0.has_ended.store(true, Ordering::Relaxed);
        }
        self.0.has_ended.load(Ordering::Relaxed)
    }

    fn own_trips(&self) -> u64 {
        self.0.own_trips.load(Ordering::Relaxed)
    }

    fn is_at_the_store(&self) -> bool {
        self.0.is_at_the_store.load(Ordering::Relaxed)
    }

    fn stop(self: Box<Self>) -> End {
        Box::pin(async { Ok(()) })
    }
}

impl Drop for OfTheKit {
    fn drop(&mut self) {
        self.0.is_gone.store(true, Ordering::Relaxed);
    }
}

/// The part whose name the child has.
const CHILD: Part = Part::Api;

const SPEC: ChildSpec = specs::LOADER;

/// The child, which runs, and the looks at it.
struct Tried {
    watched: Watched,
    shared: Shared,
    /// Whether somebody has asked for a stop.
    is_asked: bool,
}

impl Tried {
    fn new(spec: ChildSpec) -> Self {
        let mut watched = Watched::new();
        watched.children.add(CHILD, spec);
        let run = Arc::new(Run {
            heartbeat: watched.children.heartbeat(CHILD),
            ..Run::default()
        });
        let shared = Shared::default();
        seen(&shared).runs.push(Arc::clone(&run));
        let run = Box::new(OfTheKit(run));
        let served = Served::of(Box::new(Kit(Arc::clone(&shared))), run);
        watched.children.child_mut(CHILD).unwrap().served = Some(served);
        let (running, started) = (ChildState::Running, Cause::Started);
        watched.children.go(CHILD, running, started);
        let mut tried = Self {
            watched,
            shared,
            is_asked: false,
        };
        tried.look_after(Duration::ZERO);
        tried
    }

    /// The next start goes this way, until what this gives is dropped.
    fn next(&self, way: impl FnOnce(Receiver<()>) -> Way) -> Sender<()> {
        let (lets_go, held) = channel();
        seen(&self.shared).starts.insert(0, way(held));
        lets_go
    }

    /// One round of the supervisor, which finds no fault of a core part.
    fn look_after(&mut self, time: Duration) -> ChildState {
        assert_eq!(self.watched.round_after(time, self.is_asked), None);
        self.state()
    }

    fn state(&self) -> ChildState {
        self.watched.state(CHILD)
    }

    fn served(&self) -> &Served {
        let child = self.watched.children.child(CHILD);
        child.served.as_ref().unwrap()
    }

    fn hanging(&self) -> usize {
        self.served().hanging()
    }

    fn begun(&self) -> usize {
        seen(&self.shared).begun
    }

    fn run(&self, at: usize) -> Arc<Run> {
        Arc::clone(&seen(&self.shared).runs[at])
    }

    fn newest(&self) -> Arc<Run> {
        Arc::clone(seen(&self.shared).runs.last().unwrap())
    }

    /// The newest run ends, and a look finds that.
    fn ends(&mut self) -> ChildState {
        self.newest().has_ended.store(true, Ordering::Relaxed);
        self.look_after(Duration::ZERO)
    }

    /// The newest run has held the store so many times when a look comes. It has ended for that, or it goes on.
    fn holds(&mut self, times: u64, has_ended: bool) -> ChildState {
        let run = self.newest();
        run.has_ended.store(has_ended, Ordering::Relaxed);
        run.own_trips.store(times, Ordering::Relaxed);
        self.look_after(Duration::ZERO)
    }

    /// Looks without a pause until the child is in `state`. No time passes for it.
    fn until(&mut self, state: ChildState) {
        wait_until("the child comes to this", || {
            self.look_after(Duration::ZERO) == state
        });
    }

    /// Waits for the back-off of so many seconds, in which nothing is started, and for the start after it to begin.
    fn backs_off(&mut self, seconds: u32) {
        let begun = self.begun();
        assert_eq!(self.state(), ChildState::BackingOff);
        for _ in 0..2 * seconds - 1 {
            assert_eq!(self.look_after(SECOND / 2), ChildState::BackingOff);
        }
        assert_eq!(self.begun(), begun);
        assert_ne!(self.look_after(SECOND / 2), ChildState::BackingOff);
        wait_until("the start has begun", || self.begun() > begun);
    }
}

#[test]
fn a_part_that_ends_is_started_again_after_its_back_off_and_is_parked_by_its_fourth_failure() {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    for seconds in [1, 2, 4] {
        assert_eq!(tried.ends(), ChildState::BackingOff);
        tried.backs_off(seconds);
        tried.until(ChildState::Running);
    }
    let told = log.with("").len();
    assert_eq!(tried.ends(), ChildState::Parked);
    for _ in 0..2000 {
        assert_eq!(tried.look_after(SECOND), ChildState::Parked);
    }
    assert_eq!((tried.begun(), seen(&tried.shared).given_up), (3, 4));
    let parked = "ERROR a part is parked and stays down; start the node again to have the part back part=API \
                  before=running after=parked cause=\"too_many_failures\"";
    assert_eq!(log.with("")[told..], [parked]);
}

/// Each of them is a failure like the end of a run. The log has why.
#[test]
fn a_start_that_fails_or_panics_is_followed_by_the_next_one_until_the_part_is_parked() {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    seen(&tried.shared).starts = vec![Way::Fails, Way::Panics, Way::Fails];
    assert_eq!(tried.ends(), ChildState::BackingOff);
    for (seconds, then) in [
        (1, ChildState::BackingOff),
        (2, ChildState::BackingOff),
        (4, ChildState::Parked),
    ] {
        tried.backs_off(seconds);
        tried.until(then);
    }
    assert_eq!((tried.begun(), tried.hanging()), (3, 0));
    let causes = ["a test wanted this", "it panicked", "a test wanted this"];
    let expected =
        causes.map(|cause| format!("ERROR a part was not started part=API cause=\"{cause}\""));
    assert_eq!(log.with("not started"), expected);
}

/// The process would be gone if its helper did not contain that drop. A part without a limit has as many such starts as the
/// test wants.
#[test]
fn a_start_that_panics_with_what_panics_when_it_is_dropped_is_a_failure_like_any_other() {
    let mut tried = Tried::new(ChildSpec {
        restart_limit: None,
        ..SPEC
    });
    tried.ends();
    for seconds in [1, 2, 4, 8, 16, 32] {
        seen(&tried.shared).starts.push(Way::PanicsTwice);
        tried.backs_off(seconds);
        tried.until(ChildState::BackingOff);
        assert_eq!(tried.hanging(), 0);
    }
    tried.backs_off(60);
    tried.until(ChildState::Running);
}

/// The store is held for much longer than any limit of the part.
#[test]
fn a_start_that_hangs_at_the_store_has_one_helper_and_is_no_failure_and_the_part_runs_when_it_is_free()
 {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    let store = tried.next(Way::AtTheStore);
    tried.ends();
    tried.backs_off(1);
    for _ in 0..2000 {
        assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    }
    assert_eq!((tried.begun(), tried.hanging()), (1, 0));
    assert_eq!(log.with("the store holds up the start").len(), 1);
    drop(store);
    tried.until(ChildState::Running);
    assert!(tried.run(1).has_begun.load(Ordering::Relaxed));
    // That was one restart, long ago.
    assert_eq!(tried.ends(), ChildState::BackingOff);
    tried.backs_off(1);
}

/// It hangs again and again, and each time the thread of the start before it comes back late.
#[test]
fn a_start_that_hangs_elsewhere_has_failed_after_the_stall_limit_and_what_it_gives_later_is_ended()
{
    let mut tried = Tried::new(SPEC);
    let lets_go = tried.next(Way::Elsewhere);
    tried.ends();
    tried.backs_off(1);
    for _ in 1..SPEC.stall_limit.as_secs() {
        assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    }
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    assert_eq!(tried.hanging(), 1);
    drop(lets_go);
    wait_until("it hands over what nobody takes", || {
        tried.look_after(Duration::ZERO);
        tried.hanging() == 0
    });
    let late = tried.run(1);
    assert!(late.is_gone.load(Ordering::Relaxed) && !late.has_begun.load(Ordering::Relaxed));
    tried.backs_off(2);
    tried.until(ChildState::Running);
    assert!(tried.run(2).has_begun.load(Ordering::Relaxed));
}

/// Its time at the store does not count, and what comes after that does.
#[test]
fn a_start_that_was_at_the_store_and_hangs_when_that_is_free_has_failed_after_the_stall_limit() {
    let mut tried = Tried::new(SPEC);
    let (leaves, has_left) = channel::<()>();
    let (_lets_go, held) = channel();
    let store = tried.next(|store| Way::AtBoth(store, leaves, held));
    tried.ends();
    tried.backs_off(1);
    for _ in 0..100 {
        assert_eq!(tried.look_after(SECOND), ChildState::Starting);
    }
    drop(store);
    assert!(has_left.recv().is_err());
    let mut looks = 0;
    while tried.look_after(SECOND) == ChildState::Starting {
        looks += 1;
        assert!(looks < SPEC.stall_limit.as_secs(), "nobody sees it");
    }
    assert_eq!(
        (tried.state(), tried.hanging()),
        (ChildState::BackingOff, 1)
    );
}

/// One hangs, and that is no reason to park the part when another run ends or another start fails.
#[test]
fn a_part_of_which_one_thread_hangs_is_started_again_after_its_next_run_ended_or_its_next_start_failed()
 {
    for start_fails in [false, true] {
        let mut tried = Tried::new(SPEC);
        while tried.look_after(SECOND) == ChildState::Running {}
        assert_eq!(tried.hanging(), 1);
        if start_fails {
            seen(&tried.shared).starts.push(Way::Fails);
        }
        tried.backs_off(1);
        if !start_fails {
            tried.until(ChildState::Running);
            tried.ends();
        }
        tried.until(ChildState::BackingOff);
        assert_eq!(tried.hanging(), 1);
        tried.backs_off(2);
        tried.until(ChildState::Running);
    }
}

/// The thread of the run is still there, and the helper of the start is the second one.
#[test]
fn a_start_that_hangs_beside_a_run_that_hangs_parks_the_part() {
    let mut tried = Tried::new(SPEC);
    while tried.look_after(SECOND) == ChildState::Running {}
    let _lets_go = tried.next(Way::Elsewhere);
    tried.backs_off(1);
    while tried.look_after(SECOND) == ChildState::Starting {}
    assert_eq!((tried.state(), tried.hanging()), (ChildState::Parked, 2));
}

#[test]
fn a_second_thread_that_hangs_at_the_same_time_parks_a_part_and_one_that_came_back_does_not_count()
{
    for comes_back in [false, true] {
        let log = Log::new();
        let mut tried = Tried::new(SPEC);
        // The first run falls silent, and its thread is still there.
        let stall_limit = SPEC.stall_limit.as_secs();
        for _ in 1..stall_limit {
            assert_eq!(tried.look_after(SECOND), ChildState::Running);
        }
        // It is given up in the look that finds it.
        assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
        assert_eq!(tried.hanging(), 1);
        tried.backs_off(1);
        tried.until(ChildState::Running);
        let first = tried.run(0);
        first.has_ended.store(comes_back, Ordering::Relaxed);
        // Its marks say nothing about the one that runs.
        for _ in 1..stall_limit {
            first.heartbeat.mark();
            assert_eq!(tried.look_after(SECOND), ChildState::Running);
        }
        first.heartbeat.mark();
        let (state, hanging) = if comes_back {
            (ChildState::BackingOff, 1)
        } else {
            (ChildState::Parked, 2)
        };
        assert_eq!(tried.look_after(SECOND), state);
        assert_eq!(tried.hanging(), hanging);
        let parked = log.with("before=stalled after=parked cause=\"too_many_hang\"");
        assert_eq!(parked.len(), usize::from(!comes_back));
    }
}

/// The first run is over for that, whether it ends by itself or not. What it does later is not the doing of the next one.
#[test]
fn a_run_that_holds_the_store_is_given_up_and_the_next_one_that_does_so_in_ten_minutes_parks_the_part()
 {
    for has_ended in [false, true] {
        let log = Log::new();
        let mut tried = Tried::new(SPEC);
        assert_eq!(tried.holds(1, has_ended), ChildState::BackingOff);
        assert_eq!(tried.hanging(), usize::from(!has_ended));
        let first = tried.run(0);
        tried.backs_off(1);
        tried.until(ChildState::Running);
        first.own_trips.store(9, Ordering::Relaxed);
        for _ in 0..500 {
            tried.newest().heartbeat.mark();
            assert_eq!(tried.look_after(SECOND), ChildState::Running);
        }
        assert_eq!(tried.holds(1, has_ended), ChildState::Parked);
        let line = |after, cause| format!("before=running after={after} cause=\"{cause}\"");
        let lines = [
            line("backing_off", "held_the_store"),
            line("parked", "held_the_store_twice"),
        ];
        assert_eq!(lines.map(|line| log.with(&line).len()), [1, 1]);
        assert_eq!(log.with("ended_unasked"), [""; 0]);
    }
}

#[test]
fn two_holds_of_the_store_at_one_look_park_a_part_at_once_and_two_with_ten_minutes_between_do_not()
{
    let mut tried = Tried::new(SPEC);
    assert_eq!(tried.holds(2, true), ChildState::Parked);

    let mut tried = Tried::new(SPEC);
    tried.holds(1, true);
    tried.backs_off(1);
    tried.until(ChildState::Running);
    for _ in 0..600 {
        tried.newest().heartbeat.mark();
        assert_eq!(tried.look_after(SECOND), ChildState::Running);
    }
    assert_eq!(tried.holds(1, true), ChildState::BackingOff);
}

#[test]
fn a_run_that_holds_the_store_and_ends_in_the_middle_of_a_look_has_not_ended_unasked() {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    let run = tried.newest();
    run.ends_when_asked.store(true, Ordering::Relaxed);
    assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    let line = "after=backing_off cause=\"held_the_store\"";
    assert_eq!(log.with(line).len(), 1);
}

/// Four runs fail one after the other, all of them at the store or all elsewhere. One that hangs ends before the next.
#[test]
fn only_a_silence_at_the_store_never_parks_a_part_and_every_other_failure_there_or_elsewhere_does()
{
    let is_silent = |tried: &mut Tried| {
        while tried.look_after(SECOND) == ChildState::Running {}
        tried.state()
    };
    let ends = |tried: &mut Tried| tried.ends();
    let holds_and_ends = |tried: &mut Tried| tried.holds(1, false);
    let backs_off = ChildState::BackingOff;
    type Fails = fn(&mut Tried) -> ChildState;
    let rows: [(Fails, bool, Fails, ChildState); 4] = [
        (is_silent, true, is_silent, backs_off),
        (is_silent, false, is_silent, ChildState::Parked),
        (ends, true, ends, ChildState::Parked),
        (holds_and_ends, true, ends, ChildState::Parked),
    ];
    for (number, (first, is_there, others, expected)) in rows.into_iter().enumerate() {
        let mut tried = Tried::new(SPEC);
        for (count, fails) in [first, others, others, others].into_iter().enumerate() {
            let run = tried.newest();
            run.is_at_the_store.store(is_there, Ordering::Relaxed);
            let state = fails(&mut tried);
            run.has_ended.store(true, Ordering::Relaxed);
            if count == 3 {
                assert_eq!(state, expected, "{number}");
                break;
            }
            tried.backs_off(1 << count);
            tried.until(ChildState::Running);
        }
    }
}

/// It is about to end, and only the one from before hangs.
#[test]
fn a_run_that_holds_the_store_beside_one_that_hangs_is_no_second_one_that_hangs() {
    let mut tried = Tried::new(SPEC);
    while tried.look_after(SECOND) == ChildState::Running {}
    tried.backs_off(1);
    tried.until(ChildState::Running);
    assert_eq!(tried.holds(1, false), ChildState::BackingOff);
    assert_eq!(tried.hanging(), 2);
}

/// No look has found it. The supervisor keeps nothing that the service was to be started with.
#[tokio::test]
async fn a_stop_tells_of_a_run_that_has_held_the_store_and_lets_go_of_the_service() {
    let log = Log::new();
    let mut tried = Tried::new(SPEC);
    let run = tried.newest();
    run.own_trips.store(1, Ordering::Relaxed);
    run.has_ended.store(true, Ordering::Relaxed);
    let children = std::mem::take(&mut tried.watched.children);
    let node = super::ending::by_hand(children, &Exits::default());
    let ends = node.take(CHILD).unwrap();
    assert_eq!(ends.await, Ok(()));
    assert_eq!(
        log.with("after=backing_off cause=\"held_the_store\"").len(),
        1
    );
    assert_eq!(Arc::strong_count(&tried.shared), 1);
}

/// It fails far more often than another part may, and three of its threads hang.
#[test]
fn a_part_without_a_limit_is_never_parked_and_waits_while_too_many_of_its_threads_hang() {
    let spec = ChildSpec {
        restart_limit: None,
        hanging_limit: 3,
        ..SPEC
    };
    let mut tried = Tried::new(spec);
    for seconds in [1, 2, 4, 8, 16, 32, 60, 60] {
        assert_eq!(tried.ends(), ChildState::BackingOff);
        tried.backs_off(seconds);
        tried.until(ChildState::Running);
    }
    let first = seen(&tried.shared).runs.len() - 1;
    for hanging in 1..=3 {
        while tried.look_after(SECOND) == ChildState::Running {}
        assert_eq!(tried.state(), ChildState::BackingOff);
        assert_eq!(tried.hanging(), hanging);
        if hanging < 3 {
            tried.backs_off(60);
            tried.until(ChildState::Running);
        }
    }
    let begun = tried.begun();
    for _ in 0..2000 {
        assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    }
    assert_eq!(tried.begun(), begun);
    tried.run(first).has_ended.store(true, Ordering::Relaxed);
    tried.until(ChildState::Running);
    assert_eq!((tried.begun(), tried.hanging()), (begun + 1, 2));
}

/// The start is at the store, or somewhere else, or has just handed the part over and no look has taken it.
#[test]
fn what_a_start_hands_over_when_a_stop_has_begun_never_becomes_the_part_and_nothing_is_started() {
    for is_done_before in [false, true] {
        for way in [Way::AtTheStore, Way::Elsewhere] {
            let mut tried = Tried::new(SPEC);
            let mut lets_go = Some(tried.next(way));
            tried.ends();
            tried.backs_off(1);
            if is_done_before {
                lets_go.take();
                wait_until("it has handed over", || tried.served().has_handed_over());
            }
            tried.is_asked = true;
            assert_eq!(tried.look_after(SECOND), ChildState::Starting);
            drop(lets_go);
            wait_until("it is ended", || {
                let runs = &seen(&tried.shared).runs;
                runs.get(1)
                    .is_some_and(|run| run.is_gone.load(Ordering::Relaxed))
            });
            assert!(!tried.run(1).has_begun.load(Ordering::Relaxed));
            for _ in 0..100 {
                assert_eq!(tried.look_after(SECOND), ChildState::Starting);
            }
            assert_eq!(tried.begun(), 1);
        }
    }
}

/// The wait is over in the look that sees the request, and long after it.
#[test]
fn nothing_is_started_from_the_look_on_that_sees_the_request_for_a_stop() {
    let mut tried = Tried::new(SPEC);
    tried.ends();
    assert_eq!(tried.look_after(SECOND / 2), ChildState::BackingOff);
    tried.is_asked = true;
    for _ in 0..100 {
        assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    }
    assert_eq!(tried.begun(), 0);
}

/// Nobody has asked for it: another part has ended, and the node is at the steps of its stop.
#[test]
fn nothing_is_started_while_the_node_stops_by_itself() {
    let mut tried = Tried::new(SPEC);
    tried.ends();
    tried.watched.children.stop = Some(Stop::default());
    tried.watched.children.stopping = Some(Part::Driver);
    for _ in 0..5 {
        assert_eq!(tried.look_after(SECOND), ChildState::BackingOff);
    }
    assert_eq!(tried.begun(), 0);
}

/// A fault of a core part goes first, and the part that fails with it is not started any more.
#[test]
fn a_core_part_that_hangs_ends_the_process_also_while_a_service_backs_off_or_is_parked() {
    for ends in [1, 4] {
        let mut tried = Tried::new(SPEC);
        let _silent = tried.watched.watch(Part::Driver, specs::DRIVER);
        for seconds in 1..=ends {
            tried.ends();
            if seconds < ends {
                tried.backs_off(1 << (seconds - 1));
                tried.until(ChildState::Running);
            }
        }
        let (_, fault) = tried.watched.ends_after(false).unwrap();
        assert_eq!(fault, CoreFault::Silent(Part::Driver));
    }
}

/// Its end is left to whoever stops the node, and the supervisor tells who it was.
#[tokio::test]
async fn a_part_whose_specification_says_never_is_not_started_again_and_the_node_is_to_stop() {
    let mut tried = Tried::new(ChildSpec {
        restart_rule: RestartRule::Never,
        ..SPEC
    });
    // One that only hangs is told, as before.
    for _ in 0..100 {
        tried.look_after(SECOND);
    }
    assert_eq!((tried.state(), tried.hanging()), (ChildState::Stalled, 0));
    assert_eq!(tried.ends(), ChildState::Stalled);
    for _ in 0..100 {
        tried.look_after(SECOND);
    }
    assert_eq!((tried.begun(), seen(&tried.shared).given_up), (0, 0));
    let children = std::mem::take(&mut tried.watched.children);
    let node = super::ending::by_hand(children, &Exits::default());
    assert_eq!(node.lost().await, CHILD);
}

/// A task that falls silent. It ends when it is told to, or not.
struct Silent {
    told: Arc<Notify>,
    aborts: AbortHandle,
}

impl super::super::Running for Silent {
    fn has_ended(&self) -> bool {
        self.aborts.is_finished()
    }

    fn cancel(&mut self) {
        self.told.notify_one();
    }

    fn abort(&mut self) {
        self.aborts.abort();
    }

    fn stop(self: Box<Self>) -> End {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test(start_paused = true)]
async fn a_task_that_hangs_is_cancelled_and_aborted_when_its_stop_limit_is_over() {
    let stop_limit = 3 * SECOND;
    for ends_when_told in [true, false] {
        let mut tried = Tried::new(ChildSpec { stop_limit, ..SPEC });
        let told = Arc::new(Notify::new());
        let hears = Arc::clone(&told);
        let task = spawn(async move {
            hears.notified().await;
            if !ends_when_told {
                pending().await
            }
        });
        let aborts = task.abort_handle();
        let kit = Box::new(Kit(Arc::clone(&tried.shared)));
        let child = tried.watched.children.child_mut(CHILD).unwrap();
        child.served = Some(Served::of(kit, Box::new(Silent { told, aborts })));
        while tried.look_after(SECOND) == ChildState::Running {}
        sleep(SECOND / 10).await;
        assert_eq!(task.is_finished(), ends_when_told);
        for _ in 0..2 {
            tried.look_after(SECOND);
            sleep(SECOND / 10).await;
            assert_eq!(task.is_finished(), ends_when_told);
            assert_eq!(tried.hanging(), usize::from(!ends_when_told));
        }
        tried.look_after(SECOND);
        let ended = timeout(SECOND, task).await.unwrap();
        assert_eq!(ended.is_err(), !ends_when_told);
        tried.look_after(SECOND);
        assert_eq!(tried.hanging(), 0);
    }
}

/// The first change of the minute has its entry, and so has what is never held back. The rest waits. One of the ends is
/// because the part held the store.
#[test]
fn the_journal_has_the_end_and_the_park_at_once_and_the_starts_between_them_as_a_count() {
    let mut tried = Tried::new(SPEC);
    let folder = Folder::new();
    let store = Store::open(&folder.store()).unwrap();
    let journal = Journal::start(
        &store,
        tried.watched.clock.clock(),
        untrusted(),
        boot("first"),
    );
    let mut entries = Entries::start(tried.watched.clock.clock()).unwrap();
    entries.keep(journal.unwrap().1);
    tried.watched.children.entries = Some(entries);
    for (seconds, times) in [(1, 0), (2, 1), (4, 0)] {
        tried.holds(times, true);
        tried.backs_off(seconds);
        tried.until(ChildState::Running);
    }
    tried.ends();
    let entries = tried.watched.children.entries.take().unwrap();
    let last = journal::Stopped::of(journal::Cause::Asked, &[], None);
    entries.stop(last).unwrap();
    let store = rusqlite::Connection::open(folder.store()).unwrap();
    let bodies = "SELECT body FROM base_journal WHERE kind = 'node.part.changed' ORDER BY sequence";
    let mut bodies = store.prepare(bodies).unwrap();
    let bodies = bodies.query_map([], |row| row.get::<_, String>(0)).unwrap();
    let told = bodies.map(|body| {
        let body: Json = serde_json::from_str(&body.unwrap()).unwrap();
        let of = |field: &str| body[field].as_str().unwrap().to_owned();
        let states = ["before", "after", "cause"].map(of).join(" ");
        format!("{states} {}", body["held_back"])
    });
    let told: Vec<_> = told.collect();
    // The two that follow each end, the start and that it is up, are held back.
    let expected = [
        "running backing_off ended_unasked 0",
        "backing_off backing_off held_the_store 2",
        "backing_off backing_off ended_unasked 2",
        "backing_off parked too_many_failures 2",
    ];
    assert_eq!(told, expected);
}
