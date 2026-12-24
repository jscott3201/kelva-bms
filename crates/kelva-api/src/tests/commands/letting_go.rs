//! Releasing a claim. Nothing holds it back.

use kelva_base::supervision::Fence;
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
    // Another request under the key of an open claim is a new one too. Its repeat would be told its claim.
    for (key, body) in [("d", to(22.0)), ("a", to(22.0))] {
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

/// The node starts another one each time, as after a failure.
#[tokio::test(start_paused = true)]
async fn an_api_that_is_started_again_goes_on_with_the_count_and_takes_a_release() {
    let (_building, mut node) = Building::with_node().await;
    node.serve_with(Limits::default(), 2);
    let claim = node.set("a", 21.0).await;
    node.command(FAN, "b", &turn(true)).await;
    for _ in 0..3 {
        let fence = Fence::default();
        node.serve_for(&fence);
        let answer = node.command(SETPOINT, "c", &to(22.0)).await;
        assert_eq!(answer.code(), "too_many_commands");
        assert_eq!(node.release(&claim).await.status, 200);
    }
    sleep(60 * SECOND).await;
    let fence = Fence::default();
    node.serve_for(&fence);
    assert_eq!(node.set("c", 22.0).await["outcome"]["is"], "applied");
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

/// Commands wait for their turn in front of the command path, and it decides a release before it begins another.
#[tokio::test(start_paused = true)]
async fn a_release_is_over_long_before_the_commands_that_came_first_are() {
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

/// Others beside the API may ask the command path too, and fill its lines: one for the writes, one for the releases.
#[tokio::test(start_paused = true)]
async fn a_release_gets_through_full_lines() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(SECOND / 10);
    let mut others = vec![node.command_by_another("first", false)];
    sleep(SECOND / 100).await;
    let nobodys = nobodys_claim().parse().unwrap();
    for number in 0..64 {
        others.push(node.command_by_another(&format!("next-{number}"), false));
        others.push(node.release_by_another(nobodys));
    }
    let refused = node.command(FAN, "b", &turn(true)).await;
    assert_eq!(
        refused.problem(),
        says("too_many_waiting", "no", "same_key")
    );
    assert_eq!(refused.status, 503);
    assert!(refused.json().get("claim").is_none());
    let began = Instant::now();
    let answer = node.release(&claim).await;
    assert_eq!(answer.json()["state"]["is"], "over");
    assert!(began.elapsed() < 2 * SECOND);
    assert_eq!(building.degrees().await, None);
    for other in others {
        other.await.unwrap();
    }
}

/// The device has fallen silent, and many ask for the end of one claim before somebody asks for that of another.
#[tokio::test(start_paused = true)]
async fn however_many_release_each_is_told_the_truth_and_it_holds_after_a_restart() {
    let (building, mut node) = Building::with_node().await;
    let setpoint = node.set("a", 21.0).await;
    let fan = node.command(FAN, "b", &turn(true)).await.json();
    building.device.stop_answering();
    let release = |claim: &Json| {
        let path = format!("{}/release", path_of(claim));
        post(&path, None, &json!({"by": "Ada"}))
    };
    let began = Instant::now();
    let mut answers = Vec::new();
    for claim in std::iter::repeat_n(&fan, 20).chain([&setpoint]) {
        answers.push((claim, node.api.begin(release(claim))));
    }
    for (claim, answer) in answers {
        let answer = answer.await.unwrap();
        assert_eq!(answer.status, 200);
        let ending = answer.json();
        assert_eq!(ending["id"], claim["id"]);
        assert_eq!(ending["state"]["is"], "ending");
        assert_eq!(ending["ending"]["cause"], RELEASED);
        assert_eq!(ending["is_recorded"], true);
    }
    let took = began.elapsed();
    assert!(took < 10 * SECOND, "{took:?}");
    assert_eq!(building.degrees().await, Some(21.0));

    node.crash().await;
    let mut node = building.start(settings()).await;
    for claim in [&setpoint, &fan] {
        let ending = node.look_up(claim).await;
        assert_eq!(ending["state"]["is"], "ending");
        assert_eq!(ending["ending"]["cause"], RELEASED);
    }
    building.device.resume_answering();
    sleep(120 * SECOND).await;
    for claim in [&setpoint, &fan] {
        let over = node.look_up(claim).await;
        assert_eq!(over["state"], json!({"is": "over", "cause": RELEASED}));
    }
    assert_eq!(building.degrees().await, None);
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, None);
}

/// The end was decided, and the one who asked never hears of it.
#[tokio::test(start_paused = true)]
async fn a_release_without_an_answer_is_looked_up_before_anybody_is_told_that_nobody_knows() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    let over = node.command(FAN, "b", &turn(true)).await.json();
    assert_eq!(node.release(&over).await.status, 200);
    building.device.stop_answering();
    let path = format!("{}/release", path_of(&claim));
    let began = Instant::now();
    let answer = node.api.begin(post(&path, None, &json!({"by": "Ada"})));
    while node.look_up(&claim).await["state"]["is"] != "ending" {
        sleep(SECOND / 100).await;
    }
    node.hang_the_path();
    let answer = answer.await.unwrap();
    assert_eq!(began.elapsed().as_secs(), 30);
    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["state"]["is"], "ending");
    // So is one that was over before.
    let answer = node.release(&over).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["state"]["cause"], RELEASED);
}

#[tokio::test(start_paused = true)]
async fn a_release_that_nobody_has_decided_is_unknown_and_can_be_asked_for_again() {
    let (_building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    let over = node.command(FAN, "b", &turn(true)).await.json();
    assert_eq!(node.release(&over).await.status, 200);
    node.hang_the_path();
    let began = Instant::now();
    let answer = node.release(&claim).await;
    assert_eq!(began.elapsed().as_secs(), 30);
    assert_eq!(
        answer.problem(),
        says("outcome_unknown", "unknown", "same_key")
    );
    assert_eq!(answer.header("retry-after"), Some("1"));
    assert_eq!(
        node.look_up(&claim).await["state"],
        json!({"is": "applied"})
    );

    // Nobody can look up the other one while the disk hangs too, and a node that stops says so in time.
    let _hanging = node.api.app.changes.hang().await;
    let path = format!("{}/release", path_of(&over));
    let answer = node.api.begin(post(&path, None, &json!({"by": "Ada"})));
    sleep(SECOND / 10).await;
    let began = Instant::now();
    node.api.stop();
    let answer = answer.await.unwrap();
    assert!(began.elapsed() < Limits::default().stop_time);
    assert_eq!(
        answer.problem(),
        says("outcome_unknown", "unknown", "same_key")
    );
}

#[tokio::test(start_paused = true)]
async fn the_release_of_a_claim_that_a_later_one_replaced_leaves_the_later_one() {
    let (building, mut node) = Building::with_node().await;
    let earlier = node.set("a", 21.0).await;
    let later = node.set("b", 22.0).await;
    assert_eq!(later["replaces"], earlier["id"]);
    let answer = node.release(&earlier).await;
    assert_eq!(answer.status, 200);
    let replaced = json!({"is": "over", "cause": "replaced"});
    assert_eq!(answer.json()["state"], replaced);
    assert_eq!(building.degrees().await, Some(22.0));
    assert_eq!(building.sent(), (2, 0));
}
