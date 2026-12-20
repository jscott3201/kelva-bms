//! The order in which the parts start and stop.

use std::io;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use bacnet_types::enums::{ErrorClass, ErrorCode, PropertyIdentifier};
use kelva_bench_device::{Instead, Point as Simulated};
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

use super::building::{Building, Log, ON, SECOND, left, until};
use crate::node::{Part, StartFailed, StepEnd};

/// The order of a stop.
const STOP: [Part; 7] = [
    Part::Api,
    Part::Scan,
    Part::Recorder,
    Part::Commands,
    Part::Driver,
    Part::Collection,
    Part::Store,
];

#[tokio::test(start_paused = true)]
async fn every_part_is_started_in_order_and_stopped_in_the_reverse_order() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let expected = [
        "store",
        "driver",
        "collection",
        "command authority",
        "event recorder",
        "scan thread",
        "API",
    ];
    let expected = expected.map(|part| format!("INFO started part={part}"));
    assert_eq!(log.with(" started "), expected);

    let stopped = node.node.stop().await;
    let expected = STOP.map(|part| (part, StepEnd::InOrder));
    assert_eq!(stopped.steps, expected);
    assert!(stopped.is_in_order());
    let expected = STOP.map(|part| format!("INFO stopped part={part}"));
    assert_eq!(log.with(" stopped "), expected);

    // Nobody listens, nothing is sent any more, and the log of the store was emptied into its file, which only the
    // last one to close it does.
    assert!(!node.api.is_open().await);
    let sent = building.link.sent_by_node().len();
    sleep(60 * SECOND).await;
    assert_eq!(building.link.sent_by_node().len(), sent);
    let wal = building.store().with_file_name("node.db-wal");
    assert!(building.store().exists() && !wal.exists());
}

/// Whether the store's log was still there when the node said that this was stopped. Only the last one to close the
/// store removes it.
#[derive(Clone)]
struct LogOfTheStore {
    file: PathBuf,
    seen: Arc<Mutex<Vec<(&'static str, bool)>>>,
}

impl io::Write for LogOfTheStore {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let text = String::from_utf8_lossy(line);
        for part in ["collection", "store"] {
            if text.contains(&format!(" stopped part={part}")) {
                self.seen.lock().unwrap().push((part, self.file.exists()));
            }
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A close that hangs is only told when it is inside the step that has a limit.
#[tokio::test(start_paused = true)]
async fn the_store_is_closed_for_good_when_its_step_is_over() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let seen = Arc::default();
    let log = LogOfTheStore {
        file: building.store().with_file_name("node.db-wal"),
        seen: Arc::clone(&seen),
    };
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || log.clone());
    let guard = tracing::subscriber::set_default(subscriber.finish());
    let _ = node.node.stop().await;
    drop(guard);
    assert_eq!(
        *seen.lock().unwrap(),
        [("collection", true), ("store", false)]
    );
}

/// The first frame has no value yet, and it is an event all the same.
#[tokio::test(start_paused = true)]
async fn what_the_rule_said_last_is_in_the_store_after_a_stop() {
    let (building, node) = Building::with_node().await;
    let stopped = node.node.stop().await;
    assert_eq!(stopped.events, Some(Default::default()));
    drop(stopped);
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let count = "SELECT count(*) FROM faults_event";
    let count: i64 = store.query_row(count, [], |row| row.get(0)).unwrap();
    assert!(count > 0, "the recorder has stored no event");
}

/// The points go down when the device falls silent, so the rule gives no answer any more. That is an event, and nobody
/// can store it.
#[tokio::test(start_paused = true)]
async fn events_that_cannot_be_stored_make_the_stop_one_that_is_not_in_order() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    building.take_store_away();
    building.device.stop_answering();
    let rule = node.node.parts.recording.as_ref().unwrap().monitor.clone();
    until("an event waits", || rule.status().events_waiting > 0).await;
    let stopped = node.node.stop().await;
    let unstored = stopped.events.unwrap().unstored;
    assert!(unstored > 0);
    assert!(!stopped.is_in_order());
    let told = format!(
        "ERROR the store does not have every fault event unstored={unstored} frames_lost=0"
    );
    assert_eq!(log.with("fault event"), [told]);
}

/// It connects from inside the start of the driver, which is as early as anything of the node runs.
#[tokio::test(start_paused = true)]
async fn nobody_can_connect_to_the_api_before_everything_behind_it_is_up() {
    let building = Building::new().await;
    let connect = building.connect();
    let (ask, asked) = watch::channel(false);
    let port = crate::node::bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = port.local_addr().unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    let outside = crate::node::Outside {
        clock: building.clock.clock(),
        boot: super::building::boot("first"),
        port,
        connect: move |settings, clock| {
            // Some systems refuse at once, and some let whoever comes too early wait.
            let wait = std::time::Duration::from_millis(100);
            let is_open = TcpStream::connect_timeout(&address, wait).is_ok();
            tell.send(is_open).unwrap();
            connect(settings, clock)
        },
    };
    let node = crate::node::Node::start(building.configuration(), outside, asked).await;
    assert!(!told.try_recv().unwrap(), "the port is open too early");
    assert!(super::building::Api(address).is_open().await);
    let _ = node.unwrap().stop().await;
    drop(ask);
}

/// Told to stop at the latest moment before each part, the start goes no further and stops what is there.
#[tokio::test(start_paused = true)]
async fn a_stop_during_the_start_stops_what_was_started() {
    let building = Building::new().await;
    let (ask, asked) = watch::channel(true);
    let node = building.start_with("first", building.connect(), ask, asked);
    let not_started = node.await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Asked));
    assert_eq!(not_started.stopped.steps, []);
    assert_eq!(not_started.stopped.claims, None);
    assert!(!building.store().exists(), "the store was opened");

    // While the driver is started: it ends, and the store is closed.
    let (ask, asked) = watch::channel(false);
    let (connect, teller) = (building.connect(), ask.clone());
    let connect = move |settings, clock| {
        teller.send_replace(true);
        connect(settings, clock)
    };
    let node = building.start_with("first", connect, ask, asked);
    let not_started = node.await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Asked));
    let expected = [Part::Driver, Part::Store].map(|part| (part, StepEnd::InOrder));
    assert_eq!(not_started.stopped.steps, expected);
    assert!(building.link.sent_by_node().is_empty());
}

/// The driver opens its link while the ledger is opened. From then on the command path takes up what the ledger
/// holds, so a stop right after that has to go through the release of the claims.
#[tokio::test(start_paused = true)]
async fn a_stop_during_the_start_releases_the_claims_that_the_ledger_had_from_before() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.crash().await;
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, Some(ON));

    let (ask, asked) = watch::channel(false);
    let (link, teller) = (building.link.clone(), ask.clone());
    let connect = move |settings, clock| {
        kelva_drivers::bacnet::start_on(settings, clock, move || {
            teller.send_replace(true);
            Ok(link.node_port())
        })
    };
    // In the same run of the boot clock, so that nothing but the stop ends the claim.
    let node = building.start_with("first", connect, ask, asked);
    let not_started = node.await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Asked));
    let steps: Vec<_> = { not_started.stopped.steps.iter() }
        .map(|(part, _)| *part)
        .collect();
    assert_eq!(steps, STOP[3..]);
    assert_eq!(left(&not_started.stopped), []);
    assert!(not_started.stopped.is_in_order());
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, None);
}

/// The driver has counted the device as lost, after three requests without an answer. Each claim gets one try, and
/// then there is no use in waiting for the end of the time that the claims have.
#[tokio::test(start_paused = true)]
async fn a_stop_does_not_wait_long_for_a_device_that_is_lost() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    building.device.stop_answering();
    sleep(60 * SECOND).await;
    let sent = building.link.sent_by_node().len();
    let began = Instant::now();
    let stopped = node.node.stop().await;
    let took = began.elapsed();
    assert!(took < 20 * SECOND, "{took:?}");
    assert!(
        building.link.sent_by_node().len() > sent,
        "nothing was tried"
    );
    assert_eq!(stopped.steps.len(), STOP.len());
    assert_eq!(left(&stopped).len(), 1);
    assert!(!stopped.is_in_order());
}

/// It answers every request, and does not say what its slots hold. So it is not lost, and nothing may be released:
/// the value could be somebody else's. No claim ends, and that ends the releases.
#[tokio::test(start_paused = true)]
async fn the_releases_are_given_up_when_a_device_keeps_its_slots_to_itself() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let (slots, refused) = (PropertyIdentifier::PRIORITY_ARRAY, ErrorClass::PROPERTY);
    let refused = Instead::Error(refused, ErrorCode::READ_ACCESS_DENIED);
    let fan = Simulated::SupplyFanCommand.object();
    building.device.answer_with(fan, slots, refused);
    let began = Instant::now();
    let stopped = node.node.stop().await;
    let took = began.elapsed();
    assert!(20 * SECOND <= took && took < 30 * SECOND, "{took:?}");
    assert_eq!(stopped.steps.len(), STOP.len());
    assert_eq!(left(&stopped).len(), 1);
    assert!(!stopped.is_in_order());
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, Some(ON));
}
