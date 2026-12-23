//! An API that has ended or was given up commands nothing any more, whatever of it comes free later.

use kelva_base::supervision::faults::Fault;
use kelva_bench_device::Point as Simulated;
use kelva_points::command::{Commands, Outcome, Refusal};
use kelva_points::sample::Value;
use serde_json::json;
use tokio::time::timeout;

use super::building::{
    Building, ON, Running, SECOND, fan, left, mode, on_each_line, setpoint, until,
};
use super::held_locks::count;
use super::releasing::request;
use super::watching::{WAYS, take_away};
use crate::node::{Part, StepEnd, Why};

const FAN: Simulated = Simulated::SupplyFanCommand;
const SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

/// The most requests that come free during the releases of a test. The stop waits until each one is stored.
const LATE: usize = 20;

/// How many modes a building here has. A write to each takes a second and a half on the slow device, so all of them take
/// three times as long as the API has to stop.
const MODES: u32 = 24;

impl Running {
    /// The handle that this start of the API has. A task of a test that holds it is a request that hangs on a thread
    /// of its own: neither the end of the API nor an abort reaches it.
    fn handle_of_the_api(&self) -> Commands {
        let parts = &self.node.parts;
        let pass = parts.api.as_ref().unwrap().fence.pass();
        let commands = &parts.authority.as_ref().unwrap().commands;
        commands.for_part(pass).unwrap()
    }

    /// Has the node itself write to every mode of `building`, whose device is slow from now on. What is asked for after
    /// that waits in the line until long after the API has stopped or was given up.
    fn write_every_mode(&self, building: &Building) {
        building.device.answer_after(SECOND / 2);
        for number in 1..=MODES {
            let (key, value) = (format!("mode-{number}"), Value::Multistate(2));
            drop(self.write(&key, mode(number), value));
        }
    }
}

impl Building {
    /// Of each refused write, in the order in which they were asked for: its key, the rule, and whether something was
    /// sent.
    fn refused(&self) -> Vec<String> {
        let ledger = rusqlite::Connection::open(self.store()).unwrap();
        let rows = "SELECT concat_ws(' ', ifnull(request_key, '-'), outcome_code, write_sent) \
                    FROM points_claim WHERE state = 'refused' ORDER BY sequence";
        let mut rows = ledger.prepare(rows).unwrap();
        let rows = rows.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    /// How many claims were released.
    fn released(&self) -> usize {
        let rows = self.ledger().into_iter();
        rows.filter(|row| row == "over released kelva-node released")
            .count()
    }
}

/// As [`Building::refused`] has a write of a part that is over.
const REFUSED: &str = "- part_ended no";

/// The API stops in order here, and its last command is behind so many others that it does not begin before that.
#[tokio::test(start_paused = true)]
async fn a_command_of_the_api_that_still_waits_in_the_line_after_its_stop_is_refused() {
    let building = Building::with_modes(MODES).await;
    let node = building.start("first").await;
    node.write_every_mode(&building);
    let api = node.api;
    let value = json!({"kind": "boolean", "boolean": true});
    let asked = tokio::spawn(async move { api.command(fan(), value).await });
    // It is in the line as soon as the API has read it, which takes a few rounds. If it were not, nothing would be refused.
    let mut rounds = 0..100;
    until("the API has it", || rounds.next().is_none()).await;

    let stopped = node.node.stop().await;
    // Whoever asked was told in time that nobody knew yet.
    let (status, answer) = asked.await.unwrap();
    assert_eq!((status, &answer["code"]), (504, &json!("outcome_unknown")));
    assert_eq!(building.refused(), [REFUSED]);
    assert_eq!(building.slot(FAN).await, None);
    assert_eq!(left(&stopped), []);
    // Those of the node itself were carried out and released.
    assert_eq!(building.released(), usize::try_from(MODES).unwrap());
}

/// The API hangs, so its step is given up. One of its requests waits in the line then. Others come free one after another
/// while the node releases the claims: at the first word of that, and with each look at the ledger.
#[tokio::test(start_paused = true)]
async fn what_waits_or_comes_free_of_an_api_that_was_given_up_writes_nothing_during_the_releases() {
    let building = Building::with_modes(MODES).await;
    let mut node = building.start("first").await;
    node.turn_on_the_fan().await;
    node.set(21.5).await;
    let hangs = node.node.parts.supervisor.put_in(Part::Api, Fault::Stall);
    until("the API hangs", || hangs.is_taken()).await;
    node.write_every_mode(&building);
    let late = node.handle_of_the_api();
    drop(late.write(request("waits", fan(), Value::Boolean(false))));
    let comes_free = move |number: usize| {
        if number <= LATE {
            let (key, degrees) = (format!("late-{number}"), Value::Number(25.0));
            drop(late.write(request(&key, setpoint(), degrees)));
        }
    };
    let (at_the_line, at_each_look) = (comes_free.clone(), comes_free);
    let _guard = on_each_line(move |line| {
        if line.contains("releasing every claim") {
            at_the_line(0);
        }
    });
    let ledger = &mut node.node.parts.authority.as_mut().unwrap().ledger;
    count(ledger, at_each_look);

    let stopped = node.node.stop().await;
    assert_eq!(stopped.steps[0], (Part::Api, StepEnd::TookTooLong));
    assert_eq!(left(&stopped), []);
    assert_eq!(building.slot(FAN).await, None);
    assert_eq!(building.slot(SETPOINT).await, None);
    let refused = building.refused();
    assert!(refused.len() > LATE, "{refused:?}");
    assert!(refused.iter().all(|row| row == REFUSED), "{refused:?}");
    // The fan, the setpoint and the modes. There is no other claim.
    let released = 2 + usize::try_from(MODES).unwrap();
    assert_eq!(building.released(), released);
    assert_eq!(building.ledger().len(), released + refused.len());
}

/// Nobody has asked for a stop yet, and the claims are still held.
#[tokio::test(start_paused = true)]
async fn an_api_that_ended_by_itself_commands_nothing_from_then_on_and_the_node_still_does() {
    for way in WAYS {
        let (building, mut node) = Building::with_node().await;
        node.turn_on_the_fan().await;
        let late = node.handle_of_the_api();
        let write = |key: &str, degrees| request(key, setpoint(), Value::Number(degrees));
        let before = late.write(write("before", 21.5)).await;
        assert_eq!(before.outcome, Outcome::Applied);
        take_away(Part::Api, way, &building, &mut node.node.parts).await;
        let why = timeout(3 * SECOND, node.node.until_it_is_to_stop()).await;
        assert!(matches!(why, Ok(Why::Ended(ended)) if ended.part == Part::Api));

        let refused = late.write(write("late", 25.0)).await;
        let is_over = |outcome: &Outcome| matches!(outcome, Outcome::Refused(why) if why.rule == Refusal::PartEnded);
        assert!(is_over(&refused.outcome), "{refused:?}");
        assert_eq!(building.slot(FAN).await, Some(ON));
        let own = node.write("own", setpoint(), Value::Number(22.0)).await;
        assert_eq!(own.outcome, Outcome::Applied);

        let stopped = node.node.stop().await;
        assert_eq!(left(&stopped), []);
        assert_eq!(building.refused(), [REFUSED]);
        assert_eq!(building.slot(SETPOINT).await, None);
    }
}
