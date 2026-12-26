//! Parts that a test makes fail, and what a supervisor that runs sees of them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use kelva_base::clock::Clock;
use kelva_base::supervision::RunsOn;
use kelva_bench_device::Point as Simulated;
use kelva_faults::recorder::Now;
use kelva_runtime::frame::{Answer, NotEvaluated, NotRunning};
use tokio::runtime::Builder;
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
    // Nobody drives the runtime of the supervisor here, and no child needs it.
    let spec = ChildSpec {
        stall_limit: 2 * SECOND,
        runs_on: RunsOn::Threads,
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
    for part in [Part::Scan, Part::Loader, Part::StateWriter] {
        stop_while_it_hangs(part, true, 0).await;
    }
}

/// Starts every part of a node, and puts `fault` into the loader before the rule orders its engine: the driver is started
/// between the two. The loader has taken it. Nobody has asked for a stop yet.
pub async fn start_with_the_loader_at(
    building: &Building,
    fault: Fault,
) -> (Parts, Injected, watch::Sender<bool>) {
    let (ask, asked) = watch::channel(false);
    let (clock, exit) = (building.clock.clock(), building.exits.door());
    let (core, services) = (CoreRuntime::of_this_task(), building.services());
    let manager = building.manager.clone();
    let supervisor = Supervisor::start(clock, &core, &services, asked.clone(), exit, manager);
    let supervisor = supervisor.unwrap();
    let children = Arc::clone(&supervisor.children);
    let (connect, (tell, told)) = (building.connect(), mpsc::channel());
    let outside = Outside {
        clock: building.clock.clock(),
        timekeeping: building.system.timekeeping(),
        boot: boot("first"),
        port: bind("127.0.0.1:0".parse().unwrap()).unwrap(),
        connect: move |port, settings, clock, heartbeat| {
            let fault = lock(&children).put_in(Part::Loader, fault);
            wait_until("the loader takes the fault", || fault.is_taken());
            tell.send(fault).unwrap();
            connect(port, settings, clock, heartbeat)
        },
        services,
        exit: building.exits.door(),
        manager: building.manager.clone(),
    };
    let mut parts = Parts::under(supervisor);
    let configuration = building.configuration();
    let started = start(configuration, outside, &core, &asked, &mut parts).await;
    drop(started.unwrap());
    (parts, told.try_recv().unwrap(), ask)
}

/// Whether the rule says that it is loading. `None` before its first frame.
pub fn is_loading(parts: &Parts) -> Option<bool> {
    let loading = Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Loading));
    match parts.fault_events.as_ref().unwrap().monitor().status().now {
        Now::Says { answer, .. } => Some(answer == loading),
        Now::Unknown(_) => None,
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_whose_loader_is_held_up_starts_and_the_rule_is_loading_until_it_goes_on() {
    let building = Building::new().await;
    let (parts, hangs, _ask) = start_with_the_loader_at(&building, Fault::Block).await;
    until("the rule has run", || is_loading(&parts).is_some()).await;
    assert_eq!(is_loading(&parts), Some(true));
    drop(hangs);
    until("it has its engine", || is_loading(&parts) == Some(false)).await;
    assert!(parts.stop(StopCause::Asked).await.is_in_order());
}
