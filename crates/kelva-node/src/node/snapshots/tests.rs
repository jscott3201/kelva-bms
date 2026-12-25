//! What a node stores of its rule when it stops, and what the next one does with that.

mod last_look;

use std::num::NonZeroUsize;
use std::pin::pin;
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use kelva_base::digest::Digest;
use kelva_base::id::EquipmentId;
use kelva_base::store::faults::At;
use kelva_bench_device::Point as Simulated;
use kelva_faults::recorder::Now;
use kelva_points::table::Intake;
use kelva_runtime::frame::Answer;
use kelva_runtime::instance::Instance;
use kelva_runtime::loader::OrderBook;
use kelva_runtime::losses::Losses;
use kelva_runtime::sink::frame_queue;
use rusqlite::Connection;
use rusqlite::types::Value as Sql;
use tokio::select;
use tokio::task::yield_now;
use tokio::time::advance;

use super::*;
use crate::node::StepEnd;
use crate::node::tests::building::{
    Building, Folder, Log, ON, Running as Node, SECOND, boot, left, until, untrusted,
};
use crate::node::tests::counting::ask;

/// The rule judges in the fourth frame of a run and not before, and has one each five seconds.
const WARM_UP: Duration = Duration::from_secs(15);

const LOST: &str = "WARN the store does not have the last state of every fault rule rules=1 cause=";

/// Each snapshot in the store: the start that wrote it, and its rule.
pub fn rows(building: &Building) -> Vec<String> {
    let rows = "SELECT concat_ws(' ', start, rule) FROM runtime_snapshot ORDER BY start";
    ask(building, rows)
}

pub fn by_hand(building: &Building, does: &str) {
    let store = Connection::open(building.store()).unwrap();
    store.execute_batch(does).unwrap();
}

/// An instance that nobody needs, and that is not of this node.
fn a_spare(building: &Building) -> Instance {
    let (configuration, clock) = (building.configuration(), building.clock.clock());
    let points = configuration.points().iter().map(|it| it.point.clone());
    let latest = Intake::new(points, clock.clone(), 1)
        .unwrap()
        .latest_values();
    let inputs = configuration.inputs().iter().cloned();
    let bound = configuration.rule().bind(inputs, &latest).unwrap();
    let losses = Losses::new(clock.clone());
    let book = OrderBook::default();
    Instance::start(bound, spare_equipment(), clock.now(), &book, &losses)
}

fn spare_equipment() -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH, [2; 10]).unwrap()
}

/// Lets the time go on until the last frame of the rule has an answer (`is_judged`), or the rule has none for its inputs. The
/// clock of the node stands from then on, and the next frame is not due. So a stop finds the rule as it is now.
///
/// The scan thread looks at the clock once in a second of real time, or when somebody asks it for something. So it gets the
/// spare instance after each step of the clock, and gives it back. It answers a few requests between two frames, so no
/// frame is late.
async fn until_the_rule(building: &Building, node: &mut Node, is_judged: bool) {
    building.time.abort();
    let parts = &mut node.node.parts;
    let monitor = parts.fault_events.as_ref().unwrap().monitor();
    let pool = parts.scan.as_mut().unwrap();
    let mut spare = Some(a_spare(building));
    until("the rule has such a frame", || {
        let now = building.clock.clock().now().civil();
        let is_so = match monitor.status().now {
            // The next one is due five seconds after this one was.
            Now::Says {
                answer, read_at, ..
            } => {
                let judged = matches!(answer, Answer::Clear | Answer::Fault);
                judged == is_judged && now < read_at + 3 * SECOND
            }
            Now::Unknown(_) => false,
        };
        if !is_so {
            building.clock.advance(SECOND / 20);
            let (queue, _frames) = frame_queue(NonZeroUsize::MIN);
            let equipment = spare_equipment();
            let added = pool.add(equipment, spare.take().unwrap(), queue).unwrap();
            spare = added.take_back().unwrap().wait().ok();
        }
        is_so
    })
    .await;
}

pub async fn until_the_rule_judges(building: &Building, node: &mut Node) {
    until_the_rule(building, node, true).await;
}

/// A building whose first node was stopped after its rule had judged.
pub async fn after_a_stop() -> Building {
    let (building, mut node) = Building::with_node().await;
    until_the_rule_judges(&building, &mut node).await;
    assert!(rows(&building).is_empty());
    assert!(node.node.stop().await.is_in_order());
    assert_eq!(rows(&building), ["1 AHU-0039"]);
    building
}

/// The second start is killed. It has used nothing and stored nothing, and the third one does not take the row for that of
/// the start before it. The device of the fourth is silent.
#[tokio::test(start_paused = true)]
async fn the_store_has_the_state_of_the_last_orderly_stop_and_no_other() {
    let building = after_a_stop().await;
    let mut node = building.start("first").await;
    until_the_rule_judges(&building, &mut node).await;
    node.crash().await;
    assert_eq!(rows(&building), ["1 AHU-0039"]);

    let mut node = building.start("first").await;
    until_the_rule_judges(&building, &mut node).await;
    assert!(node.node.stop().await.is_in_order());
    assert_eq!(rows(&building), ["3 AHU-0039"]);

    let mut node = building.start("first").await;
    until_the_rule_judges(&building, &mut node).await;
    building.device.stop_answering();
    until_the_rule(&building, &mut node, false).await;
    assert!(node.node.stop().await.is_in_order());
    assert!(rows(&building).is_empty());
}

/// Makes the row one that version 0.12.0 of the engine wrote. So its digest is the right one.
fn of_another_version(building: &Building) {
    by_hand(
        building,
        "UPDATE runtime_snapshot SET engine_version = '0.12.0'",
    );
    let store = Connection::open(building.store()).unwrap();
    let mut row = store.prepare("SELECT * FROM runtime_snapshot").unwrap();
    let last = row.column_count() - 1;
    let mut sealed = Vec::new();
    let mut add = |kind: u8, bytes: &[u8]| {
        sealed.push(kind);
        sealed.extend((bytes.len() as u64).to_le_bytes());
        sealed.extend(bytes);
    };
    add(0, b"runtime_snapshot");
    let mut rows = row.query([]).unwrap();
    let row = rows.next().unwrap().unwrap();
    for column in 0..last {
        match row.get(column).unwrap() {
            Sql::Integer(number) => add(2, &number.to_le_bytes()),
            Sql::Text(text) => add(4, text.as_bytes()),
            Sql::Blob(bytes) => add(5, &bytes),
            other => panic!("{other:?}"),
        }
    }
    drop(rows);
    let digest = Digest::of(&sealed);
    let seal = "UPDATE runtime_snapshot SET digest = ?";
    assert_eq!(store.execute(seal, [digest.as_bytes()]), Ok(1));
}

/// With a snapshot that it could use, with none, and with one of another version.
#[tokio::test(start_paused = true)]
async fn a_rule_starts_fresh_whatever_is_stored_and_another_version_is_one_entry_of_one_start() {
    let refused = |building: &Building| {
        let entries = "SELECT concat_ws(' ', start, actor_name, subject_kind, body) FROM base_journal \
                       WHERE kind = 'runtime.snapshots.refused'";
        ask(building, entries)
    };
    let nothing: fn(&Building) = |_| ();
    let one = r#"2 Node node_service {"engine_version":"0.12.0","snapshots":1}"#;
    for (does, entries) in [
        (nothing, vec![]),
        (|it| by_hand(it, "DELETE FROM runtime_snapshot"), vec![]),
        (of_another_version, vec![one]),
    ] {
        let building = after_a_stop().await;
        does(&building);
        let began = building.clock.clock().now().monotonic();
        let mut node = building.start("first").await;
        assert_eq!(refused(&building), entries);
        until_the_rule_judges(&building, &mut node).await;
        let now = building.clock.clock().now().monotonic();
        let took = now.checked_duration_since(began).unwrap();
        assert!(took >= WARM_UP, "{took:?}");
        node.crash().await;
        let node = building.start("first").await;
        assert_eq!(refused(&building), entries);
        assert!(node.node.stop().await.is_in_order());
    }
}

/// The journal takes nothing, or nobody can read the snapshots.
#[tokio::test(start_paused = true)]
async fn a_start_that_cannot_say_what_it_found_goes_on_and_the_log_has_it() {
    const NOT_TOLD: &str =
        "WARN the journal does not say whether the last states of the fault rules can be used";
    for (does, is_found) in [
        (
            "CREATE TRIGGER refuses BEFORE INSERT ON base_journal BEGIN SELECT RAISE(ABORT, 'no'); END",
            true,
        ),
        ("DROP TABLE runtime_snapshot", false),
    ] {
        let building = after_a_stop().await;
        of_another_version(&building);
        let (store, clock) = (Store::open(&building.store()), building.clock.clock());
        let started = Journal::start(&store.unwrap(), clock, untrusted(), boot("first"), None);
        let (number, mut journal) = started.unwrap();
        by_hand(&building, does);
        let log = Log::new();
        tell_of_the_refused(&mut journal, &this_start(number, &boot("first")));
        let found =
            log.with(r#"rules, so nobody can use them snapshots=1 engine_version="0.12.0""#);
        assert_eq!(found.len(), usize::from(is_found));
        assert_eq!(log.with(NOT_TOLD).len(), 1);
    }
}

/// The disk is full, for one.
#[tokio::test(start_paused = true)]
async fn a_state_that_the_store_does_not_take_is_a_line_in_the_log_and_the_claims_are_released() {
    const FAN: Simulated = Simulated::SupplyFanCommand;
    let (building, mut node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    assert_eq!(building.slot(FAN).await, Some(ON));
    until_the_rule_judges(&building, &mut node).await;
    by_hand(
        &building,
        "CREATE TRIGGER refuses BEFORE INSERT ON runtime_snapshot BEGIN SELECT RAISE(ABORT, 'no'); END",
    );
    let log = Log::new();
    let stopped = node.node.stop().await;
    // It costs the next start some minutes of a rule, and nothing on the equipment.
    assert!(stopped.is_in_order());
    let lines = log.with("last state");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with(LOST), "{lines:?}");
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
}

/// It has stored the state, and hangs before it says so. The node goes on with the stop when its time is over.
#[tokio::test(start_paused = true)]
async fn a_state_writer_that_hangs_in_the_stop_is_given_up_and_the_log_says_that_nobody_knows() {
    let (building, mut node) = Building::with_node().await;
    until_the_rule_judges(&building, &mut node).await;
    let (lets_go, held) = channel::<()>();
    let (comes, came) = channel();
    let held = Mutex::new(held);
    let store = node.node.parts.store.as_ref().unwrap();
    store.put_in(At::TheAnswer, move || {
        // Others store something during the stop too.
        if thread::current().name() == Some("kelva-state") {
            let _ = comes.send(());
            let _ = held.lock().unwrap().recv();
        }
    });
    let log = Log::new();
    let mut stop = pin!(node.node.stop());
    while came.try_recv().is_err() {
        select! {
            biased;
            _ = &mut stop => panic!("it did not wait for the state writer"),
            () = yield_now() => {}
        }
    }
    // A thread that hangs keeps Tokio's clock from going on by itself.
    advance(specs::stop_limit(Part::StateWriter)).await;
    while log.with("last state").is_empty() {
        select! {
            biased;
            _ = &mut stop => panic!("it says nothing"),
            () = yield_now() => {}
        }
    }
    drop(lets_go);
    let stopped = stop.await;
    let said = "WARN nobody knows whether the store has the last state of every fault rule rules=1 \
                cause=\"the state writer did not say what came of them\"";
    assert_eq!(log.with("last state"), [said]);
    let given_up = (Part::StateWriter, StepEnd::TookTooLong);
    let not_in_order = { stopped.steps.iter() }.filter(|(_, end)| *end != StepEnd::InOrder);
    assert_eq!(not_in_order.collect::<Vec<_>>(), [&given_up]);
    assert_eq!(rows(&building), ["1 AHU-0039"]);
}

/// A start that was given up hung before it had the store. The one after it works when it goes on, and ends when it is
/// given up too. One that did not end would count as one that hangs.
#[test]
fn a_start_that_was_given_up_takes_the_store_from_nobody_and_a_writer_that_was_ends() {
    let folder = Folder::new();
    let mut writers = StateWriters {
        store: Store::open(&folder.store()).unwrap(),
        captures: Captures::of(this_start(1, &boot("first"))),
        clock: Clock::system(),
        is_over: Arc::default(),
    };
    let generation = || {
        let store = Connection::open(folder.store()).unwrap();
        let generation = "SELECT generation FROM base_writer";
        store.query_row(generation, [], |row| row.get::<_, i64>(0))
    };
    let late = writers.start(Heartbeat::default());
    writers.give_up();
    let next = writers.start(Heartbeat::default());
    let mut works = next(&Place::default()).unwrap();
    works.begin();
    assert_eq!(generation(), Ok(1));
    assert_eq!(late(&Place::default()).err().unwrap(), "it was given up");
    assert_eq!(generation(), Ok(1));
    assert!(!works.has_ended());
    works.cancel();
    let end = Instant::now() + 30 * SECOND;
    while !works.has_ended() {
        assert!(Instant::now() < end, "it goes on");
        thread::yield_now();
    }
}
