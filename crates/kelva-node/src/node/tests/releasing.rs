//! What becomes of the claims when the node stops, and when it starts again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;

use kelva_base::id::PointId;
use kelva_base::supervision::Heartbeat;
use kelva_bench_device::Point as Simulated;
use kelva_drivers::bacnet::start_on;
use kelva_points::command::{
    Answer, AskedEnd, ClaimState, Level, PersonName, ReleaseRequest, RequestKey, WriteRequest,
    Writer,
};
use kelva_points::point::{PointUnit, Scale, Unit};
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use tokio::time::{Instant, sleep};

use super::building::{Building, Log, OFF, ON, Running, SECOND, fan, left, setpoint, until};
use crate::node::{Part, StepEnd};

const FAN: Simulated = Simulated::SupplyFanCommand;
const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

impl Running {
    /// Takes the power from the node, and waits until its driver has ended and nothing of it has the store open any more. A
    /// test that has a handle of its own on a part of this node lets go of it before.
    ///
    /// The second at the end is for a frame that waits in the link: it can still leave after the driver has ended (AIO-1307).
    pub async fn crash(mut self) {
        // A node that has stopped has neither, and no power can be taken from it.
        let store = self.node.parts.store.as_ref().unwrap().closing();
        let driver = self.node.parts.driver.take().unwrap().task;
        // First what asks for writes, so that no order follows while the driver ends. An order that is under way has a task of
        // its own, which the driver ends and not who asked for it.
        drop(self.node);
        store.wait_after("the driver", driver.stop()).await;
        sleep(SECOND).await;
    }

    /// Asks the command path for a write, past the API. It is asked for when this is called, and nobody has to wait for
    /// the answer.
    pub fn write(
        &self,
        key: &str,
        point: PointId,
        value: Value,
    ) -> impl Future<Output = Answer> + use<> {
        let commands = &self.node.parts.authority.as_ref().unwrap().commands;
        commands.write(request(key, point, value))
    }
}

/// A request of Grace's.
pub fn request(key: &str, point: PointId, value: Value) -> WriteRequest {
    let celsius = PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Absolute,
    };
    WriteRequest {
        key: RequestKey::new(key).unwrap(),
        writer: Writer::PersonAsNamed(PersonName::new("Grace").unwrap()),
        point,
        level: Level::Operator,
        unit: matches!(value, Value::Number(_)).then_some(celsius),
        value,
        reason: FieldText::new("Filter change"),
        end: AskedEnd::Default,
    }
}

#[tokio::test(start_paused = true)]
async fn the_claims_that_are_held_are_released_at_the_stop() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.set(21.5).await;
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert!(building.slot(SETPOINT).await.is_some());

    let stopped = node.node.stop().await;
    assert_eq!(building.slot(FAN).await, None);
    assert_eq!(building.slot(SETPOINT).await, None);
    assert_eq!(left(&stopped), []);
    assert!(stopped.is_in_order());
    let released = "over released kelva-node released";
    assert_eq!(building.ledger(), [released, released]);
}

/// Somebody else took the slot. The node must not empty it, and the ledger says that the claim was replaced.
#[tokio::test(start_paused = true)]
async fn a_value_of_another_writer_is_left_in_the_slot_at_the_stop() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    building.device.write_slot(FAN, 8, OFF).await.unwrap();

    let stopped = node.node.stop().await;
    assert_eq!(building.slot(FAN).await, Some(OFF));
    assert_eq!(left(&stopped), []);
    let ledger = building.ledger();
    assert_eq!(
        ledger,
        ["over released kelva-node replaced_by_another_writer"]
    );
}

/// Both ends are on the disk, also that of the claim whose device was never asked about it. So the next start goes
/// on with them, whatever it finds first.
#[tokio::test(start_paused = true)]
async fn a_claim_that_cannot_be_released_is_recorded_and_the_next_start_releases_it() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.set(21.5).await;
    building.device.stop_answering();

    let stopped = node.node.stop().await;
    let points: Vec<_> = left(&stopped).iter().map(|left| left.point).collect();
    assert_eq!(points, [fan(), setpoint()]);
    for left in left(&stopped) {
        assert!(matches!(left.state, ClaimState::Ending { .. }), "{left:?}");
        assert!(left.is_recorded);
        let id = left.claim.to_string();
        let told = log.with(&id);
        assert!(
            told.iter().any(|line| line.contains("not released")),
            "{told:?}"
        );
    }
    let claims = stopped.claims.as_ref().unwrap();
    assert_eq!((claims.on_the_equipment(), claims.not_recorded()), (2, 0));
    assert!(stopped.parts_are_in_order(), "{:?}", stopped.steps);
    assert!(!stopped.is_in_order());
    drop(stopped);
    let ending = "ending released kelva-node -";
    assert_eq!(building.ledger(), [ending, ending]);

    building.device.resume_answering();
    assert_eq!(building.slot(FAN).await, Some(ON));
    // In the same run of the boot clock, so that only the end that was recorded ends them.
    let node = building.start("first").await;
    building.until_slot(FAN, None).await;
    building.until_slot(SETPOINT, None).await;
    let _ = node.node.stop().await;
    let released = "over released kelva-node released";
    assert_eq!(building.ledger(), [released, released]);
}

/// A write that the command path had in its line when the API ended makes its claim after the first release was
/// asked for. It is released too.
#[tokio::test(start_paused = true)]
async fn a_write_that_waits_in_the_line_at_the_stop_is_released_too() {
    let (building, node) = Building::with_node().await;
    // Each step of the first write takes half a second, so the second one waits in the line all the time that the
    // API, the scan thread and the recorder take to stop.
    building.device.answer_after(SECOND / 2);
    drop(node.write("first", fan(), Value::Boolean(true)));
    drop(node.write("second", setpoint(), Value::Number(21.5)));

    let stopped = node.node.stop().await;
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
    assert_eq!(building.slot(SETPOINT).await, None);
    let ledger = building.ledger();
    assert_eq!(ledger.len(), 2, "{ledger:?}");
    assert!(
        ledger.iter().all(|row| row.starts_with("over ")),
        "{ledger:?}"
    );
}

/// Without the command path nobody can release anything. The stop says so and goes on.
#[tokio::test(start_paused = true)]
async fn the_claims_are_listed_when_the_command_path_is_gone() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let began = Instant::now();
    let path = &node.node.parts.authority.as_ref().unwrap().path;
    path.as_ref().unwrap().cut_off();

    let stopped = node.node.stop().await;
    let points: Vec<_> = left(&stopped).iter().map(|left| left.point).collect();
    assert_eq!(points, [fan()]);
    assert!(!stopped.is_in_order());
    let (part, end) = &stopped.steps[4];
    assert_eq!(*part, Part::Commands);
    assert!(matches!(end, StepEnd::Died(_)), "{end:?}");
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert!(began.elapsed() < 20 * SECOND);
}

/// After a loss of power the value is still on the equipment, and nobody has recorded an end. In another run of the
/// boot clock nothing can tell how long the claim may go on, so it ends now.
#[tokio::test(start_paused = true)]
async fn a_claim_from_before_a_loss_of_power_is_released_by_the_next_start() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert_eq!(building.ledger(), ["applied - - -"]);

    let node = building.start("second").await;
    building.until_slot(FAN, None).await;
    let told = log.with("from before this start");
    assert!(told.len() == 1 && told[0].contains(&claim), "{told:?}");
    let _ = node.node.stop().await;
    assert_eq!(building.ledger(), ["over restarted - restarted"]);
}

/// The link tells what the node sends, which the kill itself cannot see.
#[tokio::test(start_paused = true)]
async fn a_killed_node_sends_nothing_more() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let sent = || building.link.sent_by_node().len();
    let before = sent();
    sleep(60 * SECOND).await;
    assert!(sent() > before, "a node that runs sends nothing either");
    node.crash().await;
    let before = sent();
    sleep(600 * SECOND).await;
    assert_eq!(sent(), before);
}

/// A release has asked what its slot holds when the power goes. A driver that went on would empty the slot after the answer.
#[tokio::test(start_paused = true)]
async fn a_node_that_is_killed_in_the_middle_of_a_release_never_finishes_it() {
    let (building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await.parse().unwrap();
    // The command path looks at the slots after its start, and that is over by then.
    sleep(10 * SECOND).await;
    building.device.answer_after(SECOND / 2);
    let sent = || building.link.sent_by_node();
    let before = sent().len();
    // Only an order asks for the slots: property 87, after the tag of a property in such a request.
    let (object, slots) = (FAN.object().encode(), [0x09, 87]);
    let asks_for_them = || {
        sent()[before..].iter().any(|frame| {
            frame.windows(4).any(|it| it == object) && frame.windows(2).any(|it| it == slots)
        })
    };
    let commands = &node.node.parts.authority.as_ref().unwrap().commands;
    drop(commands.release(ReleaseRequest {
        claim,
        by: Writer::PersonAsNamed(PersonName::new("Grace").unwrap()),
        reason: None,
    }));
    until("the release asks for the slots", asks_for_them).await;
    node.crash().await;
    let before = sent().len();
    sleep(600 * SECOND).await;
    assert_eq!((sent().len(), building.slot(FAN).await), (before, Some(ON)));
}

/// Gives the node a driver that has its link when `opens` is over, and waits until that has begun. It blocks a thread, and a
/// task that was cut off goes on to its next wait.
fn have_a_driver_open(
    building: &Building,
    node: &mut Running,
    opens: impl Fn() + Send + Sync + 'static,
) {
    let (begins, has_begun) = channel();
    let link = building.link.clone();
    let connect = move || {
        begins.send(()).unwrap();
        opens();
        Ok(link.node_port())
    };
    let settings = building.configuration().site().network().clone();
    let (clock, heartbeat) = (building.clock.clock(), Heartbeat::default());
    let driver = start_on(settings, clock, heartbeat, connect).unwrap();
    node.node.parts.driver.as_mut().unwrap().task = driver.task;
    has_begun.recv().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_kill_waits_for_a_driver_that_takes_its_time_to_end() {
    let (building, mut node) = Building::with_node().await;
    let has_ended = Arc::new(AtomicBool::new(false));
    let ends = Arc::clone(&has_ended);
    have_a_driver_open(&building, &mut node, move || {
        thread::sleep(2 * SECOND);
        ends.store(true, Ordering::SeqCst);
    });
    node.crash().await;
    assert!(has_ended.load(Ordering::SeqCst));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[should_panic(expected = "the driver still runs after 10s")]
async fn a_kill_fails_the_test_when_the_driver_of_the_node_does_not_end() {
    let (building, mut node) = Building::with_node().await;
    // The thread is let go when this test is over, however it ends.
    let (_lets_go, held) = channel::<()>();
    let held = Mutex::new(held);
    have_a_driver_open(&building, &mut node, move || {
        let _ = held.lock().unwrap().recv();
    });
    node.crash().await;
}

/// A test that went on would have the killed node beside the next one.
#[tokio::test(start_paused = true)]
#[should_panic(
    expected = "the store is still open after 10s. Handles and writers that have it: 1."
)]
async fn a_kill_fails_the_test_when_something_keeps_the_store_of_the_node_open() {
    let (_building, node) = Building::with_node().await;
    let _keeps_it_open = node.node.parts.store.clone();
    node.crash().await;
}

/// The slot is looked at before anything is sent to it.
#[tokio::test(start_paused = true)]
async fn a_start_leaves_what_somebody_else_wrote_since_the_loss_of_power() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    node.crash().await;
    building.device.write_slot(FAN, 8, OFF).await.unwrap();

    let node = building.start("second").await;
    for _ in 0..60 {
        sleep(SECOND).await;
    }
    assert_eq!(building.slot(FAN).await, Some(OFF));
    let _ = node.node.stop().await;
    assert_eq!(building.slot(FAN).await, Some(OFF));
    let ledger = building.ledger();
    assert_eq!(ledger, ["over restarted - replaced_by_another_writer"]);
}

/// Only the process ended and not the machine, so the claim goes on until its own end or the next stop.
#[tokio::test(start_paused = true)]
async fn a_claim_goes_on_after_a_restart_in_the_same_run_of_the_boot_clock() {
    let (building, node) = Building::with_node().await;
    let claim = node.turn_on_the_fan().await;
    node.crash().await;

    let node = building.start("first").await;
    sleep(10 * SECOND).await;
    let (status, shown) = node.api.get(&format!("/api/v0/claims/{claim}")).await;
    assert_eq!(
        (status, &shown["state"]["is"]),
        (200, &"applied".into()),
        "{shown}"
    );
    assert_eq!(building.slot(FAN).await, Some(ON));
    let _ = node.node.stop().await;
    assert_eq!(building.slot(FAN).await, None);
}
