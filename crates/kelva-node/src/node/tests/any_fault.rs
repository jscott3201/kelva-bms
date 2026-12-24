//! Any parts of a node fail at any time, and somebody asks for a stop at any time.

use std::time::Duration;

use kelva_base::supervision::faults::{Fault, Injected};
use kelva_bench_device::Point as Simulated;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use tokio::runtime::Builder;
use tokio::time::sleep;

use super::building::{Building, ON, Running};
use crate::node::{CoreFault, Part, Why};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// The time between two looks at the node, and between two things that happen to it.
const TICK: Duration = Duration::from_millis(100);

/// The tasks. The threads wait for each other in real time, and the clock of the test goes on much faster.
const TASKS: [Part; 4] = [Part::Commands, Part::Driver, Part::Collection, Part::Api];

/// A part fails in this tick. A thread that hangs would hold up the clock of the test, so one only ends.
fn failure() -> impl Strategy<Value = (u32, Part, Fault)> {
    let tasks = (select(&TASKS), select(vec![Fault::Panic, Fault::Stall]));
    let threads = (
        select(&[Part::Scan, Part::Recorder, Part::Loader, Part::StateWriter]),
        Just(Fault::Panic),
    );
    let what = prop_oneof![2 => tasks, 1 => threads];
    (0..200_u32, what).prop_map(|(at, (part, fault))| (at, part, fault))
}

/// How the process ends, as `run.rs` makes it of what the node says.
#[derive(Debug, PartialEq)]
enum End {
    AtOnce(CoreFault),
    /// After a stop, with 0 or not.
    Stopped {
        is_well: bool,
    },
}

/// Lives through `failures`, with a request for the stop in the tick `asked`. Gives how the process ended, and the
/// faults that the parts have taken.
async fn live(
    building: &Building,
    running: Running,
    failures: &[(u32, Part, Fault)],
    asked: u32,
) -> (End, Vec<(Part, Fault, Injected)>) {
    let Running { mut node, ask, .. } = running;
    node.parts.supervisor.judge_only(&TASKS);
    let looker = node.parts.supervisor.looker();
    let mut put_in = Vec::new();
    let happens = async {
        for tick in 0.. {
            for (at, part, fault) in failures {
                if *at == tick {
                    put_in.push((*part, *fault, looker.put_in(*part, *fault)));
                }
            }
            if tick == asked {
                ask.send_replace(true);
            }
            looker.look_now();
            sleep(TICK).await;
            if building.exits.has_one() {
                break;
            }
        }
    };
    let stops = async {
        let why = node.until_it_is_to_stop().await;
        let stopped = node.stop().await;
        let supervisor = stopped.supervisor.as_ref().unwrap();
        assert!(supervisor.has_stopped(), "it ends a second time");
        End::Stopped {
            is_well: why == Why::Asked && stopped.is_in_order(),
        }
    };
    let end = tokio::select! {
        end = stops => end,
        () = happens => {
            let exits = building.exits.take();
            assert_eq!(exits.len(), 1, "{exits:?}");
            End::AtOnce(exits[0])
        }
    };
    assert!(!building.exits.has_one(), "it ends a second time");
    put_in.retain(|(.., fault)| fault.is_taken());
    (end, put_in)
}

/// One node from its start to its end, and the next one after it.
async fn a_life(failures: Vec<(u32, Part, Fault)>, asked: u32) {
    let (building, running) = Building::with_node().await;
    running.turn_on_the_fan().await;
    let (end, taken) = live(&building, running, &failures, asked).await;
    // The driver opens its link again after the first one, and needs nobody for it. The others are started again.
    let goes_on = [
        Part::Driver,
        Part::Loader,
        Part::StateWriter,
        Part::Recorder,
    ];
    let has_ended = |(part, fault, _): &(Part, Fault, Injected)| {
        *fault == Fault::Panic && !goes_on.contains(part)
    };
    if taken.iter().any(has_ended) {
        assert_ne!(end, End::Stopped { is_well: true });
    }
    if let End::AtOnce(fault) = &end {
        let (CoreFault::Silent(part) | CoreFault::Ended(part)) = fault else {
            panic!("{fault:?}");
        };
        assert!(
            taken.iter().any(|(it, ..)| it == part),
            "{part} did not fail"
        );
        let services = [Part::Api, Part::Recorder, Part::Loader, Part::StateWriter];
        assert!(!services.contains(part), "{part} is a service");
    }
    drop(taken);
    // What the disk is at ends by itself.
    sleep(10 * TICK).await;

    let ledger = building.ledger();
    let is_over = ledger[0].starts_with("over");
    let is_held = building.slot(FAN).await == Some(ON);
    assert!(
        !(is_held && is_over),
        "nobody knows of the value: {ledger:?}"
    );
    if end == (End::Stopped { is_well: true }) {
        assert!(is_over && !is_held, "{ledger:?}");
    }
    let next = building.start("second").await;
    building.until_slot(FAN, None).await;
    assert!(next.node.stop().await.is_in_order());
    assert!(building.ledger()[0].starts_with("over"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn a_process_ends_once_and_never_well_after_a_fault_and_no_value_is_left_that_the_ledger_does_not_have(
        failures in vec(failure(), 0..4),
        asked in 0..250_u32,
    ) {
        let mut runtime = Builder::new_current_thread();
        let runtime = runtime.enable_all().start_paused(true).build().unwrap();
        runtime.block_on(a_life(failures, asked));
    }
}
