//! Parts that a test makes fail, and what a supervisor that runs sees of them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use kelva_base::clock::Clock;
use kelva_bench_device::Point as Simulated;
use tokio::runtime::Builder;
use tokio::select;
use tokio::time::sleep;

use super::*;
use crate::node::StepEnd;
use crate::node::tests::building::{ON, left};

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
fn wait_until(what: &str, is_so: impl Fn() -> bool) {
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
    let supervisor = Supervisor::start(Clock::system()).unwrap();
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

/// Makes `parts` of a node that holds the fan hang at the same time. The path of the commands has to ask the driver
/// again and again for that.
async fn hang_and_run_again(parts: &[Part], fault: Fault) {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let mut node = node.node;
    let children = Arc::clone(&node.parts.supervisor.children);
    for child in &mut lock(&children).list {
        // A little more than what a part that has nothing to do waits between two marks.
        child.spec.stall_limit = 4 * SECOND;
    }
    let put_in = |part: &Part| node.parts.supervisor.put_in(*part, fault);
    let faults: Vec<_> = parts.iter().map(put_in).collect();
    let are_stalled = || are(&children, parts, ChildState::Stalled);
    if fault == Fault::Block {
        wait_until("it is stalled", || {
            // The task that does this may wait as well.
            building.clock.advance(SECOND / 1000);
            are_stalled()
        });
    } else {
        until("they are stalled", are_stalled).await;
    }
    assert!(faults.iter().all(Injected::is_taken), "{faults:?}");
    drop(faults);
    select! {
        biased;
        why = node.until_it_is_to_stop() => panic!("{why:?}, and every part is there"),
        () = until("they run again", || are(&children, parts, ChildState::Running)) => {}
    }

    let stopped = node.stop().await;
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
    assert_eq!(building.slot(FAN).await, None);
    let changes = changes(&building);
    for part in parts {
        let mut of_it = changes.iter().filter(|it| it["part"] == part.code());
        let first = of_it.next().unwrap();
        assert_eq!([&first["before"], &first["after"]], ["running", "stalled"]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_goes_on_when_its_parts_stall_and_they_run_again() {
    hang_and_run_again(&WITH_A_HEARTBEAT, Fault::Stall).await;
}

/// Each part has a node of its own, because one that blocks can make the tasks of the other parts wait.
#[test]
fn a_node_goes_on_when_a_part_blocks_its_thread_and_it_runs_again() {
    thread::scope(|scope| {
        for part in WITH_A_HEARTBEAT {
            let mut runtime = Builder::new_multi_thread();
            let runtime = runtime.worker_threads(2).enable_all().build().unwrap();
            scope.spawn(move || runtime.block_on(hang_and_run_again(&[part], Fault::Block)));
        }
    });
}

/// The other parts stop in order. Only the path of the commands releases anything, so it leaves the claim when it hangs.
#[tokio::test(start_paused = true)]
async fn a_stop_gives_up_a_part_that_hangs_and_the_next_start_releases_what_it_left() {
    for (part, is_given_up, claims) in [
        (Part::Api, true, 0),
        (Part::Commands, false, 1),
        (Part::Driver, false, 0),
        (Part::Collection, true, 0),
    ] {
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
}
