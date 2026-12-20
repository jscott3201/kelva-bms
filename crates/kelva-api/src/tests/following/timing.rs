//! When a thing is said, and of which moment it is.

use std::time::Duration;

use kelva_points::sample::Value;
use serde_json::{Value as Json, json};
use tokio::time::{Instant, sleep};

use super::going_on::{ids, with_many_events};
use super::shown;
use super::store::{listen, next_of, numbers, of_events};
use crate::limits::Limits;
use crate::tests::support::*;

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

#[tokio::test(start_paused = true)]
async fn a_message_has_the_time_of_the_reading_and_not_of_the_sending() {
    let site = Site::new();
    let api = Api::new(&site);
    site.take(STATUS, Value::Boolean(true));
    sleep(Duration::from_millis(500)).await;
    // The points were read half a second ago. By the clock of the site a second has gone by since.
    site.clock.advance(seconds(1));
    let mut tap = Tap::open(&api, None).await;
    let snapshot = tap.expect("snapshot").await;
    let read_at = "2027-01-15T08:00:00.000000Z";
    assert_eq!(snapshot["at"], read_at);
    let state = &shown(&snapshot, STATUS).unwrap()["state"];
    assert_eq!(state["age_ms"], 0);

    // The same for what changed, when the client takes the message before it only later.
    sleep(seconds(2)).await;
    site.take(STATUS, Value::Boolean(false));
    sleep(seconds(1)).await;
    let mut slow = Tap::open(&api, None).await;
    sleep(seconds(1)).await;
    site.take(STATUS, Value::Boolean(true));
    sleep(seconds(1)).await;
    site.clock.advance(seconds(1));
    slow.expect("snapshot").await;
    let changes = slow.expect("changes").await;
    let read_at = "2027-01-15T08:00:01.000000Z";
    assert_eq!(changes["at"], read_at);
    let point = shown(&changes, STATUS).unwrap();
    assert_eq!(point["at"], read_at);
    assert_eq!(point["state"]["value"]["boolean"], true);
    assert_eq!(point["state"]["age_ms"], 0);
}

#[tokio::test(start_paused = true)]
async fn what_to_say_is_worked_out_when_the_client_is_ready_and_not_before() {
    let site = Site::new();
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    for number in 1..=8 {
        sleep(seconds(1)).await;
        site.clock.advance(seconds(1));
        site.take(COUNTER, Value::Number(f64::from(number)));
    }
    sleep(seconds(1)).await;
    // The first message has waited since the beginning. The next one is of now, and none is of between.
    let snapshot = tap.expect("snapshot").await;
    assert_eq!(snapshot["at"], "2027-01-15T08:00:00.000000Z");
    let changes = tap.expect("changes").await;
    assert_eq!(changes["at"], "2027-01-15T08:00:08.000000Z");
    let state = &shown(&changes, COUNTER).unwrap()["state"];
    assert_eq!(state["value"]["number"], 8.0);
}

#[tokio::test(start_paused = true)]
async fn one_that_was_busy_for_long_is_not_told_that_the_points_are_not_read() {
    let site = Site::new();
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    let longest = Limits::default().slow_reader - Duration::from_millis(500);
    assert!(longest > Limits::default().silent_after);
    for number in 1..=10 {
        sleep(longest).await;
        site.take(COUNTER, Value::Number(f64::from(number)));
        for said in tap.next_all().await.unwrap() {
            assert_ne!(said.event, "closing", "{said}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn one_that_was_stuck_once_and_reads_everything_since_goes_on() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let host = format!("localhost:{PORT}");
    // Room for one change on the way, and not for many.
    let mut follower = Follower::new(api.connect(1_500), &host, None).await;
    follower.expect("snapshot").await;
    let mut last = 0.0;
    for number in 1..=60 {
        let number = f64::from(number);
        site.take(COUNTER, Value::Number(number));
        sleep(seconds(1)).await;
        while number > 8.0 && last < number {
            let said = follower.next().await.unwrap();
            assert_ne!(said.event, "closing", "{said}");
            if said.event == "changes" {
                let point = shown(&said.data, COUNTER).unwrap();
                last = point["state"]["value"]["number"].as_f64().unwrap();
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn one_that_was_stuck_and_reads_again_has_all_the_time_again() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let host = format!("localhost:{PORT}");
    let mut follower = Follower::new(api.connect(512), &host, None).await;
    let pause = Limits::default().slow_reader * 7 / 10;
    let until = Instant::now() + seconds(120);
    let mut number = 0.0;
    while Instant::now() < until {
        // Its buffer is full after the first message of these.
        for _ in 0..7 {
            number += 1.0;
            site.take(COUNTER, Value::Number(number));
            sleep(pause / 7).await;
        }
        loop {
            let said = follower.next().await.unwrap();
            assert_ne!(said.event, "closing", "{said}");
            if said.event == "heartbeat" {
                continue;
            }
            let point = shown(&said.data, COUNTER).unwrap();
            if point["state"]["value"]["number"] == number {
                break;
            }
        }
    }
}

/// The answer of a rule in a snapshot or in a list, and the last event beside it.
fn now_and_event<'a>(said: &'a Json, events: &str) -> [&'a Json; 2] {
    let last = said[events].as_array().unwrap().last().unwrap();
    [&said["rules"][0]["now"], last]
}

/// That the event is the fault, and that what the rule says now is of then or later.
fn is_the_fault_and_not_older([now, event]: [&Json; 2]) {
    assert_eq!(event["answer"]["says"], "fault");
    assert_eq!(now["answer"]["says"], "fault", "{now}");
    let time = |json: &Json| json["read_at"].as_str().unwrap().to_owned();
    assert!(time(now) >= time(event), "{now}");
}

#[tokio::test(start_paused = true)]
async fn what_the_rule_says_now_is_never_from_before_the_event_that_it_stands_beside() {
    for events_before in [0, 3] {
        let mut site = Site::new();
        site.until_clear();
        site.until_almost_fault();
        let mut api = Api::new(&site);
        let mut ids = ids(&mut api).await;
        let last_id = &*ids
            .pop()
            .filter(|_| events_before == 0)
            .unwrap_or("0".into());
        // The points and rules were read at two seconds. The fault comes after that, and then the client.
        sleep(Duration::from_millis(2_300)).await;
        site.fault_at_once();
        let began = Instant::now();
        let mut tap = Tap::open(&api, Some(last_id)).await;
        let snapshot = tap.expect("snapshot").await;
        assert_eq!(snapshot["rules"][0]["now"]["answer"]["says"], "clear");
        for _ in 0..events_before {
            // What was there before is not held up.
            assert!(tap.expect("fault_event").await["event"]["sequence"] != 4);
            assert_eq!(began.elapsed(), Duration::ZERO);
        }
        let said = next_of(&mut tap, "fault_event").await.data;
        is_the_fault_and_not_older([&said["now"], &said["event"]]);
        assert!(said["at"].as_str() >= said["event"]["read_at"].as_str());
        assert!(began.elapsed() <= Limits::default().tick);
    }
}

#[tokio::test(start_paused = true)]
async fn what_a_rule_says_in_a_snapshot_is_never_from_before_its_last_event() {
    let mut site = Site::new();
    site.until_clear();
    site.until_almost_fault();
    let api = Api::new(&site);
    sleep(Duration::from_millis(2_500)).await;
    // The node reads the points at three seconds, and has its answer from the store only after the fault.
    let hanging = api.app.events.hang().await;
    sleep(seconds(1)).await;
    site.fault_at_once();
    drop(hanging);
    sleep(Duration::from_millis(100)).await;
    let mut tap = Tap::open(&api, None).await;
    let snapshot = tap.expect("snapshot").await;
    is_the_fault_and_not_older(now_and_event(&snapshot, "last_events"));
}

#[tokio::test(start_paused = true)]
async fn what_a_rule_says_in_the_snapshot_after_a_reset_is_never_from_before_its_last_event() {
    let mut site = Site::new();
    site.until_clear();
    site.until_almost_fault();
    let api = Api::new(&site);
    sleep(Duration::from_millis(2_300)).await;
    site.fault_at_once();
    let mut tap = Tap::open(&api, Some("nonsense")).await;
    tap.expect("snapshot").await;
    next_of(&mut tap, "reset").await;
    let snapshot = tap.expect("snapshot").await;
    is_the_fault_and_not_older(now_and_event(&snapshot, "last_events"));
}

#[tokio::test(start_paused = true)]
async fn an_event_is_as_old_as_the_answer_and_not_as_the_question_to_the_store() {
    for last_id in ["known", "nonsense"] {
        let mut site = Site::new();
        site.until_clear();
        site.until_almost_fault();
        let mut api = Api::new(&site);
        let known = ids(&mut api).await.swap_remove(1);
        let last_id = if last_id == "known" { &known } else { last_id };
        // The stream asks before the rules are read at three seconds, and has its answer after the fault.
        sleep(Duration::from_millis(2_300)).await;
        let hanging = api.app.events.hang().await;
        let mut tap = Tap::open(&api, Some(last_id)).await;
        tap.expect("snapshot").await;
        sleep(Duration::from_millis(1_100)).await;
        site.fault_at_once();
        drop(hanging);
        if last_id == "nonsense" {
            next_of(&mut tap, "reset").await;
            let snapshot = tap.expect("snapshot").await;
            is_the_fault_and_not_older(now_and_event(&snapshot, "last_events"));
        } else {
            // What the rule says now can come first: nothing waits for the events that the client missed.
            let missed = next_of(&mut tap, "fault_event").await.data;
            assert_eq!(missed["event"]["sequence"], 3);
            let said = next_of(&mut tap, "fault_event").await.data;
            is_the_fault_and_not_older([&said["now"], &said["event"]]);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_event_with_a_number_that_was_given_before_is_not_taken_for_the_old_one() {
    let mut site = Site::new();
    site.until_clear();
    site.until_almost_fault();
    let mut api = Api::new(&site);
    let last_id = ids(&mut api).await.swap_remove(1);
    sleep(Duration::from_millis(2_300)).await;
    // An older copy of the store is put in place, without event 3. The fault gets that number then.
    let older = "DELETE FROM faults_event WHERE sequence = 3;
        UPDATE sqlite_sequence SET seq = 2 WHERE name = 'faults_event'";
    site.sqlite().execute_batch(older).unwrap();
    site.fault_at_once();
    let mut tap = Tap::open(&api, Some(&last_id)).await;
    tap.expect("snapshot").await;
    let said = next_of(&mut tap, "fault_event").await.data;
    assert_eq!(said["event"]["sequence"], 3);
    is_the_fault_and_not_older([&said["now"], &said["event"]]);
}

#[tokio::test(start_paused = true)]
async fn what_a_rule_says_in_the_list_is_never_from_before_the_events_there() {
    let mut site = Site::new();
    site.until_clear();
    site.until_almost_fault();
    let mut api = Api::new(&site);
    sleep(Duration::from_millis(2_300)).await;
    let hanging = api.app.events.hang().await;
    let fault = async {
        sleep(Duration::from_millis(300)).await;
        site.fault_at_once();
        drop(hanging);
    };
    let (list, ()) = tokio::join!(api.get("/api/v0/events"), fault);
    is_the_fault_and_not_older(now_and_event(&list.json(), "events"));
}

#[tokio::test(start_paused = true)]
async fn the_time_beside_an_event_is_that_of_the_reading_and_not_of_the_sending() {
    let mut site = Site::new();
    site.until_clear();
    let api = Api::new(&site);
    sleep(Duration::from_millis(500)).await;
    // By the clock of the site a second has gone by since the rules were read.
    site.clock.advance(seconds(1));
    let mut tap = Tap::open(&api, Some("0")).await;
    tap.expect("snapshot").await;
    let said = tap.expect("fault_event").await;
    assert_eq!(said["at"], "2027-01-15T08:00:25.000000Z");
}

#[tokio::test(start_paused = true)]
async fn a_client_can_tell_when_it_has_all_the_events_that_it_missed() {
    let (site, count) = with_many_events();
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, Some("0")).await;
    let snapshot = tap.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], json!({"is": "all_stored"}));
    assert_eq!(snapshot["newest"], count);
    let said = of_events(listen(&mut tap, seconds(20)).await);
    assert_eq!(numbers(&said).last(), Some(&count));

    // One that begins with now has nothing to wait for, and neither has one on a site without events.
    let mut tap = Tap::open(&api, None).await;
    assert_eq!(tap.expect("snapshot").await["newest"], count);
    let empty = Site::new();
    let api = Api::new(&empty);
    let mut tap = Tap::open(&api, None).await;
    assert_eq!(tap.expect("snapshot").await["newest"], 0);
}
