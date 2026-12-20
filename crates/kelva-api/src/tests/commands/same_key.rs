//! The same key never makes a second write, whatever happened to the first request.

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::time::sleep;

use super::*;

#[tokio::test(start_paused = true)]
async fn the_same_post_twice_gives_one_claim_and_one_write() {
    let (building, mut node) = Building::with_node().await;
    let first = node.set("a", 21.0).await;
    let again = node.set("a", 21.0).await;
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["outcome"], json!({"is": "applied"}));
    assert_eq!(building.rows().len(), 1);
    assert_eq!(building.sent(), (1, 0));
    // It stays so when the claim is over: the answer says how it stands now, and nothing is written again.
    node.release(&first).await;
    let again = node.set("a", 21.0).await;
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["state"], json!({"is": "over", "cause": "released"}));
    assert_eq!(building.degrees().await, None);
    assert_eq!(building.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn the_key_with_another_body_is_refused() {
    let (building, mut node) = Building::with_node().await;
    node.set("a", 21.0).await;
    for (number, body) in [
        (SETPOINT, to(22.0)),
        (SETPOINT, with(to(21.0), "/by", json!("Grace"))),
        (SETPOINT, with(to(21.0), "/reason", json!("Another one"))),
        (SETPOINT, with(to(21.0), "/ends", json!({"after_ms": 1000}))),
        (FAN, turn(true)),
    ] {
        let answer = node.command(number, "a", &body).await;
        assert_eq!(answer.status, 422);
        let expected = says("key_of_another_request", "no", "new_key");
        assert_eq!(answer.problem(), expected, "{body}");
        // `no` is for the request that was refused. The first one with the key did send its value.
        let detail = answer.json()["detail"].as_str().unwrap().to_owned();
        assert!(detail.contains("may have sent its value"), "{detail}");
    }
    assert_eq!(building.degrees().await, Some(21.0));
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn two_at_the_same_moment_are_one() {
    let (building, mut node) = Building::with_node().await;
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let all: Vec<_> = (0..5).map(|_| node.api.begin(request.clone())).collect();
    let mut ids = Vec::new();
    for answer in all {
        let answer = answer.await.unwrap();
        assert_eq!(answer.status, 200);
        ids.push(answer.json()["id"].clone());
    }
    ids.dedup();
    assert_eq!(ids.len(), 1);
    assert_eq!(building.rows().len(), 1);
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_hangs_up_does_not_stop_its_write_and_can_ask_for_it() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let mut connection = node.api.connect(1 << 16);
    connection.write_all(request.as_bytes()).await.unwrap();
    // The device has not even been asked what is in the slot yet.
    sleep(SECOND / 4).await;
    assert_eq!(building.sent(), (0, 0));
    drop(connection);
    node.api.until_all_connections_ended().await;
    sleep(5 * SECOND).await;
    assert_eq!(building.degrees().await, Some(21.0));
    assert_eq!(building.rows(), ["applied"]);
    let claim = node.set("a", 21.0).await;
    assert_eq!(claim["outcome"], json!({"is": "applied"}));
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_caller_that_got_no_answer_in_time_can_ask_again() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND);
    let limits = Limits {
        change_time: SECOND / 2,
        ..Limits::default()
    };
    node.serve_with(limits, 30);
    let cut_off = node.command(SETPOINT, "a", &to(21.0)).await;
    assert_eq!(cut_off.status, 504);
    let expected = says("outcome_unknown", "unknown", "same_key");
    assert_eq!(cut_off.problem(), expected);
    assert!(cut_off.json().get("claim").is_none());
    // It went on, and is written once.
    sleep(5 * SECOND).await;
    let claim = node.set("a", 21.0).await;
    assert_eq!(claim["outcome"], json!({"is": "applied"}));
    assert_eq!(building.rows().len(), 1);
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_restart_of_the_node_keeps_the_key() {
    let (building, mut node) = Building::with_node().await;
    let first = node.set("a", 21.0).await;
    let refused = node.command(AIR, "b", &to(21.0)).await.json();
    node.crash().await;
    let mut node = building.start(settings()).await;
    let again = node.set("a", 21.0).await;
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["state"], json!({"is": "applied"}));
    let again = node.command(AIR, "b", &to(21.0)).await.json();
    assert_eq!(again["claim"]["id"], refused["claim"]["id"]);
    node.crash().await;

    // After a reboot of the machine nobody can tell by the boot clock how long it lasts.
    let mut node = building.start(after_a_reboot()).await;
    let again = node.set("a", 21.0).await;
    assert_eq!(again["id"], first["id"]);
    assert_eq!(building.rows().len(), 2);
    assert_eq!(building.sent().0, 1);
}

#[tokio::test(start_paused = true)]
async fn a_node_that_dies_in_the_middle_of_a_write_says_afterwards_what_came_of_it() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let answer = node.api.begin(request);
    building.until_sent(1).await;
    node.crash().await;
    building.device.answer_truly();
    // The command path was gone before it knew more.
    let answer = answer.await.unwrap();
    let expected = says("command_path_ended", "unknown", "same_key");
    assert_eq!(answer.problem(), expected);

    let mut node = building.start(settings()).await;
    let claim = node.set("a", 21.0).await;
    assert_eq!(claim["outcome"], json!({"is": "applied"}));
    assert_eq!(claim["sent_to_device"], "unknown");
    assert_eq!(building.rows(), ["applied"]);
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_command_needs_one_key_that_can_be_one() {
    let (building, mut node) = Building::with_node().await;
    let right = post(&commands_of(point(FAN)), Some("a"), &turn(true));
    let long = format!("Idempotency-Key: {}\r\n", "k".repeat(129));
    for lines in [
        "",
        "Idempotency-Key: \r\n",
        "Idempotency-Key: a b\r\n",
        "Idempotency-Key: é\r\n",
        "Idempotency-Key: a\r\nIdempotency-Key: a\r\n",
        "Idempotency-Key: a\r\nidempotency-key: b\r\n",
        &long,
    ] {
        let request = right.replace("Idempotency-Key: a\r\n", lines);
        let answer = node.api.send(request).await;
        let code = answer.code();
        assert_eq!(
            (answer.status, &*code),
            (400, "invalid_idempotency_key"),
            "{lines}"
        );
    }
    assert_eq!(building.rows().len(), 0);
    let longest = "k".repeat(128);
    let answer = node.command(FAN, &longest, &turn(true)).await;
    assert_eq!(answer.status, 200);
}
