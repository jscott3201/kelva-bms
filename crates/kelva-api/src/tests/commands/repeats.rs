//! A repeat of a command whose claim is open is told that claim at once: it waits for no turn, counts for no minute,
//! and nothing is sent for it. Only the same request under the same key is. Anything else goes the way of every
//! command: a new key, another request under the key of an open claim, and the key of a claim that is over.

use std::sync::Arc;

use kelva_drivers::bacnet::Limits as DriverLimits;
use kelva_points::command::ClaimState;
use serde_json::{Value as Json, json};
use tokio::time::{Instant, sleep};

use super::*;

/// A node whose driver waits for a device that answers after 20 seconds, and such a device.
async fn with_a_device_that_answers_after_20_s() -> (Building, Node) {
    let mut building = Building::new().await;
    building.driver = DriverLimits {
        request_timeout: 25 * SECOND,
        longest_call: 60 * SECOND,
        ..DriverLimits::default()
    };
    let node = building.start(settings()).await;
    building.device.answer_after(20 * SECOND);
    (building, node)
}

/// Waits until the claim of the one command under way is stored, and its device has not answered yet.
async fn until_pending(node: &Node) {
    let is_pending = || {
        let open = node.commands.open_claims();
        open.iter().any(|claim| claim.state == ClaimState::Pending)
    };
    for _ in 0..200 {
        if is_pending() {
            return;
        }
        sleep(SECOND / 20).await;
    }
    panic!("no claim is pending");
}

/// Waits until the claim says what came of its write.
async fn until_applied(node: &mut Node, claim: &Json) {
    for _ in 0..300 {
        if node.look_up(claim).await["outcome"]["is"] == "applied" {
            return;
        }
        sleep(SECOND).await;
    }
    panic!("the claim never applied");
}

#[tokio::test(start_paused = true)]
async fn a_device_that_answers_after_20_s_lets_a_repeat_get_the_open_claim_while_the_first_holds_the_turn()
 {
    let (building, mut node) = with_a_device_that_answers_after_20_s().await;
    let began = Instant::now();
    let first = node
        .api
        .begin(post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0)));
    sleep(8 * SECOND).await;
    // The turn is held: a new key waits for it, and gets none.
    let new = node
        .api
        .begin(post(&commands_of(point(FAN)), Some("b"), &turn(true)));
    let asked = Instant::now();
    let repeat = node.command(SETPOINT, "a", &to(21.0)).await;
    assert!(asked.elapsed() < SECOND / 10, "{:?}", asked.elapsed());
    // It is no success: nobody knows yet what came of the write.
    assert_eq!(repeat.status, 504);
    let expected = says("outcome_unknown", "unknown", "same_key");
    assert_eq!(repeat.problem(), expected);
    let claim = repeat.json()["claim"].clone();
    assert_eq!(claim["outcome"], json!({"is": "unknown"}));
    assert_eq!(claim["state"], json!({"is": "pending"}));
    assert_eq!(claim["sent_to_device"], "unknown");

    let new = new.await.unwrap();
    assert_eq!(new.problem(), says("too_many_commands", "no", "same_key"));
    assert!(
        new.json()["detail"]
            .as_str()
            .unwrap()
            .contains("takes long")
    );
    let first = first.await.unwrap();
    assert_eq!(began.elapsed().as_secs(), 30);
    assert_eq!(first.problem(), expected);
    assert!(first.json().get("claim").is_none());
    // The device sees one write, and the claim says in the end what came of it.
    until_applied(&mut node, &claim).await;
    let again = node.set("a", 21.0).await;
    assert_eq!(again["id"], claim["id"]);
    assert_eq!(building.rows(), ["applied"]);
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_minute_used_up_by_other_keys_still_lets_a_repeat_get_its_open_claim() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 2);
    let setpoint = node.set("a", 21.0).await;
    let fan = node.command(FAN, "b", &turn(true)).await.json();
    let full = says("too_many_commands", "no", "same_key");
    assert_eq!(node.command(FAN, "c", &turn(false)).await.problem(), full);
    for _ in 0..10 {
        assert_eq!(node.set("a", 21.0).await["id"], setpoint["id"]);
        let again = node.command(FAN, "b", &turn(true)).await;
        assert_eq!((again.status, &again.json()["id"]), (200, &fan["id"]));
    }
    // None of those counted, and a new key is still refused. So is another request under the key of an open
    // claim: it is a new request, and it counts.
    assert_eq!(node.command(FAN, "c", &turn(false)).await.problem(), full);
    assert_eq!(node.command(SETPOINT, "a", &to(22.0)).await.problem(), full);
    assert_eq!(building.rows().len(), 2);
    assert_eq!(building.sent(), (2, 0));
}

#[tokio::test(start_paused = true)]
async fn another_value_under_the_key_of_an_open_claim_is_refused_and_recorded_with_a_claim_of_its_own()
 {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 2);
    let first = node.set("a", 21.0).await;
    let other = node.command(SETPOINT, "a", &to(22.0)).await;
    assert_eq!(other.status, 422);
    let expected = says("key_of_another_request", "no", "new_key");
    assert_eq!(other.problem(), expected);
    let refused = other.json()["claim"].clone();
    assert_ne!(refused["id"], first["id"]);
    assert_eq!(refused["state"], json!({"is": "refused"}));
    assert_eq!(node.look_up(&refused).await["id"], refused["id"]);
    assert_eq!(building.rows(), ["applied", "refused"]);
    // It counted for the minute.
    let full = says("too_many_commands", "no", "same_key");
    assert_eq!(node.command(FAN, "b", &turn(true)).await.problem(), full);
    assert_eq!(building.degrees().await, Some(21.0));
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn another_value_under_the_key_of_a_claim_whose_device_is_slow_waits_for_the_turn_and_counts()
{
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 2);
    building.device.answer_after(SECOND / 2);
    let first = node
        .api
        .begin(post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0)));
    until_pending(&node).await;
    let asked = Instant::now();
    let other = node.command(SETPOINT, "a", &to(22.0)).await;
    // It had its turn after the first: the device took a while to answer that one.
    assert!(asked.elapsed() >= SECOND / 2, "{:?}", asked.elapsed());
    let first = first.await.unwrap().json();
    assert_eq!(first["outcome"], json!({"is": "applied"}));
    let expected = says("key_of_another_request", "no", "new_key");
    assert_eq!(other.problem(), expected);
    assert_ne!(other.json()["claim"]["id"], first["id"]);
    let full = says("too_many_commands", "no", "same_key");
    assert_eq!(node.command(FAN, "b", &turn(true)).await.problem(), full);
    assert_eq!(building.rows(), ["applied", "refused"]);
    assert_eq!(building.degrees().await, Some(21.0));
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_the_ledger_answers_for_a_closed_claim_and_memory_for_an_open_one() {
    let (building, mut node) = Building::with_node().await;
    let over = node.set("a", 21.0).await;
    let over = node.release(&over).await.json();
    let released = json!({"is": "over", "cause": "released"});
    assert_eq!(over["state"], released);
    let open = node.command(FAN, "b", &turn(true)).await.json();
    node.crash().await;

    let mut node = building.start(settings()).await;
    node.serve_with(Limits::default(), 1);
    // The open claim was taken up at the start.
    for _ in 0..3 {
        let again = node.command(FAN, "b", &turn(true)).await;
        assert_eq!((again.status, &again.json()["id"]), (200, &open["id"]));
    }
    // The one that is over is found by its key as before: it waits for the turn and counts.
    let again = node.command(SETPOINT, "a", &to(21.0)).await.json();
    assert_eq!((&again["id"], &again["state"]), (&over["id"], &released));
    let full = says("too_many_commands", "no", "same_key");
    assert_eq!(node.command(SETPOINT, "a", &to(21.0)).await.problem(), full);
    assert_eq!(building.rows().len(), 2);
    assert_eq!(building.sent(), (2, 1));
}

/// Nothing waits for a repeat, so it is told its claim also when the node stops and takes no command.
#[tokio::test(start_paused = true)]
async fn a_repeat_is_told_its_open_claim_while_the_node_stops() {
    let (building, node) = Building::with_node().await;
    building.device.answer_after(2 * SECOND);
    let app = Arc::clone(&node.api.app);
    let first = {
        let app = Arc::clone(&app);
        tokio::spawn(async move { drop(app.changes.write(fan_by_grace("a", true)).await) })
    };
    until_pending(&node).await;
    node.api.stop();
    let problem = |answer: Result<_, crate::problem::Problem>| {
        let problem = answer.err().unwrap().to_json();
        serde_json::from_slice::<Json>(&problem).unwrap()
    };
    let asked = Instant::now();
    let new = problem(app.changes.write(fan_by_grace("b", true)).await);
    assert_eq!(new["code"], "too_many_commands");
    let repeat = problem(app.changes.write(fan_by_grace("a", true)).await);
    assert!(asked.elapsed() < SECOND / 10, "{:?}", asked.elapsed());
    assert_eq!(repeat["code"], "outcome_unknown");
    assert_eq!(repeat["claim"]["state"], json!({"is": "pending"}));
    // The write goes on, once. Its own caller may be told that nobody knows by then.
    building.device.answer_truly();
    first.await.unwrap();
    sleep(5 * SECOND).await;
    assert_eq!(building.rows(), ["applied"]);
    assert_eq!(building.sent(), (1, 0));
}
