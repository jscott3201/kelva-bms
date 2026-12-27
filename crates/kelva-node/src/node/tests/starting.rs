//! What keeps a node from starting, what does not, and what its parts are started with.

use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{fs, thread};

use super::building::{Building, ON, SECOND, fan, on_each_line, setpoint, tables, until};
use super::counting::{after, ask};
use super::publishing::stored;
use super::site_store::SiteStore;
use crate::configuration::{NoChange, Wanted};
use crate::head::NoHead;
use crate::node::{ClaimsNotKnown, NotLocked, Part, StartFailed, StepEnd};
use kelva_base::store::StoreError;
use kelva_bench_device::Point as Simulated;
use kelva_drivers::bacnet::NetworkSettings;
use kelva_faults::store::StoreError as EventsError;
use kelva_model::section::Section;
use kelva_points::command::{LedgerError, StartRefused};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::sleep;

/// No file that was checked has such a site. Without its rows the rule would start fresh each time, and nobody would know.
#[tokio::test(start_paused = true)]
async fn a_site_with_a_point_that_has_no_row_refuses_the_start_before_it_is_counted() {
    let building = Building::new().await;
    let configuration = building.configuration().with_a_point_without_a_row();
    let (ask, asked) = watch::channel(false);
    let connect = building.connect();
    let started = building.start_from(configuration, "first", connect, ask, asked);
    let not_started = started.await.err().unwrap();
    let why = &not_started.why;
    assert!(
        matches!(why, StartFailed::Head(why) if matches!(**why, NoHead::NotWanted { .. })),
        "{why:?}"
    );
    let words = format!(
        "This is wrong:\npoint \"{}\": a row cannot say all that the site has here",
        fan()
    );
    let says = not_started.to_string();
    assert!(says.contains(&words), "{says}");
    let stopped = &not_started.stopped.steps;
    assert_eq!(*stopped, [(Part::Store, StepEnd::InOrder)]);
    assert_eq!(stored(&building), ["0"; 4]);
    assert!(building.link.sent_by_node().is_empty());
}

/// Nobody can say then what the file changes, and that hides nothing of what is wrong in the head.
#[tokio::test(start_paused = true)]
async fn a_site_with_a_point_that_has_no_row_is_refused_with_all_that_is_wrong_in_the_head() {
    let building = Building::new().await;
    let configuration = building.configuration().with_a_point_without_a_row();
    let mut store = SiteStore::at(&building.folder.store());
    let settings = json!({ "setting": {
        "site.name": { "value": "North wing" },
        "site.time_zone": { "value": "America/Nowhere" },
    } });
    store.put(&[(Section::Settings, settings)]);
    let refused = Wanted::of(&configuration, store.head(&Section::ALL), None).unwrap_err();
    assert!(matches!(refused.change, Some(NoChange::Row(_))));
    let says = refused.to_string();
    let lines: Vec<_> = says.lines().collect();
    let [point, name, zone, "3 findings"] = lines[..] else {
        panic!("{says}");
    };
    assert!(
        point.starts_with(&format!("point \"{}\": ", fan())),
        "{point}"
    );
    assert!(name.starts_with("setting \"site.name\": "), "{name}");
    let of_the_zone = zone.starts_with("setting \"site.time_zone\", value: ");
    assert!(of_the_zone && zone.contains("America/Nowhere"), "{zone}");
}

#[tokio::test(start_paused = true)]
async fn the_driver_is_started_on_the_port_and_with_the_network_of_the_file() {
    let building = Building::new().await;
    let connects = building.connect();
    let (tell, told) = channel();
    let connect = move |port, settings: NetworkSettings, clock, heartbeat| {
        tell.send((port, settings.clone())).unwrap();
        connects(port, settings, clock, heartbeat)
    };
    let (ask, asked) = watch::channel(false);
    let node = building.start_with("first", connect, ask, asked).await;
    assert!(node.unwrap().node.stop().await.is_in_order());
    let (port, network) = told.try_recv().unwrap();
    let configuration = building.configuration();
    let site = configuration.site();
    assert_eq!((port, &network), (site.port(), site.network()));
}

/// The device would take the value: the setpoint is on the list in the file of every other test.
#[tokio::test(start_paused = true)]
async fn a_point_of_the_site_that_is_not_on_the_allow_list_is_not_commanded() {
    let mut building = Building::new().await;
    building.edits = vec![(format!(", \"{}\"]", setpoint()), "]".to_owned())];
    let node = building.start("first").await;
    let value =
        json!({"kind": "number", "number": 21.0, "unit": {"code": "DEG_C", "scale": "absolute"}});
    let (status, answer) = node.api.command(setpoint(), value).await;
    assert_eq!(
        (status, &answer["code"]),
        (403, &json!("point_not_allowed"))
    );
    assert_eq!(
        building.slot(Simulated::SupplyAirTemperatureSetpoint).await,
        None
    );
    node.turn_on_the_fan().await;
    assert!(node.node.stop().await.is_in_order());
}

/// The driver is there by then, because the ledger is opened with its write half. Nothing may have been sent.
///
/// The node looks at every table first, so this one is altered after that.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_to_the_device_when_the_ledger_does_not_open() {
    let building = Building::new().await;
    let (_, node) = (&building, building.start("first").await);
    let _ = node.node.stop().await;
    let path = building.store();
    let spoiling = on_each_line(move |line| {
        if line.contains("part=store before=starting after=running") {
            let store = rusqlite::Connection::open(&path).unwrap();
            let spoil = "ALTER TABLE points_claim ADD COLUMN colour TEXT";
            store.execute_batch(spoil).unwrap();
        }
    });
    let sent = building.link.sent_by_node().len();

    let not_started = building.try_start("first").await.err().unwrap();
    drop(spoiling);
    let StartFailed::Commands(StartRefused::Ledger(LedgerError::Store(why))) = &not_started.why
    else {
        panic!("{:?}", not_started.why);
    };
    assert_eq!(*why, StoreError::OtherShape("points_claim"));
    sleep(60 * SECOND).await;
    assert_eq!(building.link.sent_by_node().len(), sent);
    assert!(not_started.stopped.parts_are_in_order());
    let not_opened = Err(ClaimsNotKnown::NotOpened);
    assert_eq!(not_started.stopped.claims, not_opened);
}

/// Another program holds the store from when it is open until the recorder has given up its first try.
#[tokio::test(start_paused = true)]
async fn a_node_starts_while_the_store_is_held_at_the_recorder_and_stores_its_events_when_it_is_free()
 {
    let building = Building::new().await;
    let other = Mutex::new(rusqlite::Connection::open(building.store()).unwrap());
    let lines = Arc::new(Mutex::new(Vec::new()));
    let all = Arc::clone(&lines);
    let held = on_each_line(move |line| {
        let does = if line.contains("part=store before=starting after=running") {
            "BEGIN IMMEDIATE"
        } else if line.contains("the fault events wait") {
            "ROLLBACK"
        } else {
            ""
        };
        other.lock().unwrap().execute_batch(does).unwrap();
        all.lock().unwrap().push(line.to_owned());
    });
    let mut node = building.start("first").await;
    let stored = "SELECT CAST(count(*) AS TEXT) FROM base_journal \
                  WHERE kind = 'faults.rule.answered' AND body ->> 'session' = 1";
    until("an event is stored", || ask(&building, stored) != ["0"]).await;
    node.run_for(3).await;
    drop(held);
    let with = |words: &str| {
        let lines = lines.lock().unwrap();
        lines.iter().filter(|line| line.contains(words)).count()
    };
    assert_eq!(with("the fault events wait"), 1);
    assert_eq!(
        with("a program outside of the node held the store for long"),
        1
    );
    assert!(node.node.stop().await.is_in_order());
}

/// Its generation cannot be raised any more, which waiting does not help.
#[tokio::test(start_paused = true)]
async fn a_node_whose_recorder_gets_no_generation_for_another_reason_does_not_start() {
    let highest = format!("UPDATE base_writer SET generation = {}", i64::MAX);
    let building = after(&highest).await;
    let sent = building.link.sent_by_node().len();
    let not_started = building.try_start("first").await.err().unwrap();
    let why = &not_started.why;
    let is_named = matches!(
        why,
        StartFailed::Events(Part::Recorder, EventsError::Sqlite(_))
    );
    assert!(is_named, "{why:?}");
    assert!(not_started.stopped.parts_are_in_order());
    assert_eq!(building.link.sent_by_node().len(), sent);
}

#[tokio::test(start_paused = true)]
async fn a_store_of_another_program_is_refused_and_left_as_it_is() {
    let building = Building::new().await;
    let other = rusqlite::Connection::open(building.store()).unwrap();
    other
        .execute_batch("CREATE TABLE recipe (name TEXT)")
        .unwrap();
    drop(other);
    let before = fs::read(building.store()).unwrap();

    let not_started = building.try_start("first").await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Store(_)));
    let words = not_started.to_string();
    assert!(words.contains("another program"), "{words}");
    assert_eq!(fs::read(building.store()).unwrap(), before);
    assert!(building.link.sent_by_node().is_empty());
}

/// The second one would take the claims of the first for its own, and release them at its stop.
#[tokio::test(start_paused = true)]
async fn a_second_node_on_the_same_store_does_not_start_and_changes_nothing() {
    let (building, first) = Building::with_node().await;
    first.turn_on_the_fan().await;
    let not_started = building.try_start("second").await.err().unwrap();
    let StartFailed::Lock(NotLocked::InUse(_)) = not_started.why else {
        panic!("{:?}", not_started.why);
    };
    assert!(
        not_started
            .to_string()
            .contains("another node has the store open")
    );
    assert_eq!(not_started.stopped.steps, []);
    sleep(60 * SECOND).await;
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, Some(ON));

    // The lock is held until nothing of the first one can run any more.
    let stopped = first.node.stop().await;
    let not_started = building.try_start("second").await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Lock(_)));
    drop(stopped);
    let _ = building.start("second").await.node.stop().await;
}

/// On a link through which the store has another name.
#[tokio::test(start_paused = true)]
async fn a_store_has_one_lock_whatever_path_leads_to_it() {
    let (building, node) = Building::with_node().await;
    let alias = building.store().with_file_name("alias.db");
    std::os::unix::fs::symlink(building.store(), &alias).unwrap();
    let lock = crate::node::lock::StoreLock::take(&alias);
    assert!(matches!(lock, Err(NotLocked::InUse(_))), "{lock:?}");
    let _ = node.node.stop().await;
}

/// The numbers of the fault events of this start of the node.
fn events_of(store: &Path, start: u32) -> Vec<String> {
    let events = format!(
        "SELECT CAST(sequence AS TEXT) FROM base_journal \
         WHERE kind = 'faults.rule.answered' AND start = {start} ORDER BY sequence"
    );
    let store = rusqlite::Connection::open(store).unwrap();
    let mut events = store.prepare(&events).unwrap();
    let numbers = events.query_map([], |row| row.get(0)).unwrap();
    numbers.map(Result::unwrap).collect()
}

/// Nobody can read the journal when the API begins, so it knows no event then.
#[tokio::test(start_paused = true)]
async fn a_stream_from_before_the_first_answer_of_the_store_begins_with_the_events_of_this_start() {
    let (building, node) = Building::with_node().await;
    let store = building.store();
    until("an event is stored", || !events_of(&store, 1).is_empty()).await;
    assert!(node.node.stop().await.is_in_order());

    let rename = {
        let store = store.clone();
        move |change: &str| {
            let other = rusqlite::Connection::open(&store).unwrap();
            let renames = format!("ALTER TABLE base_journal RENAME COLUMN {change}");
            other.execute_batch(&renames).unwrap();
        }
    };
    let hides = rename.clone();
    let hiding = on_each_line(move |line| {
        if line.contains("the API listens") {
            hides("kind TO hidden");
        }
    });
    let node = building.try_start("second").await.unwrap();
    drop(hiding);
    let mut stream = TcpStream::connect(node.api.0).await.unwrap();
    let host = node.api.0;
    let follow = format!("GET /api/v0/stream HTTP/1.1\r\nHost: {host}\r\n\r\n");
    stream.write_all(follow.as_bytes()).await.unwrap();
    let text = Arc::new(Mutex::new(String::new()));
    let hears = Arc::clone(&text);
    tokio::spawn(async move {
        let mut bytes = [0; 4096];
        while let Ok(count @ 1..) = stream.read(&mut bytes).await {
            let words = String::from_utf8_lossy(&bytes[..count]);
            hears.lock().unwrap().push_str(&words);
        }
    });
    let told = |event: &str| -> Vec<String> {
        let text = text.lock().unwrap();
        let (whole, _) = text.rsplit_once("\n\n").unwrap_or_default();
        let messages = whole.split("\n\n").filter(|it| it.contains(event));
        messages.map(str::to_owned).collect()
    };
    until("the stream begins", || !told("event: snapshot").is_empty()).await;
    let snapshot = &told("event: snapshot")[0];
    assert!(snapshot.contains("\"newest\":null"), "{snapshot}");

    let waits = "an event waits for the store";
    until(waits, || node.node.health().rule.events_waiting > 0).await;
    rename("hidden TO kind");
    // The thread of the recorder goes on here and the stream does not, so the event is there when the stream looks.
    let mut is_stored = (0..30_000).map(|_| {
        thread::sleep(Duration::from_millis(1));
        !events_of(&store, 2).is_empty()
    });
    assert!(is_stored.any(|is_so| is_so));
    until("an event comes", || !told("event: fault_event").is_empty()).await;
    let first = &told("event: fault_event")[0];
    let number = format!("\"sequence\":{},", events_of(&store, 2)[0]);
    assert!(first.contains(&number), "{number} {first}");
    assert!(node.node.stop().await.is_in_order());
}

/// The path of the store is a link to a file that the first start makes. Only then can anybody tell which file it is, so
/// the node locks it a second time.
#[tokio::test(start_paused = true)]
async fn a_store_that_its_first_start_makes_through_a_link_is_locked_by_both_names() {
    let building = Building::new().await;
    let made = building.store().with_file_name("made.db");
    std::os::unix::fs::symlink(&made, building.store()).unwrap();
    let first = building.start("first").await;
    assert!(made.exists());
    first.turn_on_the_fan().await;
    let not_started = building.try_start("second").await.err().unwrap();
    assert!(matches!(
        not_started.why,
        StartFailed::Lock(NotLocked::InUse(_))
    ));
    let lock = crate::node::lock::StoreLock::take(&made);
    assert!(matches!(lock, Err(NotLocked::InUse(_))), "{lock:?}");
    sleep(60 * SECOND).await;
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, Some(ON));

    // Both locks are held until nothing of the first one can run any more.
    let stopped = first.node.stop().await;
    let not_started = building.try_start("second").await.err().unwrap();
    assert!(matches!(not_started.why, StartFailed::Lock(_)));
    drop(stopped);
    assert!(
        building
            .start("second")
            .await
            .node
            .stop()
            .await
            .is_in_order()
    );
}

/// Another node has the file by its own name, and this one finds that out when it has opened the link to it. Nothing of
/// it goes further.
#[tokio::test(start_paused = true)]
async fn a_node_that_meets_another_one_behind_a_link_does_not_start() {
    let building = Building::new().await;
    let made = building.store().with_file_name("made.db");
    std::os::unix::fs::symlink(&made, building.store()).unwrap();
    let other = crate::node::lock::StoreLock::take(&made).unwrap();
    let not_started = building.try_start("first").await.err().unwrap();
    let StartFailed::Lock(NotLocked::InUse(path)) = &not_started.why else {
        panic!("{:?}", not_started.why);
    };
    assert_eq!(path.file_name().unwrap(), "made.db.lock");
    assert_eq!(not_started.stopped.steps, [(Part::Store, StepEnd::InOrder)]);
    assert!(building.link.sent_by_node().is_empty());
    // The store is the other one's. This node has no table in it, so it has counted no start there either.
    assert_eq!(tables(&made), [""; 0]);
    drop(other);
}

#[tokio::test(start_paused = true)]
async fn a_folder_that_is_not_there_is_named() {
    let building = Building::new().await;
    let nowhere = building.store().with_file_name("none").join("node.db");
    let refused = crate::node::lock::StoreLock::take(&nowhere).unwrap_err();
    let NotLocked::Failed(path, error) = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(
        (path, error.kind()),
        (&nowhere, std::io::ErrorKind::NotFound)
    );
}

/// The building goes on without the node, and the node without its device.
#[tokio::test(start_paused = true)]
async fn a_node_starts_and_stops_without_its_device() {
    let building = Building::new().await;
    building.device.stop_answering();
    let node = building.try_start("first").await.unwrap();
    sleep(60 * SECOND).await;
    let (status, answer) = node.api.get(&format!("/api/v0/points/{}", fan())).await;
    assert_eq!(
        (status, &answer["state"]["quality"]),
        (200, &"down".into()),
        "{answer}"
    );
    assert_eq!(answer["state"].get("value"), None);

    // It is found when it is there.
    building.device.resume_answering();
    sleep(60 * SECOND).await;
    node.until_it_has_read().await;
    let stopped = node.node.stop().await;
    assert!(stopped.is_in_order(), "{:?}", stopped.steps);
    assert_eq!(stopped.steps.last().unwrap().0, Part::Store);
}

/// Somebody else listens there by the time the API is started. Everything that was started ends again.
#[tokio::test(start_paused = true)]
async fn a_port_that_is_taken_is_refused_before_anything_starts() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let refused = crate::node::bind(taken.local_addr().unwrap()).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::AddrInUse);
}
