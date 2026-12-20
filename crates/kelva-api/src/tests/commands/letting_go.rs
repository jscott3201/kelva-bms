//! Releasing a claim. Nothing holds it back.

use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::time::{Instant, sleep};

use super::*;

const RELEASED: &str = "released";

#[tokio::test(start_paused = true)]
async fn a_release_empties_the_slot_and_can_be_asked_for_again() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    let answer = node.release(&claim).await;
    assert_eq!(answer.status, 200);
    assert_eq!(building.degrees().await, None);
    let over = answer.json();
    assert_eq!(over["state"], json!({"is": "over", "cause": RELEASED}));
    assert_eq!(over["outcome"], json!({"is": "applied"}));
    let ada = json!({"kind": "person_as_named", "name": {"untrusted": "Ada", "is_cut": null}});
    assert_eq!(over["ending"]["by"], ada);
    assert_eq!(over["ending"]["cause"], RELEASED);
    assert_eq!(over["ending"]["reason"], Json::Null);
    let again = node.release(&claim).await;
    assert_eq!((again.status, again.json()), (200, over));
    assert_eq!(building.sent(), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn no_release_is_refused_for_its_reason_or_its_key() {
    let (building, mut node) = Building::with_node().await;
    let long = "r".repeat(1000);
    for (number, reason) in ["", " ", "a\nb", "\u{202E}", &long].into_iter().enumerate() {
        let claim = node.set(&format!("a-{number}"), 21.0).await;
        let path = format!("{}/release", path_of(&claim));
        let body = json!({"by": "Ada", "reason": reason});
        // A key that could be none for a command, as a client may send with everything that it posts.
        let answer = node.api.post(&path, Some("not one"), &body).await;
        assert_eq!(answer.status, 200, "{reason:?}");
        assert_eq!(building.degrees().await, None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_release_that_the_device_does_not_answer_is_a_success_that_is_not_over() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.stop_answering();
    let answer = node.release(&claim).await;
    assert_eq!(answer.status, 200);
    let ending = answer.json();
    assert_eq!(
        ending["state"],
        json!({"is": "ending", "is_abandoned": false})
    );
    assert_eq!(ending["ending"]["cause"], RELEASED);
    assert_eq!(ending["over_at"], Json::Null);
    assert_eq!(building.degrees().await, Some(21.0));
    building.device.resume_answering();
    sleep(120 * SECOND).await;
    let over = node.look_up(&claim).await;
    assert_eq!(over["state"], json!({"is": "over", "cause": RELEASED}));
    assert_eq!(building.degrees().await, None);
}

#[tokio::test(start_paused = true)]
async fn commands_have_a_limit_and_releases_have_none() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 3);
    let began = Instant::now();
    let setpoint = node.set("a", 21.0).await;
    let fan = node.command(FAN, "b", &turn(true)).await.json();
    // One that is refused makes a row too, so it counts.
    let refused = node.command(AIR, "c", &to(21.0)).await;
    assert_eq!(refused.code(), "point_not_allowed");
    for (key, body) in [("d", to(22.0)), ("a", to(21.0))] {
        let answer = node.command(SETPOINT, key, &body).await;
        assert_eq!(answer.status, 429);
        assert_eq!(
            answer.problem(),
            says("too_many_commands", "no", "same_key")
        );
        let wait = answer.json()["retry_after_s"].as_u64().unwrap();
        let left = 60 - began.elapsed().as_secs();
        assert!((left - 1..=left + 1).contains(&wait), "{wait} {left}");
    }
    // Nothing of those is in the ledger, and everything else goes on.
    assert_eq!(building.rows().len(), 3);
    for _ in 0..10 {
        for claim in [&setpoint, &fan] {
            assert_eq!(node.look_up(claim).await["id"], claim["id"]);
            assert_eq!(node.release(claim).await.status, 200);
        }
    }
    assert_eq!(building.sent(), (2, 2));
    // The wait that the node names is enough.
    let answer = node.command(SETPOINT, "d", &to(22.0)).await;
    let wait = answer.json()["retry_after_s"].as_u64().unwrap();
    sleep(u32::try_from(wait).unwrap() * SECOND).await;
    assert_eq!(node.set("d", 22.0).await["outcome"]["is"], "applied");
}

#[tokio::test(start_paused = true)]
async fn a_command_over_the_limit_is_told_at_once_and_waits_for_no_turn() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 1);
    building.device.answer_after(2 * SECOND);
    let request = post(&commands_of(point(SETPOINT)), Some("a"), &to(21.0));
    let first = node.api.begin(request);
    sleep(SECOND / 10).await;
    let began = Instant::now();
    let answer = node.command(FAN, "b", &turn(true)).await;
    assert_eq!(answer.code(), "too_many_commands");
    assert!(began.elapsed() < SECOND / 10);
    building.device.answer_truly();
    assert_eq!(first.await.unwrap().status, 200);
}

#[tokio::test(start_paused = true)]
async fn commands_that_wait_for_their_turn_together_keep_to_the_limit_too() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 2);
    building.device.answer_after(SECOND / 10);
    // Each of them comes while there is room for two.
    let mut commands = Vec::new();
    for number in 0..5 {
        let path = commands_of(point(FAN));
        let request = post(&path, Some(&format!("fan-{number}")), &turn(true));
        commands.push(node.api.begin(request));
    }
    let mut refused = 0;
    for command in commands {
        let answer = command.await.unwrap();
        if answer.status != 200 {
            assert_eq!(answer.code(), "too_many_commands");
            refused += 1;
        }
    }
    assert_eq!(refused, 3);
    assert_eq!(building.rows().len(), 2);
}

/// Each command that waits holds a connection, and all of them come at once.
#[tokio::test(start_paused = true)]
async fn commands_that_wait_leave_connections_for_a_release() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 1000);
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(SECOND / 2);
    let began = Instant::now();
    let connections = Limits::default().connections;
    let commands: Vec<_> = (0..connections)
        .map(|number| {
            let path = commands_of(point(FAN));
            let request = post(&path, Some(&format!("fan-{number}")), &turn(true));
            node.api.begin(request)
        })
        .collect();
    sleep(SECOND / 10).await;
    // One is on its way to the device, and eight wait. The others hold nothing any more.
    let (told, waiting): (Vec<_>, Vec<_>) = commands
        .into_iter()
        .partition(|command| command.is_finished());
    assert_eq!(waiting.len(), 9);
    for answer in told {
        let answer = answer.await.unwrap();
        let expected = says("too_many_commands", "no", "same_key");
        assert_eq!(answer.problem(), expected);
    }
    let answer = node.release(&claim).await;
    assert_eq!(answer.json()["state"]["is"], "over");
    assert!(began.elapsed() < 5 * SECOND);
    // Those that got no turn are not in the ledger, and there is room again.
    building.device.answer_truly();
    for answer in waiting {
        answer.await.unwrap();
    }
    assert!(building.rows().len() <= 10);
    let answer = node.command(AIR, "later", &to(21.0)).await;
    assert_eq!(answer.code(), "point_not_allowed");
}

#[tokio::test(start_paused = true)]
async fn a_release_works_while_the_ledger_takes_no_write() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.take_file_away(true);
    let refused = node.command(FAN, "b", &turn(true)).await;
    assert_eq!(refused.code(), "storage_failed");
    let answer = node.release(&claim).await;
    assert_eq!(answer.status, 200);
    let over = answer.json();
    assert_eq!(over["state"], json!({"is": "over", "cause": RELEASED}));
    assert_eq!(over["is_recorded"], false);
    assert_eq!(building.degrees().await, None);
    assert_eq!(node.look_up(&claim).await["is_recorded"], false);
    building.take_file_away(false);
    sleep(60 * SECOND).await;
    assert_eq!(node.look_up(&claim).await["is_recorded"], true);
}

/// Every command waits for its turn in front of the command path, so a release stands behind one at most.
#[tokio::test(start_paused = true)]
async fn a_release_waits_for_one_command_at_most() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 11);
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(SECOND / 2);
    let commands: Vec<_> = (0..10)
        .map(|number| {
            let path = commands_of(point(FAN));
            let body = turn(number % 2 == 0);
            let request = post(&path, Some(&format!("fan-{number}")), &body);
            node.api.begin(request)
        })
        .collect();
    sleep(SECOND / 10).await;
    let began = Instant::now();
    let answer = node.release(&claim).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["state"]["is"], "over");
    let waited = began.elapsed();
    let mut answers = Vec::new();
    for command in commands {
        let answer = command.await.unwrap();
        answers.push(match answer.status {
            200 => "done".to_owned(),
            _ => answer.code(),
        });
    }
    let all = began.elapsed();
    assert!(waited < 5 * SECOND, "{waited:?} of {all:?}");
    let done = answers.iter().filter(|answer| *answer == "done").count();
    // One command and the release were done by then. Those that got no turn in time were never asked for.
    assert!((1..10).contains(&done), "{answers:?}");
    let others = answers.iter().filter(|answer| *answer != "done");
    assert!({ others }.all(|answer| answer == "too_many_commands"));
    assert_eq!(building.rows().len(), 1 + done);
    // Nor do they count for the minute: with the first one of all they would be eleven.
    for number in done + 1..11 {
        let answer = node
            .command(AIR, &format!("more-{number}"), &to(21.0))
            .await;
        assert_eq!(answer.code(), "point_not_allowed");
    }
    let answer = node.command(AIR, "last", &to(21.0)).await;
    assert_eq!(answer.code(), "too_many_commands");
}

/// The turn of a command ends with it, and not with its caller.
#[tokio::test(start_paused = true)]
async fn callers_that_hang_up_leave_no_line_before_a_release() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(SECOND / 2);
    for number in 0..10 {
        let path = commands_of(point(FAN));
        let request = post(&path, Some(&format!("fan-{number}")), &turn(true));
        let mut connection = node.api.connect(1 << 16);
        connection.write_all(request.as_bytes()).await.unwrap();
        sleep(SECOND / 50).await;
        drop(connection);
    }
    let began = Instant::now();
    let answer = node.release(&claim).await;
    assert_eq!(answer.json()["state"]["is"], "over");
    let waited = began.elapsed();
    assert!(waited < 5 * SECOND, "{waited:?}");
    // The first of them had its turn. The others were gone before theirs, and the ledger never heard of them.
    sleep(20 * SECOND).await;
    assert_eq!(building.rows().len(), 2);
}

/// Others beside the API may ask the command path too, and fill its line.
#[tokio::test(start_paused = true)]
async fn a_release_gets_through_a_full_line() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(SECOND / 10);
    let id = claim["id"].as_str().unwrap().parse().unwrap();
    // Each of them asks the ledger and no device.
    let first = node.command_by_another("first", false);
    sleep(SECOND / 100).await;
    let line: Vec<_> = (0..64).map(|_| node.release_by_another(id)).collect();
    let refused = node.command(FAN, "b", &turn(true)).await;
    assert_eq!(
        refused.problem(),
        says("too_many_waiting", "no", "same_key")
    );
    assert_eq!(refused.status, 503);
    assert!(refused.json().get("claim").is_none());
    let answer = node.release(&claim).await;
    assert_eq!(answer.status, 200);
    first.await.unwrap();
    for other in line {
        other.await.unwrap();
    }
    assert_eq!(building.degrees().await, None);
}
