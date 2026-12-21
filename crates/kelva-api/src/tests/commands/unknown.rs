//! Writes that failed, and writes of which nobody knows what came of them. Neither is ever told as a success, and
//! they are told apart.

use bacnet_types::primitives::PropertyValue;
use serde_json::json;
use tokio::time::sleep;

use super::*;

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_unknown_until_reading_the_claim_gives_the_outcome() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let answer = node.api.begin(request);
    building.until_sent(1).await;
    building.device.lose_answers();
    building.device.answer_truly();
    let answer = answer.await.unwrap();
    assert_eq!(answer.status, 504);
    assert_eq!(answer.problem(), says("outcome_unknown", "yes", "same_key"));
    // There is a claim to read. Nothing asks for the command again every second.
    assert_eq!(answer.header("retry-after"), None);
    let claim = answer.json()["claim"].clone();
    assert_eq!(claim["outcome"], json!({"is": "unknown"}));
    assert_eq!(claim["state"], json!({"is": "unconfirmed"}));
    assert_eq!(claim["sent_to_device"], "yes");
    assert_eq!(claim["read_back"], Json::Null);
    // The value is on the device, and the node does not know it. It says so for as long as that is so.
    assert_eq!(building.degrees().await, Some(21.0));
    sleep(60 * SECOND).await;
    let now = node.look_up(&claim).await;
    assert_eq!(now["outcome"], json!({"is": "unknown"}));
    let again = node.command(SETPOINT, "a", &to(21.0)).await;
    assert_eq!(again.problem(), says("outcome_unknown", "yes", "same_key"));
    assert_eq!(again.json()["claim"]["id"], claim["id"]);

    building.device.resume_answering();
    sleep(120 * SECOND).await;
    let now = node.look_up(&claim).await;
    assert_eq!(now["outcome"], json!({"is": "applied"}));
    assert_eq!(now["state"], json!({"is": "applied"}));
    assert_eq!(now["read_back"]["value"]["number"], 21.0);
    assert_eq!(building.sent(), (1, 0));
    // Now it is a success under the same key too.
    assert_eq!(node.set("a", 21.0).await["id"], claim["id"]);
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn the_key_of_an_unknown_write_that_is_ending_does_not_say_that_it_is_in_force() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let answer = node.api.begin(request);
    building.until_sent(1).await;
    building.device.lose_answers();
    building.device.answer_truly();
    let unknown = answer.await.unwrap().json();
    let detail = |problem: &Json| problem["detail"].as_str().unwrap().to_owned();
    assert!(detail(&unknown).contains("It counts as in force"));
    let released = node.release(&unknown["claim"]).await;
    assert_eq!(released.json()["state"]["is"], "ending");

    let again = node.command(SETPOINT, "a", &to(21.0)).await;
    assert_eq!(again.problem(), says("outcome_unknown", "yes", "same_key"));
    let again = again.json();
    assert_eq!(again["claim"]["state"]["is"], "ending");
    assert!(!detail(&again).contains("in force"), "{again}");
    assert!(detail(&again).contains("until it is over"), "{again}");
    building.device.resume_answering();
    sleep(120 * SECOND).await;
    let now = node.look_up(&unknown["claim"]).await;
    assert_eq!(now["state"]["is"], "over");
    assert_eq!(building.degrees().await, None);
}

#[tokio::test(start_paused = true)]
async fn a_write_that_never_landed_has_failed_and_is_no_refusal() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let answer = node.api.begin(request);
    building.until_sent(1).await;
    building.device.stop_answering();
    building.device.answer_truly();
    let answer = answer.await.unwrap();
    assert_eq!(answer.problem(), says("outcome_unknown", "yes", "same_key"));
    let claim = answer.json()["claim"].clone();
    // The simulated device took the write before it fell silent. With its slot emptied, the node finds what it
    // would find had the request been lost on its way.
    sleep(10 * SECOND).await;
    building.device.resume_answering();
    let empty = PropertyValue::Null;
    let written = building.device.write_slot(AIR_SETPOINT, 8, empty);
    written.await.unwrap();
    sleep(120 * SECOND).await;
    let now = node.look_up(&claim).await;
    assert_eq!(now["outcome"]["is"], "failed");
    assert_eq!(now["outcome"]["cause"], "write_not_confirmed");
    assert_eq!(now["state"]["is"], "over");
    let again = node.command(SETPOINT, "a", &to(21.0)).await;
    assert_eq!(again.status, 502);
    assert_eq!(
        again.problem(),
        says("write_not_confirmed", "yes", "new_key")
    );
    assert_eq!(again.json()["claim"], now);
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_slot_that_somebody_else_took_right_after_the_write_is_a_failure_with_its_own_code() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(FAN)), Some("a"), &turn(true));
    let answer = node.api.begin(request);
    building.until_sent(1).await;
    building.device.lose_answers();
    building.device.answer_truly();
    let claim = answer.await.unwrap().json()["claim"].clone();
    // A state is never what the device made of another one.
    let (point, off) = (Simulated::SupplyFanCommand, PropertyValue::Enumerated(0));
    building.device.write_slot(point, 8, off).await.unwrap();
    building.device.resume_answering();
    sleep(120 * SECOND).await;
    let now = node.look_up(&claim).await;
    assert_eq!(now["outcome"]["cause"], "replaced_by_another_writer");
    let again = node.command(FAN, "a", &turn(true)).await;
    assert_eq!(again.status, 502);
    let expected = says("replaced_by_another_writer", "yes", "new_key");
    assert_eq!(again.problem(), expected);
    assert_eq!(building.sent(), (1, 0));
}

/// The path is gone, as after a panic in it. The API goes on, and knows nothing of what is asked then.
#[tokio::test(start_paused = true)]
async fn without_the_command_path_nobody_knows_and_nothing_is_a_success() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    node.end_the_path().await;
    let ended = says("command_path_ended", "unknown", "same_key");
    // Memory still shows the claim open. Nobody keeps it, so a repeat is no success either.
    for answer in [
        node.command(SETPOINT, "b", &to(22.0)).await,
        node.command(SETPOINT, "a", &to(21.0)).await,
        node.release(&claim).await,
    ] {
        assert_eq!((answer.status, answer.problem()), (500, ended.clone()));
        // Nobody knows when the node starts again.
        assert_eq!(answer.header("retry-after"), None);
        let detail = answer.json()["detail"].as_str().unwrap().to_owned();
        assert!(detail.contains("releases nothing"), "{detail}");
    }
    assert_eq!(building.sent(), (1, 0));
    assert_eq!(
        node.look_up(&claim).await["state"],
        json!({"is": "applied"})
    );
}

#[tokio::test(start_paused = true)]
async fn without_the_command_path_only_a_claim_that_is_over_is_the_answer_to_its_release() {
    let (building, mut node) = Building::with_node().await;
    let over = node.command(FAN, "a", &turn(true)).await.json();
    assert_eq!(node.release(&over).await.status, 200);
    let ending = node.set("b", 21.0).await;
    building.device.stop_answering();
    let answer = node.release(&ending).await;
    assert_eq!(answer.json()["state"]["is"], "ending");
    node.end_the_path().await;
    let answer = node.release(&over).await;
    assert_eq!(answer.status, 200);
    let released = json!({"is": "over", "cause": "released"});
    assert_eq!(answer.json()["state"], released);

    // Nothing goes on with the other one until the node starts again.
    let ended = says("command_path_ended", "unknown", "same_key");
    for claim in [&ending, &json!({"id": nobodys_claim()})] {
        let answer = node.release(claim).await;
        assert_eq!((answer.status, answer.problem()), (500, ended.clone()));
    }
    assert_eq!(node.look_up(&ending).await["state"]["is"], "ending");
    // Nor does anybody know while the disk hangs.
    let _hanging = node.api.app.changes.hang().await;
    assert_eq!(node.release(&over).await.problem(), ended);
}

/// Nobody runs the command path of a site, so nothing is ever answered.
#[tokio::test(start_paused = true)]
async fn a_change_without_an_answer_is_cut_off_before_its_connection_is() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let limits = Limits::default();
    let began = tokio::time::Instant::now();
    let path = commands_of(point(COMMAND));
    let answer = api.post(&path, Some("a"), &turn(true)).await;
    assert_eq!(
        answer.problem(),
        says("outcome_unknown", "unknown", "same_key")
    );
    assert_eq!(began.elapsed().as_secs(), limits.change_time.as_secs());
    let longest = limits.head_time + limits.body_time + limits.turn_time + limits.change_time;
    assert!(longest < limits.request_time);

    let longest = limits.head_time + limits.body_time + limits.change_time + limits.store_time;
    assert!(longest < limits.request_time);
}

/// The release waits behind a command of which the device says nothing for long.
#[tokio::test(start_paused = true)]
async fn a_node_that_stops_tells_who_releases_that_nobody_knows_and_goes_on_releasing() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(2 * SECOND);
    let _command = node.command_by_another("b", true);
    sleep(SECOND / 10).await;
    let path = format!("{}/release", path_of(&claim));
    let request = post(&path, None, &json!({"by": "Ada"}));
    let answer = node.api.begin(request);
    sleep(SECOND / 10).await;
    let began = tokio::time::Instant::now();
    node.api.stop();
    let answer = answer.await.unwrap();
    assert_eq!(
        answer.problem(),
        says("outcome_unknown", "unknown", "same_key")
    );
    assert!(began.elapsed() < Limits::default().stop_time);
    building.device.answer_truly();
    sleep(20 * SECOND).await;
    assert_eq!(building.degrees().await, None);
}

/// Only the first has its turn when the node stops. The others are told that nothing was asked for them, and the
/// ledger never hears of them.
#[tokio::test(start_paused = true)]
async fn a_node_that_stops_hands_on_no_command_that_still_waits() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND);
    let mut commands: Vec<_> = (0..5)
        .map(|number| {
            let path = commands_of(point(FAN));
            let request = post(&path, Some(&format!("fan-{number}")), &turn(true));
            node.api.begin(request)
        })
        .collect();
    sleep(SECOND / 2).await;
    let began = tokio::time::Instant::now();
    node.api.stop();
    for waiting in commands.split_off(1) {
        let answer = waiting.await.unwrap();
        assert_eq!(
            answer.problem(),
            says("too_many_commands", "no", "same_key")
        );
        assert!(began.elapsed() < SECOND);
    }
    let first = commands.remove(0).await.unwrap();
    assert_eq!(first.problem()[0], "outcome_unknown");
    sleep(20 * SECOND).await;
    assert_eq!(building.rows(), ["applied"]);
}

/// Whoever serves the API may drop it, as when the node fails.
#[tokio::test(start_paused = true)]
async fn an_api_that_is_dropped_waits_for_nothing_and_the_write_goes_on() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let _answer = node.api.begin(request);
    sleep(SECOND / 2).await;
    let app = std::sync::Arc::clone(&node.api.app);
    let began = tokio::time::Instant::now();
    node.serve_with(Limits::default(), 30);
    app.changes.is_free().await;
    assert_eq!(began.elapsed().as_secs(), 0);
    building.device.answer_truly();
    sleep(10 * SECOND).await;
    assert_eq!(building.degrees().await, Some(21.0));
    assert_eq!(node.set("a", 21.0).await["outcome"]["is"], "applied");
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_node_that_stops_tells_its_callers_that_nobody_knows_and_goes_on_writing() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(2 * SECOND);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let answer = node.api.begin(request);
    sleep(SECOND).await;
    let began = tokio::time::Instant::now();
    node.api.stop();
    let answer = answer.await.unwrap();
    assert_eq!(
        answer.problem(),
        says("outcome_unknown", "unknown", "same_key")
    );
    // It is told in time, and nothing of the API waits for the command any more.
    assert!(began.elapsed() < Limits::default().stop_time);
    node.api.app.changes.is_free().await;
    assert!(began.elapsed() < Limits::default().stop_time);
    building.device.answer_truly();
    sleep(20 * SECOND).await;
    assert_eq!(building.degrees().await, Some(21.0));
}
