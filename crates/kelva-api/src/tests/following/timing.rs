//! When a thing is said, and of which moment it is.

use std::time::Duration;

use kelva_points::sample::Value;
use tokio::time::{Instant, sleep};

use super::shown;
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
