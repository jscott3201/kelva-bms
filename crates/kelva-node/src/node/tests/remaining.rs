//! What a stop says of the values that may still be on the equipment, and what the next start makes of them.

use std::time::UNIX_EPOCH;

use kelva_base::id::Id;
use kelva_bench_device::Point as Simulated;
use kelva_drivers::bacnet::NetworkSettings;
use kelva_points::command::{ClaimState, EndCause, Outcome, Sent};
use kelva_points::sample::Value;
use serde_json::json;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

use super::building::{Building, Log, OFF, ON, Running, SECOND, fan, left, mode};
use super::recording::{counts, last};
use crate::node::{ClaimsLeft, ClaimsNotKnown, NotStarted, Part, StartFailed, StepEnd, Stopped};

const FAN: Simulated = Simulated::SupplyFanCommand;

/// How many claims a node may have at most: one for each point that a file can have, next to those of the rule.
const MANY: u32 = 250;

/// More than the command path takes into its line in two rounds.
pub(super) const MORE_THAN_TWO_LINES: u32 = 150;

impl Building {
    /// A node of this building has crashed, and its value is on the fan.
    async fn after_a_crash() -> Self {
        let (building, node) = Self::with_node().await;
        node.turn_on_the_fan().await;
        node.crash().await;
        assert_eq!(building.slot(FAN).await, Some(ON));
        building
    }

    /// Somebody else writes to the fan, and then a node starts and stops in this run of the boot clock. Gives how it
    /// stopped. It must have left the value alone.
    async fn another_writer_then_a_node(&self, boot: &str) -> Stopped {
        self.device.write_slot(FAN, 8, OFF).await.unwrap();
        let node = self.start(boot).await;
        sleep(30 * SECOND).await;
        assert_eq!(self.slot(FAN).await, Some(OFF));
        let stopped = node.node.stop().await;
        assert_eq!(self.slot(FAN).await, Some(OFF));
        stopped
    }
}

impl Running {
    /// Commands each of the modes, past the limit that the API has for a minute.
    pub(super) async fn set_modes(&self, count: u32) {
        for number in 1..=count {
            let answer = self.write(
                &format!("mode-{number}"),
                mode(number),
                Value::Multistate(3),
            );
            answer.await;
        }
        let open = self
            .node
            .parts
            .authority
            .as_ref()
            .unwrap()
            .commands
            .open_claims();
        assert_eq!(open.len(), usize::try_from(count).unwrap());
    }
}

/// Every part ended in order, and the store knows of every claim that it is over. It says nothing of the last entry,
/// which a store that is away does not get, and nothing of the fault events: the threads of the rule go on in real
/// time, so nobody can tell which of them come meanwhile.
fn assert_nothing_is_left_of_the_claims(stopped: &Stopped) {
    assert_eq!(stopped.claims, Ok(ClaimsLeft::default()));
    let mut steps = stopped.steps.iter();
    let is_in_order =
        |(part, end): &(Part, StepEnd)| *part == Part::Journal || *end == StepEnd::InOrder;
    assert!(steps.all(is_in_order), "{stopped:?}");
}

/// Told to stop while the driver is started, so the ledger was never opened. That nothing is known of is not the same
/// as that there is nothing.
#[tokio::test(start_paused = true)]
async fn a_stop_before_the_ledger_is_open_says_that_nobody_knows_what_is_left() {
    let building = Building::after_a_crash().await;
    let (ask, asked) = watch::channel(false);
    let (connect, teller) = (building.connect(), ask.clone());
    let connect = move |port, settings, clock, heartbeat| {
        teller.send_replace(true);
        connect(port, settings, clock, heartbeat)
    };
    let node = building.start_with("second", connect, ask, asked);
    let NotStarted { why, stopped } = node.await.err().unwrap();
    assert!(matches!(why, StartFailed::Asked));
    assert_eq!(stopped.claims, Err(ClaimsNotKnown::NotOpened));
    assert_eq!(counts(&building), [json!("not_known"), json!("not_known")]);
    assert!(stopped.parts_are_in_order());
    assert!(!stopped.is_in_order());
    assert_eq!(building.slot(FAN).await, Some(ON));
    drop(stopped);

    let stopped = building.another_writer_then_a_node("second").await;
    assert!(stopped.is_in_order(), "{stopped:?}");
    let ledger = building.ledger();
    assert_eq!(ledger, ["over restarted - replaced_by_another_writer"]);
}

/// The driver knows none of the points, so the node does not start and the command path never runs. The ledger was
/// open by then.
#[tokio::test(start_paused = true)]
async fn the_claims_in_the_ledger_are_listed_when_the_command_path_never_ran() {
    let log = Log::new();
    let building = Building::after_a_crash().await;
    let (ask, asked) = watch::channel(false);
    let connect = building.connect();
    let connect = move |port, mut settings: NetworkSettings, clock, heartbeat| {
        settings.device.id = Id::mint(UNIX_EPOCH, [9; 10]).unwrap();
        connect(port, settings, clock, heartbeat)
    };
    let node = building.start_with("second", connect, ask, asked);
    let NotStarted { why, stopped } = node.await.err().unwrap();
    assert!(matches!(why, StartFailed::Watch(_)), "{why:?}");
    let points: Vec<_> = left(&stopped).iter().map(|left| left.point).collect();
    assert_eq!(points, [fan()]);
    assert_eq!(stopped.claims.as_ref().unwrap().on_the_equipment(), 1);
    let last = last(&building);
    assert_eq!(
        (&last["cause"], &last["part"]),
        (&json!("start_failed"), &json!("collection"))
    );
    // The restart has ended the claim, and only the command path would have stored that.
    assert_eq!(counts(&building), [json!(1), json!(1)]);
    assert!(!stopped.is_in_order());
    assert_eq!(log.with("a claim is not released").len(), 1);
    assert_eq!(building.slot(FAN).await, Some(ON));
    drop(stopped);

    let stopped = building.another_writer_then_a_node("second").await;
    assert!(stopped.is_in_order(), "{stopped:?}");
}

/// The node does not know whose value is in the slot, so it leaves it there, at each start until a person has looked.
#[tokio::test(start_paused = true)]
async fn a_claim_whose_row_cannot_be_read_counts_as_left() {
    let log = Log::new();
    let building = Building::after_a_crash().await;
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let spoil = "PRAGMA ignore_check_constraints = ON; UPDATE points_claim SET value = 'nonsense'";
    store.execute_batch(spoil).unwrap();
    drop(store);

    let node = building.start("second").await;
    let stopped = node.node.stop().await;
    assert_eq!(building.slot(FAN).await, Some(ON));
    let claims = stopped.claims.as_ref().unwrap();
    assert_eq!((claims.claims.len(), claims.unreadable.len()), (0, 1));
    assert_eq!((claims.on_the_equipment(), claims.not_recorded()), (1, 0));
    assert_eq!(counts(&building), [json!(1), json!(0)]);
    assert!(stopped.parts_are_in_order());
    assert!(!stopped.is_in_order());
    // At the start and at the end.
    assert_eq!(log.with("a claim in the ledger cannot be read").len(), 2);
    drop(stopped);

    let stopped = building.another_writer_then_a_node("second").await;
    assert!(!stopped.is_in_order());
}

/// The release is on the device in time, and the disk is back only later. The next start must not take the value that
/// somebody else wrote for that of the claim, although it is the same one.
#[tokio::test(start_paused = true)]
async fn a_stop_waits_until_the_store_has_the_end_of_a_claim() {
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    building.take_store_away();
    let stop = tokio::spawn(node.node.stop());
    building.until_slot(FAN, None).await;
    sleep(40 * SECOND).await;
    assert!(!stop.is_finished());
    building.bring_store_back();
    let stopped = stop.await.unwrap();
    assert_nothing_is_left_of_the_claims(&stopped);
    drop(stopped);
    let released = ["over released kelva-node released"];
    assert_eq!(building.ledger(), released);

    building.device.write_slot(FAN, 8, ON).await.unwrap();
    let node = building.start("first").await;
    sleep(30 * SECOND).await;
    assert!(node.node.stop().await.is_in_order());
    assert_eq!(building.slot(FAN).await, Some(ON));
    assert_eq!(building.ledger(), released);
}

/// The slot is empty, and the store has the claim as one that stands. Only the log and the exit code can tell that.
#[tokio::test(start_paused = true)]
async fn a_claim_that_is_over_is_listed_when_the_store_does_not_know_that() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    building.take_store_away();
    let began = Instant::now();
    let stopped = node.node.stop().await;
    let took = began.elapsed();
    // The rest of the time of command authority is for the end of the path.
    assert!(180 * SECOND <= took && took < 182 * SECOND, "{took:?}");
    assert_eq!(building.slot(FAN).await, None);
    let [claim] = left(&stopped) else {
        panic!("{:?}", stopped.claims);
    };
    assert_eq!(claim.point, fan());
    assert_eq!(claim.state, ClaimState::Over(EndCause::Released));
    assert!(!claim.is_recorded);
    let claims = stopped.claims.as_ref().unwrap();
    assert_eq!((claims.on_the_equipment(), claims.not_recorded()), (0, 1));
    assert!(!stopped.is_in_order());
    let told = log.with("the store does not know that");
    assert_eq!(told.len(), 1);
    assert!(told[0].contains(&fan().to_string()), "{told:?}");
    drop(stopped);

    building.bring_store_back();
    assert_eq!(building.ledger(), ["applied - - -"]);
    let stopped = building.another_writer_then_a_node("first").await;
    assert!(stopped.is_in_order(), "{stopped:?}");
    let ledger = building.ledger();
    assert_eq!(ledger, ["over - - replaced_by_another_writer"]);
}

/// Somebody altered the ledger while the node ran. The log names the table, a stop lets go of the values all the same,
/// and the next start is refused.
#[tokio::test(start_paused = true)]
async fn a_stop_releases_the_values_when_the_table_of_the_claims_was_altered() {
    let log = Log::new();
    let (building, mut node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let alters = "ALTER TABLE points_claim RENAME COLUMN reason TO note";
    store.execute_batch(alters).unwrap();
    drop(store);
    // The node finds out when it has something to store.
    let off = json!({"kind": "boolean", "boolean": false});
    let (status, refused) = node.api.command(fan(), off).await;
    assert_eq!((status, &refused["code"]), (503, &json!("storage_failed")));
    node.run_for(5).await;
    let told = log.with("the ledger cannot store");
    assert!(told[0].contains("the table points_claim "), "{told:?}");
    let stopped = node.node.stop().await;
    assert_eq!(building.slot(FAN).await, None);
    let claims = stopped.claims.as_ref().unwrap();
    assert_eq!((claims.on_the_equipment(), claims.not_recorded()), (0, 1));
    assert_eq!(counts(&building), [json!(0), json!(1)]);
    drop(stopped);
    let not_started = building.try_start("first").await.err().unwrap();
    let words = not_started.to_string();
    assert!(words.contains("the table points_claim "), "{words}");
}

/// The same with a device that does not answer. The value stays, and only the last lines say where: no node starts with
/// this store, and one with a new store does not know of it.
#[tokio::test(start_paused = true)]
async fn a_stop_names_what_it_left_when_the_table_was_altered_and_the_device_is_silent() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    let store = rusqlite::Connection::open(building.store()).unwrap();
    let alters = "ALTER TABLE points_claim RENAME COLUMN reason TO note";
    store.execute(alters, []).unwrap();
    building.device.stop_answering();
    let stopped = node.node.stop().await;
    assert_eq!(stopped.claims.as_ref().unwrap().on_the_equipment(), 1);
    let told = log.with("a claim is not released");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains(&fan().to_string()), "{told:?}");
    building.device.resume_answering();
    assert_eq!(building.slot(FAN).await, Some(ON));
}

/// The store is gone, so the command is refused and nothing is sent for it. The store does not know of it either, and
/// that matters to nobody.
#[tokio::test(start_paused = true)]
async fn a_refused_command_that_the_store_does_not_have_neither_holds_the_stop_nor_counts() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    building.take_store_away();
    let answer = node.write("refused", fan(), Value::Boolean(true)).await;
    assert!(matches!(answer.outcome, Outcome::Refused(_)), "{answer:?}");
    assert_eq!(answer.sent, Sent::No);
    let commands = &node.node.parts.authority.as_ref().unwrap().commands;
    let unrecorded = commands.unrecorded_claims().into_iter();
    let states: Vec<_> = unrecorded.map(|claim| claim.state).collect();
    assert_eq!(states, [ClaimState::Refused]);

    let began = Instant::now();
    let stopped = node.node.stop().await;
    let took = began.elapsed();
    assert!(took < 5 * SECOND, "{took:?}");
    assert_nothing_is_left_of_the_claims(&stopped);
    assert!(log.with("a claim").is_empty(), "{:?}", log.with("a claim"));
    assert_eq!(building.slot(FAN).await, None);
}

/// Neither the device nor the store takes the end.
#[tokio::test(start_paused = true)]
async fn a_claim_that_is_left_and_not_recorded_is_told_as_both() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    node.turn_on_the_fan().await;
    building.take_store_away();
    building.device.stop_answering();

    let stopped = node.node.stop().await;
    let claims = stopped.claims.as_ref().unwrap();
    let [left] = &*claims.claims else {
        panic!("{claims:?}");
    };
    assert!(matches!(left.state, ClaimState::Ending { .. }), "{left:?}");
    assert!(!left.is_recorded);
    assert_eq!((claims.on_the_equipment(), claims.not_recorded()), (1, 1));
    assert!(!stopped.is_in_order());
    let told = log.with("the store does not know how it stands");
    assert_eq!(told.len(), 1);
    assert!(told[0].contains(&fan().to_string()), "{told:?}");
}

/// Each answer takes a moment, so all of them together take longer than no claim may end for.
#[tokio::test(start_paused = true)]
async fn the_releases_go_on_for_as_long_as_claims_end() {
    let building = Building::with_modes(MANY).await;
    let node = building.start("first").await;
    node.set_modes(MANY).await;
    let all = usize::try_from(MANY).unwrap();
    building.device.answer_after(SECOND / 10);
    let began = Instant::now();
    let stopped = node.node.stop().await;
    let took = began.elapsed();
    assert!(30 * SECOND < took && took < 180 * SECOND, "{took:?}");
    assert!(stopped.is_in_order(), "{stopped:?}");
    // The ledger says so only of a claim whose slot was read without its value.
    let released = building.ledger();
    let released = released
        .iter()
        .filter(|row| *row == "over released kelva-node released");
    assert_eq!(released.count(), all);
}

/// The next start goes on with the ends that are in the ledger. A claim without one would go on there.
#[tokio::test(start_paused = true)]
async fn every_claim_has_its_end_in_the_store_when_the_device_is_lost() {
    let building = Building::with_modes(MORE_THAN_TWO_LINES).await;
    let node = building.start("first").await;
    node.set_modes(MORE_THAN_TWO_LINES).await;
    building.device.stop_answering();
    sleep(60 * SECOND).await;

    let began = Instant::now();
    let stopped = node.node.stop().await;
    let took = began.elapsed();
    assert!(took < 30 * SECOND, "{took:?}");
    let all = usize::try_from(MORE_THAN_TWO_LINES).unwrap();
    let claims = stopped.claims.as_ref().unwrap();
    assert_eq!((claims.on_the_equipment(), claims.not_recorded()), (all, 0));
    drop(stopped);
    assert_eq!(building.ledger(), vec!["ending released kelva-node -"; all]);

    building.device.resume_answering();
    let node = building.start("first").await;
    sleep(60 * SECOND).await;
    assert!(node.node.stop().await.is_in_order());
    let released = "over released kelva-node released";
    assert_eq!(building.ledger(), vec![released; all]);
}
