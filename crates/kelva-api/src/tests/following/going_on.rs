//! A client that goes on from the last event it got, and a store that does not do what it should.

use std::time::Duration;

use kelva_points::sample::Value;
use serde_json::{Value as Json, json};

use super::until_open;
use crate::event_id::newest;
use crate::tests::support::*;

/// The numbers of the events that come before the next snapshot.
async fn missed(follower: &mut Follower) -> Vec<u64> {
    let mut numbers = Vec::new();
    loop {
        let said = follower.next().await.unwrap();
        match &*said.event {
            "fault_event" => numbers.push(said.data["sequence"].as_u64().unwrap()),
            "snapshot" => return numbers,
            _ => panic!("{said:?}"),
        }
    }
}

/// The ids of all events, beginning with the first.
async fn ids(api: &mut Api) -> Vec<String> {
    let page = api.get("/api/v0/events").await.json();
    let events = page["events"].as_array().unwrap().iter();
    events
        .map(|event| event["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn one_that_comes_back_misses_no_event_and_gets_none_twice() {
    let mut site = Site::new();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let mut got = Vec::new();
    let mut last_id = follower.last_id.clone().unwrap();
    assert_eq!(last_id, "0");

    // It goes away in the middle of things, again and again, and things go on without it.
    site.frame_as_is();
    for round in 0..4 {
        until_gone(&api, follower).await;
        site.frame(round % 2 == 1, false);
        site.frame(round % 2 == 1, false);
        site.frame(round % 2 == 1, false);
        site.frame(round % 2 == 1, false);

        follower = Follower::open(&mut api, Some(&last_id)).await;
        got.extend(missed(&mut follower).await);
        last_id = follower.last_id.clone().unwrap();
    }
    let newest = api.get("/api/v0/events").await.json()["newest"].as_u64();
    let all: Vec<u64> = (1..=newest.unwrap()).collect();
    assert!(all.len() >= 6, "{all:?}");
    assert_eq!(got, all);

    // And once more, with nothing new.
    until_gone(&api, follower).await;
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    assert_eq!(missed(&mut follower).await, [] as [u64; 0]);
}

async fn until_gone(api: &Api, follower: Follower) {
    drop(follower);
    until_open(api, 0).await;
}

#[tokio::test(start_paused = true)]
async fn one_that_was_cut_off_after_any_event_goes_on_with_the_next() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let mut api = Api::new(&site);
    let mut ids = ids(&mut api).await;
    ids.insert(0, "0".to_owned());
    for (after, id) in ids.iter().enumerate() {
        let mut follower = Follower::open(&mut api, Some(id)).await;
        let expected: Vec<u64> = (after as u64 + 1..=4).collect();
        assert_eq!(missed(&mut follower).await, expected);
        assert_eq!(follower.last_id.as_ref(), ids.last());
    }
}

#[tokio::test(start_paused = true)]
async fn an_event_of_a_moment_ago_comes_before_the_snapshot_that_rests_on_it() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    // The streams are told of events once a second. This one is newer than that.
    let last_id = ids(&mut api).await.pop().unwrap();
    site.until_fault();
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    assert_eq!(missed(&mut follower).await, [4]);
    assert!(follower.last_id.unwrap().starts_with("4."));
}

/// A site with more events than the buffers of a connection hold, and how many they are.
fn with_many_events() -> (Site, u64) {
    let mut site = Site::new();
    // Each of these frames says something else than the one before.
    for number in 0..230 {
        site.take(COMMAND, Value::Boolean(false));
        if number % 2 == 0 {
            site.take(STATUS, Value::Boolean(false));
        } else {
            site.take(STATUS, Value::Number(1.0));
        }
        site.frame_as_is();
    }
    let count = newest(&site.reader()).unwrap();
    assert!(count > 200, "{count}");
    (site, count)
}

#[tokio::test(start_paused = true)]
async fn many_events_come_page_by_page_and_all_of_them() {
    let (site, count) = with_many_events();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, Some("0")).await;
    let all: Vec<u64> = (1..=count).collect();
    assert_eq!(missed(&mut follower).await, all);
}

#[tokio::test(start_paused = true)]
async fn an_id_that_the_node_does_not_know_begins_again_and_says_so() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let newest = ids(&mut api).await.pop().unwrap();
    let known = newest.split('.').next_back().unwrap();
    for unknown in [
        "".to_owned(),
        "3".to_owned(),
        "nonsense".to_owned(),
        // Of another session, of another time, and of a number that is not there yet.
        format!("3.2.{known}"),
        "3.1.5".to_owned(),
        format!("4.1.{known}"),
        "3.unreadable".to_owned(),
        format!("{newest}, {newest}"),
        "x".repeat(5000),
    ] {
        let mut follower = Follower::open(&mut api, Some(&unknown)).await;
        let reset = follower.expect("reset").await;
        assert_eq!(reset, json!({"because": "unknown_event"}), "{unknown}");
        follower.expect("snapshot").await;
        assert_eq!(follower.last_id.as_deref(), Some(&*newest));
    }
    // Two of them, and bytes that are no text.
    for lines in [
        format!("Last-Event-ID: {newest}\r\nLast-Event-ID: {newest}\r\n").into_bytes(),
        b"Last-Event-ID: \xff\xfe\r\n".to_vec(),
    ] {
        let connection = api.connect(1 << 20);
        let mut follower = Follower::with_lines(connection, &lines).await;
        assert_eq!(follower.status, 200);
        follower.expect("reset").await;
        follower.expect("snapshot").await;
    }
}

#[tokio::test(start_paused = true)]
async fn after_the_store_was_replaced_by_an_older_copy_a_client_begins_again() {
    let mut site = Site::new();
    site.until_clear();
    let last_id = ids(&mut Api::new(&site)).await.pop().unwrap();
    // The same numbers, for events an hour later.
    let mut other = Site::new();
    other.clock.advance(PERIOD * 720);
    other.until_clear();
    other.until_fault();
    let mut api = Api::new(&other);
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    follower.expect("reset").await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["last_events"][0]["sequence"], 4);
}

#[tokio::test(start_paused = true)]
async fn when_events_go_missing_under_a_stream_it_begins_again() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let delete = "DELETE FROM faults_event WHERE sequence > 1";
    site.sqlite().execute(delete, []).unwrap();
    let reset = follower.expect_after_heartbeats("reset").await;
    assert_eq!(reset, json!({"because": "events_replaced"}));
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["last_events"][0]["sequence"], 1);
    assert!(follower.last_id.unwrap().starts_with("1."));
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_the_last_event_of_before_is_not_shown_as_what_led_to_now() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let last_id = ids(&mut Api::new(&site)).await.pop().unwrap();
    let site = site.restart();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["last_events"], json!([]));
    let now = &snapshot["rules"][0]["now"];
    assert_eq!(now["because"]["code"], "no_frame_yet");
}

#[tokio::test(start_paused = true)]
async fn a_store_that_fails_is_told_and_its_events_come_when_it_works_again() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;

    let hanging = api.app.events.hang().await;
    let trouble = follower.expect("event_log").await;
    assert_eq!(
        (&trouble["is"], &trouble["cause"]),
        (&json!("unavailable"), &json!("took_too_long"))
    );
    // The points go on all the same.
    site.until_fault();
    let changes = follower.expect_after_heartbeats("changes").await;
    assert_eq!(changes["rules"][0]["now"]["answer"]["says"], "fault");

    drop(hanging);
    let readable = follower.expect_after_heartbeats("event_log").await;
    assert_eq!(readable["is"], "readable");
    let event = follower.expect("fault_event").await;
    assert_eq!(event["sequence"], 4);
}

#[tokio::test(start_paused = true)]
async fn a_stream_is_not_opened_when_the_events_cannot_be_read() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let _hanging = api.app.events.hang().await;
    let answer = api.get("/api/v0/stream").await;
    assert_eq!(answer.code(), "events-unavailable");
    until_open(&api, 0).await;
}

#[tokio::test(start_paused = true)]
async fn an_event_that_cannot_be_read_is_named_and_the_next_ones_come() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let spoil = "UPDATE faults_event SET outputs = 'nonsense' WHERE sequence = 2";
    site.sqlite().execute(spoil, []).unwrap();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, Some("0")).await;
    let mut said: Vec<(String, Json)> = Vec::new();
    while said.last().is_none_or(|(event, _)| event != "snapshot") {
        let next = follower.next().await.unwrap();
        said.push((next.event, next.data["sequence"].clone()));
    }
    let expected = [
        ("fault_event", json!(1)),
        ("unreadable_event", json!(2)),
        ("fault_event", json!(3)),
        ("fault_event", json!(4)),
        ("snapshot", Json::Null),
    ];
    assert_eq!(
        said,
        expected.map(|(event, number)| (event.to_owned(), number))
    );
}

#[tokio::test(start_paused = true)]
async fn a_newest_event_that_cannot_be_read_is_no_place_to_come_back_to() {
    let mut site = Site::new();
    site.until_clear();
    let spoil = "UPDATE faults_event SET outputs = 'nonsense' WHERE sequence = 3";
    site.sqlite().execute(spoil, []).unwrap();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    // Which event is the last one is not known then.
    assert_eq!(snapshot["last_events"], Json::Null);
    let last_id = follower.last_id.clone();
    assert_eq!(last_id.as_deref(), Some("3.unreadable"));
    let mut follower = Follower::open(&mut api, last_id.as_deref()).await;
    follower.expect("reset").await;
    follower.expect("snapshot").await;
    site.until_fault();
    loop {
        let said = follower.next().await.unwrap();
        if said.event == "fault_event" {
            break assert_eq!(said.data["sequence"], 4);
        }
        assert!(["changes", "heartbeat"].contains(&&*said.event), "{said:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn one_with_much_to_catch_up_on_does_not_hold_up_the_end_of_the_node() {
    let (site, count) = with_many_events();
    let mut api = Api::new(&site);
    let host = format!("localhost:{PORT}");
    let mut follower = Follower::new(api.connect(512), &host, Some("0")).await;
    // It takes as much as fits on the way, and then waits for its reader.
    tokio::time::sleep(Duration::from_secs(1)).await;
    api.stop();
    let mut events = 0;
    let last = loop {
        let said = follower.next().await.unwrap();
        if said.event != "fault_event" {
            break said;
        }
        events += 1;
    };
    assert_eq!(
        (&*last.event, &last.data["code"]),
        ("closing", &json!("stopping"))
    );
    assert!((1..count).contains(&events), "{events}");
    assert_eq!(follower.next().await, None);
}
