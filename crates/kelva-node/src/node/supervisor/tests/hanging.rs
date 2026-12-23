//! Parts that a test makes fail, and what a supervisor that runs sees of them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use kelva_base::clock::Clock;
use kelva_bench_device::Point as Simulated;
use kelva_faults::recorder::Now;
use kelva_runtime::frame::{Answer, NotEvaluated, NotRunning};
use kelva_runtime::loader::{Loader, LoaderDied};
use tokio::runtime::Builder;
use tokio::select;
use tokio::sync::watch;
use tokio::time::sleep;

use super::*;
use crate::node::journal::Cause as StopCause;
use crate::node::start::start;
use crate::node::tests::building::{ON, left};
use crate::node::{Outside, StepEnd, bind};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// Whether each of these parts is in `state`.
fn are(children: &Mutex<Children>, parts: &[Part], state: ChildState) -> bool {
    let children = lock(children);
    parts
        .iter()
        .all(|part| children.child(*part).state == state)
}

/// Waits without a runtime. While a task blocks its worker, it can be that nobody drives the timers of its runtime,
/// however many workers there are.
pub fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(
            began.elapsed() < 30 * SECOND,
            "not within half a minute: {what}"
        );
        thread::sleep(SECOND / 1000);
    }
}

/// A child of this test, which goes on until it is told to end: a plain thread, or a task in a runtime of its own.
fn child(is_a_task: bool, heartbeat: Heartbeat, ends: Arc<AtomicBool>) -> JoinHandle<()> {
    let goes_on = move || !ends.load(Ordering::Relaxed);
    thread::spawn(move || {
        if is_a_task {
            let runtime = Builder::new_current_thread().enable_time().build();
            return runtime.unwrap().block_on(async {
                while goes_on() {
                    heartbeat.while_idle(sleep(SECOND / 100)).await;
                }
            });
        }
        while goes_on() {
            heartbeat.mark();
            thread::sleep(SECOND / 100);
        }
    })
}

/// Each child of the test has the name of some part. They fail at the same time, so that it takes as long as one.
#[test]
fn a_task_and_a_thread_that_end_or_panic_or_hang_are_seen_and_go_on_when_the_test_lets_go() {
    let runtime = Builder::new_current_thread().build().unwrap();
    let _entered = runtime.enter();
    let supervisor = alone(Clock::system());
    let spec = ChildSpec {
        stall_limit: 2 * SECOND,
        ..specs::API
    };
    let ends = <Arc<AtomicBool>>::default();
    let start = |(at, part)| {
        let heartbeat = supervisor.watch(part, spec);
        let child = child(at % 2 == 0, heartbeat, Arc::clone(&ends));
        supervisor.runs(part);
        (part, child)
    };
    let hang = [Part::Driver, Part::Recorder, Part::Commands, Part::Scan];
    let children: Vec<_> = hang.into_iter().enumerate().map(start).collect();
    let faults = [Fault::Stall, Fault::Stall, Fault::Block, Fault::Block];
    let faults = hang.iter().zip(faults);
    let faults: Vec<_> = faults
        .map(|(part, fault)| supervisor.put_in(*part, fault))
        .collect();
    let panic = [Part::Collection, Part::Store];
    for (part, child) in panic.into_iter().enumerate().map(start) {
        let _panic = supervisor.put_in(part, Fault::Panic);
        wait_until("it panics", || child.is_finished());
        let died = child.join().unwrap_err();
        assert_eq!(died.downcast_ref(), Some(&"a test wanted this panic"));
        assert_eq!(supervisor.ended(part), Some(ChildState::Running));
    }

    wait_until("they are stalled", || {
        are(&supervisor.children, &hang, ChildState::Stalled)
    });
    drop(faults);
    wait_until("they run again", || {
        are(&supervisor.children, &hang, ChildState::Running)
    });
    ends.store(true, Ordering::Relaxed);
    for (part, child) in children {
        child.join().unwrap();
        assert_eq!(supervisor.ended(part), Some(ChildState::Running));
    }
}

/// The parts that the node goes on without.
const SERVICES: [Part; 3] = [Part::Recorder, Part::Loader, Part::Api];

/// Makes `parts` of a node that holds the fan hang at the same time, for as long as the node may leave them alone.
///
/// The test looks at the parts as the supervisor does, so that it need not wait for the real seconds between its looks.
async fn hang_and_run_again(parts: &[Part], fault: Fault) {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let mut node = node.node;
    let children = Arc::clone(&node.parts.supervisor.children);
    let put_in = |part: &Part| node.parts.supervisor.put_in(*part, fault);
    let faults: Vec<_> = parts.iter().map(put_in).collect();
    let are_taken = || faults.iter().all(Injected::is_taken);
    if fault == Fault::Block {
        wait_until("the fault is taken", are_taken);
    } else {
        until("the faults are taken", are_taken).await;
    }

    let look_after = |time: Duration| {
        building.clock.advance(time);
        lock(&children).look(building.clock.clock().now().monotonic());
    };
    // The others get no time to mark between the looks.
    node.parts.supervisor.judge_only(parts);
    // The first one finds the mark from before the fault, unless the supervisor has looked meanwhile.
    for _ in 0..25 {
        look_after(SECOND);
    }
    assert!(are(&children, parts, ChildState::Running));
    for _ in 0..6 {
        look_after(SECOND);
    }
    assert!(are(&children, parts, ChildState::Stalled));
    drop(faults);
    let run_again = until("they run again", || {
        look_after(Duration::ZERO);
        are(&children, parts, ChildState::Running)
    });
    select! {
        biased;
        why = node.until_it_is_to_stop() => panic!("{why:?}, and every part is there"),
        () = run_again => {}
    }

    let stopped = node.stop().await;
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
    assert_eq!(building.slot(FAN).await, None);
    let changes = changes(&building);
    assert_eq!(changes.len(), parts.len(), "{changes:?}");
    for change in changes {
        assert!(parts.iter().any(|part| change["part"] == part.code()));
        assert_eq!(
            [&change["before"], &change["after"]],
            ["running", "stalled"]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_goes_on_when_its_services_stall_and_they_run_again() {
    hang_and_run_again(&SERVICES, Fault::Stall).await;
}

/// Each part has a node of its own, because one that blocks can make the tasks of the other parts wait.
#[test]
fn a_node_goes_on_when_a_service_blocks_its_thread_and_it_runs_again() {
    thread::scope(|scope| {
        for part in SERVICES {
            let mut runtime = Builder::new_multi_thread();
            let runtime = runtime.worker_threads(2).enable_all().build().unwrap();
            scope.spawn(move || runtime.block_on(hang_and_run_again(&[part], Fault::Block)));
        }
    });
}

/// Stops a node that holds the fan while `part` hangs. The other parts stop in order, and `claims` are left. The next
/// start releases them.
async fn stop_while_it_hangs(part: Part, is_given_up: bool, claims: usize) {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let hangs = node.node.parts.supervisor.put_in(part, Fault::Stall);
    until("the part hangs", || hangs.is_taken()).await;
    let stopped = node.node.stop().await;
    let steps = stopped.steps.iter();
    let ends = steps.filter(|(_, end)| *end != StepEnd::InOrder);
    let given_up = is_given_up.then_some((part, StepEnd::TookTooLong));
    assert!(ends.eq(&given_up), "{:?}", stopped.steps);
    assert_eq!(left(&stopped).len(), claims, "{part}");
    assert_eq!(building.slot(FAN).await, (claims > 0).then_some(ON));
    drop((stopped, hangs));

    let next = building.start("second").await;
    building.until_slot(FAN, None).await;
    assert!(next.node.stop().await.is_in_order());
}

/// Only the path of the commands releases anything, so it leaves the claim when it hangs.
#[tokio::test(start_paused = true)]
async fn a_stop_gives_up_a_part_that_hangs_and_the_next_start_releases_what_it_left() {
    for (part, is_given_up, claims) in [
        (Part::Api, true, 0),
        (Part::Commands, false, 1),
        (Part::Driver, false, 0),
        (Part::Collection, true, 0),
    ] {
        stop_while_it_hangs(part, is_given_up, claims).await;
    }
}

/// The time of the stop is real here, because a clock that is paused stands still while the stop waits for a thread. The
/// recorder is the third thread. It is left out, because it would take the fifteen seconds that a stop gives it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_gives_up_a_thread_that_hangs_and_releases_the_claims() {
    for part in [Part::Scan, Part::Loader] {
        stop_while_it_hangs(part, true, 0).await;
    }
}

/// Starts every part of a node, and puts `fault` into the loader before the rule orders its engine: the driver is started
/// between the two. The loader has taken it.
async fn start_with_the_loader_at(building: &Building, fault: Fault) -> (Parts, Injected) {
    let supervisor = alone(building.clock.clock());
    let children = Arc::clone(&supervisor.children);
    let (connect, (tell, told)) = (building.connect(), mpsc::channel());
    let outside = Outside {
        clock: building.clock.clock(),
        boot: boot("first"),
        port: bind("127.0.0.1:0".parse().unwrap()).unwrap(),
        connect: move |settings, clock, heartbeat| {
            let fault = lock(&children).put_in(Part::Loader, fault);
            wait_until("the loader takes the fault", || fault.is_taken());
            tell.send(fault).unwrap();
            connect(settings, clock, heartbeat)
        },
        exit: building.exits.door(),
    };
    let mut parts = Parts::under(supervisor);
    let (_ask, asked) = watch::channel(false);
    let configuration = building.configuration();
    let started = start(&configuration, outside, &asked, &mut parts).await;
    drop(started.unwrap());
    (parts, told.try_recv().unwrap())
}

/// Whether the rule says that it is loading. `None` before its first frame.
fn is_loading(parts: &Parts) -> Option<bool> {
    let loading = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Loading));
    let recorded = parts.recording.as_ref().unwrap();
    match recorded.recording.monitor().status().now {
        Now::Says { answer, .. } => Some(answer == loading),
        Now::Unknown(_) => None,
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_whose_loader_is_held_up_starts_and_the_rule_is_loading_until_it_goes_on() {
    let building = Building::new().await;
    let (parts, hangs) = start_with_the_loader_at(&building, Fault::Block).await;
    until("the rule has run", || is_loading(&parts).is_some()).await;
    assert_eq!(is_loading(&parts), Some(true));
    drop(hangs);
    until("it has its engine", || is_loading(&parts) == Some(false)).await;
    assert!(parts.stop(StopCause::Asked).await.is_in_order());
}

/// The orders are the node's and not the loader's.
#[tokio::test(start_paused = true)]
async fn an_engine_that_is_ordered_when_the_loader_has_died_is_made_by_the_next_one() {
    let building = Building::new().await;
    let (mut parts, _) = start_with_the_loader_at(&building, Fault::Panic).await;
    let died = parts.loader.take().unwrap();
    wait_until("the loader is gone", || died.has_ended());
    until("the rule has run", || is_loading(&parts).is_some()).await;
    assert_eq!(is_loading(&parts), Some(true));
    assert_eq!(died.stop(), Err(LoaderDied));

    let next = Loader::start(&parts.engines, Heartbeat::default());
    parts.loader = Some(next.unwrap());
    until("it has its engine", || is_loading(&parts) == Some(false)).await;
    assert!(parts.stop(StopCause::Asked).await.is_in_order());
}
