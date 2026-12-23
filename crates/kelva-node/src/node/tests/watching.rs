//! What makes a node stop that runs.

use std::num::NonZeroUsize;
use std::time::Duration;

use kelva_base::supervision::Heartbeat;
use kelva_base::supervision::faults::Fault;
use kelva_bench_device::Point as Simulated;
use kelva_faults::recorder::{Now, Recorder, Unknown};
use kelva_points::table::Intake;
use kelva_runtime::frame::Frame;
use kelva_runtime::instance::Instance;
use kelva_runtime::loader::{Loader, OrderBook};
use kelva_runtime::scan::ScanPool;
use kelva_runtime::sink::{FrameSink, frame_queue};
use serde_json::json;
use tokio::time::timeout;

use super::building::{Building, Log, ON, Running, SECOND, left, until};
use super::recording::{changes, last};
use crate::node::parts::{Parts, Recorded};
use crate::node::{Ended, Part, StepEnd, Stopped, Why};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// How long a part that is gone may stay unnoticed.
const SOON: Duration = Duration::from_secs(3);

#[tokio::test(start_paused = true)]
async fn a_node_runs_until_somebody_asks_it_to_stop() {
    let (_building, mut node) = Building::with_node().await;
    let running = timeout(600 * SECOND, node.node.until_it_is_to_stop()).await;
    assert!(running.is_err(), "{running:?}, and nobody asked");
    node.ask.send_replace(true);
    let why = timeout(SECOND, node.node.until_it_is_to_stop()).await;
    assert_eq!(why, Ok(Why::Asked));
    assert!(node.node.stop().await.is_in_order());
}

/// Nobody could stop it any more, and a node that cannot be stopped would keep its claims.
#[tokio::test(start_paused = true)]
async fn a_node_is_to_stop_when_whoever_could_ask_for_it_is_gone() {
    let (_building, mut node) = Building::with_node().await;
    drop(node.ask);
    let why = timeout(SECOND, node.node.until_it_is_to_stop()).await;
    assert_eq!(why, Ok(Why::Asked));
    let _ = node.node.stop().await;
}

/// How a part ends that nobody asked to: by itself, or by a panic.
const WAYS: [Option<Fault>; 2] = [None, Some(Fault::Panic)];

/// Ends `part` by itself. No mark can do that, so each part has its own means.
fn end(part: Part, building: &Building, parts: &mut Parts) {
    match part {
        Part::Api => parts.api.as_ref().unwrap().task.cut_off(),
        Part::Commands => {
            let path = &parts.authority.as_ref().unwrap().path;
            path.as_ref().unwrap().cut_off();
        }
        Part::Collection => parts.collection.as_ref().unwrap().cut_off(),
        Part::Driver => end_the_driver(building, parts),
        Part::Scan => end_the_scan_thread(building, parts),
        Part::Recorder => end_the_recorder(building, parts),
        Part::Loader => {
            // One ends when another begins on the same orders.
            let book = OrderBook::default();
            parts.loader = Some(Loader::start(&book, Heartbeat::default()).unwrap());
            book.work_off();
        }
        Part::Journal | Part::Store => panic!("the {part} is there until the node stops"),
    }
}

/// Whether nothing of `part` runs any more. A task needs no look, because its end wakes the node.
fn is_gone(part: Part, parts: &Parts) -> bool {
    match part {
        Part::Scan => parts.scan.as_ref().unwrap().has_ended(),
        Part::Loader => parts.loader.as_ref().unwrap().has_ended(),
        Part::Recorder => {
            let monitor = &parts.recording.as_ref().unwrap().monitor;
            monitor.status().now == Now::Unknown(Unknown::Ended)
        }
        _ => true,
    }
}

/// Takes `part` away from a node that holds the fan, and stops the node when it notices. Gives the building and how
/// the stop went.
async fn lose(part: Part, way: Option<Fault>) -> (Building, Stopped) {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let Running { mut node, api, ask } = node;
    if let Some(fault) = way {
        // The driver opens its link again after the first panic, and the second one comes while it waits for that.
        for _ in 0..if part == Part::Driver { 2 } else { 1 } {
            let fault = node.parts.supervisor.put_in(part, fault);
            until("the part takes the fault", || fault.is_taken()).await;
        }
    } else {
        end(part, &building, &mut node.parts);
    }
    // A thread ends in real time, and the seconds in which the node is to notice that are not real.
    until("the part is gone", || is_gone(part, &node.parts)).await;

    let why = timeout(SOON, node.until_it_is_to_stop()).await;
    let Ok(Why::Ended(ended)) = why else {
        panic!("{why:?}, and the {part} is gone");
    };
    assert_eq!(ended.part, part);
    let Ended { cause, .. } = ended;
    // The driver says only that it ended, and a thread that it is gone.
    let is_a_task = matches!(part, Part::Api | Part::Commands | Part::Collection);
    let is_quoted = cause.contains("a test wanted this panic");
    assert_eq!(is_quoted, is_a_task && way.is_some(), "{cause}");
    let told = log.with("ended without being asked");
    assert_eq!(told.len(), 1, "{told:?}");
    let words = format!("part={part} before=running cause={cause:?}");
    assert!(
        told[0].starts_with("ERROR") && told[0].contains(&words),
        "{told:?}"
    );

    let stopped = node.stop().await;
    assert!(!stopped.is_in_order());
    // Every part is there, and the one that is gone is the only one that did not end as it was asked to.
    let steps = stopped.steps.iter();
    let died: Vec<_> = steps.filter(|(_, end)| *end != StepEnd::InOrder).collect();
    assert_eq!(died, [&(part, StepEnd::Died(cause.clone()))]);
    assert_eq!(stopped.steps.len(), 9);
    // The journal has the part, and not what it says of its end.
    let last = last(&building);
    assert_eq!(
        (&last["cause"], &last["part"]),
        (&"part_ended".into(), &part.code().into())
    );
    let changed = json!({
        "part": part.code(),
        "before": "running",
        "after": "stopping",
        "cause": "ended_unasked",
        "held_back": 0,
        "not_stored_before": 0,
    });
    assert_eq!(changes(&building), [changed]);
    let mut given_up = last["given_up"].as_object().unwrap().values();
    assert!(given_up.all(|is_so| *is_so == false), "{last}");
    assert!(!api.is_open().await);
    drop(ask);
    (building, stopped)
}

/// Nothing that the releases need is gone.
#[tokio::test(start_paused = true)]
async fn a_node_that_loses_neither_its_driver_nor_its_command_path_stops_and_releases_its_claims() {
    for part in [
        Part::Api,
        Part::Collection,
        Part::Scan,
        Part::Recorder,
        Part::Loader,
    ] {
        for way in WAYS {
            let (building, stopped) = lose(part, way).await;
            assert_eq!(left(&stopped), [], "{part}");
            assert_eq!(building.slot(FAN).await, None, "{part}");
        }
    }
}

/// Only the command path releases anything, so the claim is left and the next start finds it in the ledger.
#[tokio::test(start_paused = true)]
async fn a_node_whose_command_path_is_gone_stops_and_lists_its_claims() {
    for way in WAYS {
        let (building, stopped) = lose(Part::Commands, way).await;
        assert_eq!(left(&stopped).len(), 1);
        assert_eq!(building.slot(FAN).await, Some(ON));
        drop(stopped);

        let node = building.start("second").await;
        building.until_slot(FAN, None).await;
        assert!(node.node.stop().await.is_in_order());
    }
}

/// The task of another driver takes the place, because a driver's own one is cut off when it is dropped.
fn end_the_driver(building: &Building, parts: &mut Parts) {
    let settings = building.configuration().network().clone();
    let other = building.connect()(settings, building.clock.clock(), Heartbeat::default()).unwrap();
    parts.driver.as_mut().unwrap().task = other.task;
}

/// Somebody asked for the stop before anybody saw that the driver was gone. The stop finds that out by itself.
#[tokio::test(start_paused = true)]
async fn a_driver_that_had_ended_is_told_as_that_by_a_stop_that_was_asked_for() {
    let (building, mut node) = Building::with_node().await;
    end_the_driver(&building, &mut node.node.parts);
    let stopped = node.node.stop().await;
    let ended = (Part::Driver, StepEnd::Died("it ended by itself".to_owned()));
    let steps = stopped.steps.iter();
    let not_in_order: Vec<_> = steps.filter(|(_, end)| *end != StepEnd::InOrder).collect();
    assert_eq!(not_in_order, [&ended]);
    assert!(!stopped.is_in_order());
    let changes = changes(&building);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0]["part"], "driver");
    // The stop had begun with this part when it was found.
    assert_eq!(changes[0]["before"], "running");
}

/// Nothing reaches the device any more. The end of the claim is recorded, and the next start releases it.
#[tokio::test(start_paused = true)]
async fn a_node_whose_driver_is_gone_stops_and_records_its_claims() {
    for way in WAYS {
        let (building, stopped) = lose(Part::Driver, way).await;
        assert_eq!(building.slot(FAN).await, Some(ON));
        let recorded: Vec<_> = left(&stopped).iter().map(|it| it.is_recorded).collect();
        assert_eq!(recorded, [true]);
        drop(stopped);
        assert_eq!(building.ledger(), ["ending released kelva-node -"]);

        let node = building.start("first").await;
        building.until_slot(FAN, None).await;
        assert!(node.node.stop().await.is_in_order());
    }
}

/// A frame that comes here ends its thread.
struct Broken;

impl FrameSink for Broken {
    fn deliver(&mut self, _: Frame) {
        panic!("nothing can take a frame");
    }
}

fn end_the_scan_thread(building: &Building, parts: &mut Parts) {
    let configuration = building.configuration();
    let points = configuration.points().iter().map(|it| it.point.clone());
    let clock = building.clock.clock();
    let table = Intake::new(points, clock.clone(), 1).unwrap();
    let latest = table.latest_values();
    let bound = { configuration.rule() }
        .bind(configuration.inputs().iter().cloned(), &latest)
        .unwrap();
    let equipment = configuration.equipment();
    let instance = Instance::start(bound, equipment, clock.now(), &OrderBook::default());
    let mut dying =
        ScanPool::start(NonZeroUsize::MIN, &latest, &clock, Heartbeat::default).unwrap();
    dying.add(equipment, instance, Broken).unwrap();
    // The old one is stopped, and the recorder sees that nobody sends any frames.
    let old = parts.scan.replace(dying).unwrap();
    old.stop().unwrap();
}

fn end_the_recorder(building: &Building, parts: &mut Parts) {
    let configuration = building.configuration();
    let store = parts.store.as_ref().unwrap();
    let other = Recorder::open(store, configuration.rule(), configuration.equipment());
    let (queue, frames) = frame_queue(NonZeroUsize::MIN);
    let other = other
        .unwrap()
        .start(frames, building.clock.clock(), Heartbeat::default());
    let Recorded { recording, monitor } = parts.recording.take().unwrap();
    let _ = recording.stop().unwrap();
    parts.recording = Some(Recorded {
        recording: other.unwrap(),
        monitor,
    });
    drop(queue);
}
