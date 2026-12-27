//! The order in which the parts start and stop.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};

use bacnet_types::enums::{ErrorClass, ErrorCode, PropertyIdentifier};
use kelva_bench_device::{Instead, Point as Simulated};
use kelva_drivers::contract::{DeviceState, NetworkHealth};
use kelva_faults::recorder::{Now, Unknown};
use serde_json::Value as Json;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

use super::building::{Building, Log, ON, SECOND, left, on_each_line, until};
use super::counting::ask;
use super::recording::changes;
use super::telling::answered;
use crate::node::snapshots::tests::{after_a_stop, rows};
use crate::node::{ClaimsNotKnown, Part, StartFailed, StepEnd};

/// The order of a stop.
pub const STOP: [Part; 10] = [
    Part::Api,
    Part::Scan,
    Part::StateWriter,
    Part::Recorder,
    Part::Commands,
    Part::Driver,
    Part::Collection,
    Part::Loader,
    Part::Journal,
    Part::Store,
];

#[tokio::test(start_paused = true)]
async fn every_part_is_started_in_order_and_stopped_in_the_reverse_order() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let expected = [
        "store",
        "loader",
        "driver",
        "collection",
        "command authority",
        "event recorder",
        "state writer",
        "scan thread",
        "API",
    ];
    let changed = |part, before, after, cause| {
        format!(
            "INFO a part has changed part={part} before={before} after={after} cause=\"{cause}\""
        )
    };
    let expected = expected.map(|part| changed(part, "starting", "running", "started"));
    assert_eq!(log.with("cause=\"started\""), expected);

    let stopped = node.node.stop().await;
    let expected = STOP.map(|part| (part, StepEnd::InOrder));
    assert_eq!(stopped.steps, expected);
    assert!(stopped.is_in_order());
    let expected = STOP.map(|part| format!("INFO stopped part={part}"));
    assert_eq!(log.with(" stopped "), expected);
    let parts = STOP.iter().filter(|part| **part != Part::Journal);
    let expected: Vec<_> = parts
        .map(|part| changed(part.name(), "running", "stopping", "node_stops"))
        .collect();
    assert_eq!(log.with("cause=\"node_stops\""), expected);
    // An ordinary start and stop are in the log only.
    assert_eq!(changes(&building), Vec::<Json>::new());

    // Nobody listens, nothing is sent any more, and the log of the store was emptied into its file, which only the
    // last one to close it does.
    assert!(!node.api.is_open().await);
    let sent = building.link.sent_by_node().len();
    sleep(60 * SECOND).await;
    assert_eq!(building.link.sent_by_node().len(), sent);
    let wal = building.store().with_file_name("node.db-wal");
    assert!(building.store().exists() && !wal.exists());
}

/// A close that hangs is only told when it is inside the step that has a limit.
#[tokio::test(start_paused = true)]
async fn the_store_is_closed_for_good_when_its_step_is_over() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    // Only the last one to close the store removes its log.
    let log_of_the_store = building.store().with_file_name("node.db-wal");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sees = Arc::clone(&seen);
    let guard = on_each_line(move |line| {
        for part in ["collection", "store"] {
            if line.contains(&format!(" stopped part={part}")) {
                sees.lock().unwrap().push((part, log_of_the_store.exists()));
            }
        }
    });
    let _ = node.node.stop().await;
    drop(guard);
    assert_eq!(
        *seen.lock().unwrap(),
        [("collection", true), ("store", false)]
    );
}

/// The first frame is an event, whatever it says.
#[tokio::test(start_paused = true)]
async fn what_the_rule_said_last_is_in_the_store_after_a_stop() {
    let (building, node) = Building::with_node().await;
    let no_frame = Now::Unknown(Unknown::NoFrameYet);
    let has_run = || node.node.health().rule.now != no_frame;
    until("the rule has run", has_run).await;
    let stopped = node.node.stop().await;
    assert_eq!(stopped.events, Some(Default::default()));
    drop(stopped);
    let of_the_recorder = "SELECT DISTINCT concat_ws(' ', start, boot, actor_name, \
            actor = (SELECT id FROM base_service WHERE code = 'event_recorder'), recorded_late) \
        FROM base_journal WHERE kind = 'faults.rule.answered'";
    assert_eq!(
        ask(&building, of_the_recorder),
        ["1 first Event recorder 1 0"]
    );
}

/// The points go down when the device falls silent, so the rule gives no answer any more. That is an event, and nobody
/// can store it.
#[tokio::test(start_paused = true)]
async fn events_that_cannot_be_stored_make_the_stop_one_that_is_not_in_order() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    building.take_store_away();
    building.device.stop_answering();
    let waits = || node.node.health().rule.events_waiting > 0;
    until("an event waits", waits).await;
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
        timekeeping: building.system.timekeeping(),
        boot: super::building::boot("first"),
        port,
        connect: move |port, settings, clock, heartbeat| {
            // Some systems refuse at once, and some let whoever comes too early wait.
            let wait = std::time::Duration::from_millis(100);
            let is_open = TcpStream::connect_timeout(&address, wait).is_ok();
            tell.send(is_open).unwrap();
            connect(port, settings, clock, heartbeat)
        },
        services: building.services(),
        exit: building.exits.door(),
        manager: building.manager.clone(),
    };
    let node = crate::node::Node::start(building.configuration(), outside, asked).await;
    assert!(!told.try_recv().unwrap(), "the port is open too early");
    assert!(super::building::Api(address).is_open().await);
    let _ = node.unwrap().stop().await;
    drop(ask);
}

/// Whoever starts the node learns the address from the log, so the line is there before the first answer. The address is
/// the one of the socket: the file has another port. The line is written on the thread of this test, and the API would
/// answer on another one.
#[tokio::test(flavor = "multi_thread")]
async fn the_log_has_the_address_of_the_api_before_the_api_answers_anybody() {
    let building = Building::new().await;
    let answers = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&answers);
    let _log = on_each_line(move |line| {
        let Some((_, address)) = line.trim_end().split_once("the API listens api=") else {
            return;
        };
        let address: SocketAddr = address.parse().unwrap();
        let mut client = TcpStream::connect(address).unwrap();
        let request = format!("GET /api/v0/points HTTP/1.1\r\nHost: {address}\r\n\r\n");
        client.write_all(request.as_bytes()).unwrap();
        client.set_read_timeout(Some(SECOND / 2)).unwrap();
        let early = client.read(&mut [0; 16]).map_err(|error| error.kind());
        seen.lock().unwrap().push((address, client, early));
    });
    let node = building.try_start("first").await.unwrap();
    let seen = std::mem::take(&mut *answers.lock().unwrap());
    let [(address, mut client, early)] = <[_; 1]>::try_from(seen).unwrap();
    assert!(
        matches!(early, Err(ErrorKind::WouldBlock | ErrorKind::TimedOut)),
        "{early:?}"
    );
    assert_eq!(address, node.api.0);
    assert_ne!(address, building.configuration().api());
    // The same request has its answer now.
    client.set_read_timeout(Some(30 * SECOND)).unwrap();
    let mut answer = [0; 8];
    client.read_exact(&mut answer).unwrap();
    assert_eq!(&answer, b"HTTP/1.1");
    drop(client);
    let _ = node.node.stop().await;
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
    let not_opened = Err(ClaimsNotKnown::NotOpened);
    assert_eq!(not_started.stopped.claims, not_opened);
    assert!(!building.store().exists(), "the store was opened");

    // While the driver is started: it ends, and the store is closed.
    let (ask, asked) = watch::channel(false);
    let (connect, teller) = (building.connect(), ask.clone());
    let connect = move |port, settings, clock, heartbeat| {
        teller.send_replace(true);
        connect(port, settings, clock, heartbeat)
    };
    let node = building.start_with("first", connect, ask, asked);
    let not_started = node.await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Asked));
    let expected = [Part::Driver, Part::Loader, Part::Journal, Part::Store];
    let expected = expected.map(|part| (part, StepEnd::InOrder));
    assert_eq!(not_started.stopped.steps, expected);
    assert!(building.link.sent_by_node().is_empty());
}

/// Told to stop when the node has just read its ledger, the start goes on until the command path runs. So the stop goes
/// through the release of the claims.
#[tokio::test(start_paused = true)]
async fn a_stop_during_the_start_releases_the_claims_that_the_ledger_had_from_before() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.crash().await;
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, Some(ON));

    let (ask, asked) = watch::channel(false);
    let teller = ask.clone();
    let _guard = on_each_line(move |line| {
        if line.contains("the ledger has a claim from before this start") {
            teller.send_replace(true);
        }
    });
    let connect = building.connect();
    // In the same run of the boot clock, so that nothing but the stop ends the claim.
    let node = building.start_with("first", connect, ask, asked);
    let not_started = node.await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Asked));
    let steps: Vec<_> = { not_started.stopped.steps.iter() }
        .map(|(part, _)| *part)
        .collect();
    assert_eq!(steps, STOP[4..]);
    assert_eq!(left(&not_started.stopped), []);
    assert!(not_started.stopped.is_in_order());
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, None);
}

/// Told to stop when only the scan thread and the API are missing. The rule has nothing to capture then, and the start after
/// this one could not use what the start before it has stored.
#[tokio::test(start_paused = true)]
async fn a_stop_during_the_start_deletes_the_states_that_no_start_can_use_any_more() {
    let building = after_a_stop().await;
    let (ask, asked) = watch::channel(false);
    let teller = ask.clone();
    let _guard = on_each_line(move |line| {
        if line.contains("part=state writer before=starting after=running") {
            teller.send_replace(true);
        }
    });
    let node = building.start_with("first", building.connect(), ask, asked);
    let not_started = node.await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Asked));
    let expected: Vec<_> = STOP[1..].iter().map(|it| (*it, StepEnd::InOrder)).collect();
    assert_eq!(not_started.stopped.steps, expected);
    assert!(rows(&building).is_empty());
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

/// The driver knows that it is back, and the [copy](kelva_drivers::contract::ReadHalf::health_copy) of its health that it has
/// left last does not. These are more claims than end before the stop asks whether there is any use in waiting.
#[tokio::test(start_paused = true)]
async fn a_stop_waits_for_the_releases_of_a_device_that_came_back_after_the_last_copy_of_the_health()
 {
    let building = Building::with_modes(12).await;
    let mut node = building.start("first").await;
    node.set_modes(12).await;
    let driver = node.node.parts.driver.as_mut().unwrap();
    let read = Arc::clone(&driver.read);
    building.device.stop_answering();
    let is_lost = |health: &NetworkHealth| health.devices[0].state == DeviceState::Offline;
    let copy_says_so = || is_lost(&read.health_copy().health);
    until("the copy says that it is lost", copy_says_so).await;
    let before = read.health_copy().health.clone();
    building.device.resume_answering();
    until("it is back", || !is_lost(&read.health())).await;
    driver.read = answered(read, |health| health, move |_| before.clone());

    building.device.answer_after(SECOND / 5);
    let began = Instant::now();
    let stopped = node.node.stop().await;
    assert!(began.elapsed() > 2 * SECOND, "nobody asked the driver");
    assert_eq!(left(&stopped), []);
    assert!(stopped.is_in_order(), "{stopped:?}");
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
