//! The look at the clock between the last frame of the rule and the capture of its state. Each test here has something
//! happen in that very look, which is the only one that a scan thread makes.

use kelva_base::clock::SimulatedClock;

use super::*;
use crate::node::tests::recording::last;

const FAN: Simulated = Simulated::SupplyFanCommand;

/// What the supervisor says at the stop when it cannot look at the clock.
const PASSED_OVER: &str = "WARN a look at the clock hangs or has panicked";

/// The direction of each step that has an entry, and how far it went.
fn steps(building: &Building) -> Vec<String> {
    let steps = "SELECT concat_ws(' ', body ->> 'direction', body ->> 'amount_ms') FROM base_journal \
                 WHERE kind = 'node.clock.stepped' ORDER BY sequence";
    ask(building, steps)
}

/// The time of day goes on by so many seconds, and the boot clock does not.
fn set_by(clock: &SimulatedClock, seconds: i64) {
    let now = clock.clock().now().civil();
    let by = Duration::from_secs(seconds.unsigned_abs());
    clock.set_civil(if seconds < 0 { now - by } else { now + by });
}

/// A building with a claim on the fan, and a node in it whose rule has judged.
async fn with_a_claim() -> (Building, Node) {
    let (building, mut node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    until_the_rule_judges(&building, &mut node).await;
    assert_eq!(building.slot(FAN).await, Some(ON));
    (building, node)
}

/// The supervisor looks at the clock too, and comes too late for this one.
#[tokio::test(start_paused = true)]
async fn time_that_only_the_last_look_finds_missing_costs_the_state_and_a_step_has_one_entry() {
    let steps_of: [(i64, usize, &[&str]); 3] = [
        (10, 0, &["forward 10000"]),
        (1, 1, &[]),
        (-10, 1, &["back 10000"]),
    ];
    for (seconds, stored, told) in steps_of {
        let (building, mut node) = Building::with_node().await;
        until_the_rule_judges(&building, &mut node).await;
        let clock = building.clock.clone();
        let sets_it = move || set_by(&clock, seconds);
        building.system.after_an_answer_to_a_scan_thread(sets_it);
        let log = Log::new();
        assert!(node.node.stop().await.is_in_order());
        assert_eq!(rows(&building).len(), stored, "{seconds}");
        assert_eq!(steps(&building), told);
        assert!(log.with(PASSED_OVER).is_empty());
    }
}

/// The thread hangs until the whole stop is over. Nothing after its step waits for it.
#[tokio::test(start_paused = true)]
async fn a_last_look_that_hangs_costs_the_state_and_holds_up_neither_the_stop_nor_the_supervisor() {
    let (building, node) = with_a_claim().await;
    let (lets_go, held) = channel::<()>();
    let (comes, came) = channel();
    building.system.after_an_answer_to_a_scan_thread(move || {
        comes.send(()).unwrap();
        let _ = held.recv();
    });
    let looker = node.node.parts.supervisor.looker();
    let log = Log::new();
    let mut stop = pin!(node.node.stop());
    while came.try_recv().is_err() {
        select! {
            biased;
            _ = &mut stop => panic!("it did not wait for the scan thread"),
            () = yield_now() => {}
        }
    }
    assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    // A thread that hangs keeps Tokio's clock from going on by itself.
    advance(specs::stop_limit(Part::Scan)).await;
    let passes = async {
        loop {
            // The disk takes real time.
            thread::sleep(SECOND / 100);
            advance(SECOND / 20).await;
        }
    };
    let stopped = select! {
        stopped = stop => stopped,
        () = passes => unreachable!(),
    };
    let not_in_order = { stopped.steps.iter() }.filter(|(_, end)| *end != StepEnd::InOrder);
    let given_up = (Part::Scan, StepEnd::TookTooLong);
    assert_eq!(not_in_order.collect::<Vec<_>>(), [&given_up]);
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
    assert_eq!(last(&building)["given_up"]["scan_thread"], true);
    assert_eq!(rows(&building), [""; 0]);
    assert_eq!(log.with(PASSED_OVER).len(), 1);
    assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    drop(lets_go);
}

/// The supervisor makes no look after that, which could panic as well. What nobody has told is found by the next start.
#[tokio::test(start_paused = true)]
async fn a_last_look_that_panics_costs_the_state_and_the_stop_is_in_order() {
    let (building, node) = with_a_claim().await;
    let clock = building.clock.clone();
    building.system.after_an_answer_to_a_scan_thread(move || {
        set_by(&clock, 10);
        panic!("this look panics");
    });
    let looker = node.node.parts.supervisor.looker();
    let log = Log::new();
    let stopped = node.node.stop().await;
    assert!(stopped.is_in_order(), "{stopped:?}");
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
    assert_eq!(rows(&building), [""; 0]);
    assert_eq!(log.with(PASSED_OVER).len(), 1);
    assert!(looker.look_after(SECOND, &building.clock, &building.exits));
    assert_eq!(steps(&building), [""; 0]);
    drop(stopped);

    let node = building.start("first").await;
    assert_eq!(steps(&building), ["forward 10000"]);
    assert!(node.node.stop().await.is_in_order());
}
