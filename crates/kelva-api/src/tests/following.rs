//! The stream, as a client follows it.

mod going_on;
mod journal;
mod store;
mod timing;
mod unreadable;

use std::time::Duration;

use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use serde_json::{Value as Json, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;

use super::support::*;
use crate::limits::Limits;

/// How a message shows the point with this number. `None` when it does not.
fn shown(message: &Json, number: u8) -> Option<Json> {
    let id = point(number).to_string();
    let mut points = message["points"].as_array().unwrap().iter();
    points.find(|point| point["id"] == id).cloned()
}

/// Waits until this many streams are open.
async fn until_open(api: &Api, count: usize) {
    let most = Limits::default().streams;
    while most - api.app.streams.available_permits() != count {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn it_begins_with_how_everything_stands() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;

    let points = api.get("/api/v0/points").await.json();
    assert_eq!(snapshot["points"], points["points"]);
    let events = api.get("/api/v0/events?after=2").await.json();
    assert_eq!(snapshot["rules"], events["rules"]);
    assert_eq!(snapshot["last_events"], events["events"]);
    // A client that loses the stream now already has a place to go on from.
    assert_eq!(
        follower.last_id.as_deref(),
        events["events"][0]["id"].as_str()
    );
}

#[tokio::test(start_paused = true)]
async fn a_new_sample_comes_within_a_second_and_only_once() {
    let site = Site::new();
    let mut api = Api::new(&site);
    site.take(STATUS, Value::Boolean(false));
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;

    for value in [true, false, false] {
        site.clock.advance(Duration::from_secs(1));
        // The same value again is news too: it is younger.
        site.take(STATUS, Value::Boolean(value));
        let began = Instant::now();
        let changes = follower.expect("changes").await;
        assert!(began.elapsed() <= Limits::default().tick);
        assert_eq!(changes["points"].as_array().unwrap().len(), 1);
        let point = shown(&changes, STATUS).unwrap();
        assert_eq!(point["state"]["value"]["boolean"], value);
        assert_eq!(changes["rules"], json!([]));
    }
    follower.expect("heartbeat").await;
}

#[tokio::test(start_paused = true)]
async fn a_point_that_goes_stale_is_news_though_no_sample_came() {
    let site = Site::new();
    let mut api = Api::new(&site);
    site.take(SUPPLY_AIR, Value::Number(14.5));
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(
        shown(&snapshot, SUPPLY_AIR).unwrap()["state"]["quality"],
        "ok"
    );

    // A moment before its time nothing is said.
    site.clock.advance(PERIOD * 3 - Duration::from_secs(1));
    follower.expect("heartbeat").await;

    site.clock.advance(Duration::from_secs(1));
    let changes = follower.expect("changes").await;
    let state = shown(&changes, SUPPLY_AIR).unwrap()["state"].clone();
    assert_eq!(state["quality"], "stale");
    assert_eq!(state.get("value"), None);
    assert_eq!(state["last_good"]["value"]["number"], 14.5);
    assert_eq!(state["last_good"]["age_ms"], 15_000);
}

#[tokio::test(start_paused = true)]
async fn each_way_to_lose_a_point_is_news() {
    let site = Site::new();
    let mut api = Api::new(&site);
    site.take(STATUS, Value::Boolean(true));
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;

    let id = point(STATUS);
    // Down, then down for another reason, and then down again at another time for that same reason.
    for reason in ["no answer", "no route", "no route"] {
        site.clock.advance(Duration::from_secs(1));
        let at = site.clock.clock().now();
        site.intake
            .mark_down(id, FieldText::new(reason), at)
            .unwrap();
        let changes = follower.expect("changes").await;
        let state = shown(&changes, STATUS).unwrap()["state"].clone();
        assert_eq!(state["quality"], "down");
        assert_eq!(state["reason"]["untrusted"], reason);
    }
    site.intake.set_enabled(id, false).unwrap();
    let changes = follower.expect("changes").await;
    let state = shown(&changes, STATUS).unwrap()["state"].clone();
    assert_eq!(state, json!({"quality": "disabled"}));
}

#[tokio::test(start_paused = true)]
async fn a_fault_comes_as_an_event_and_as_what_the_rule_says_now() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["rules"][0]["now"]["answer"]["says"], "clear");

    site.until_fault();
    let began = Instant::now();
    let (mut event, mut rule) = (None, None);
    while event.is_none() || rule.is_none() {
        let said = follower.next().await.unwrap();
        match &*said.event {
            "fault_event" => {
                assert_eq!(said.id.as_deref(), said.data["event"]["id"].as_str());
                assert_eq!(said.data["now"]["answer"], said.data["event"]["answer"]);
                event = Some(said.data["event"].clone());
            }
            "changes" if said.data["rules"] != json!([]) => {
                rule = Some(said.data["rules"][0].clone());
            }
            _ => {}
        }
    }
    assert!(began.elapsed() <= Limits::default().tick);
    let expected = api.get("/api/v0/events?after=3").await.json();
    assert_eq!(event.unwrap(), expected["events"][0]);
    assert_eq!(
        rule.unwrap()["now"]["answer"],
        json!({
            "says": "fault",
            "out_of_service_input": false,
        })
    );
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_falls_silent_or_ends_is_news_though_no_event_says_so() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;

    site.clock.advance(PERIOD * 3);
    let changes = follower.expect("changes").await;
    let now = &changes["rules"][0]["now"];
    assert_eq!(now["is"], "unknown");
    assert_eq!(now["because"]["code"], "silent");
    assert_eq!(now.get("answer"), None);

    let _parts = site.end_the_rule();
    let changes = follower.expect("changes").await;
    assert_eq!(
        changes["rules"][0]["now"],
        json!({"is": "unknown", "because": {"code": "ended"}})
    );
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_goes_on_saying_the_same_is_no_news() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    for _ in 0..3 {
        site.frame(false, false);
        let changes = follower.expect("changes").await;
        assert_eq!(changes["points"].as_array().unwrap().len(), 2);
        assert_eq!(changes["rules"], json!([]));
    }
}

#[tokio::test(start_paused = true)]
async fn while_nothing_changes_it_says_every_15_seconds_that_all_still_holds() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let began = Instant::now();
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    for number in 1..=5 {
        site.clock.advance(Duration::from_secs(15));
        let heartbeat = follower.expect("heartbeat").await;
        let at = format!(
            "2027-01-15T08:0{}:{:02}.000000Z",
            number / 4,
            number * 15 % 60
        );
        assert_eq!(heartbeat, json!({"at": at}));
        let due = Duration::from_secs(15 * number);
        // It comes with a reading of the points, and says nothing without one.
        let late = Duration::from_secs(number);
        assert!(
            (due..=due + late).contains(&began.elapsed()),
            "{:?}",
            began.elapsed()
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_stream_with_much_to_tell_says_every_15_seconds_too_that_the_rest_holds() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let mut heartbeats = 0;
    for number in 1..=32 {
        site.take(COUNTER, Value::Number(f64::from(number)));
        while follower.next().await.unwrap().event == "heartbeat" {
            heartbeats += 1;
        }
    }
    assert_eq!(heartbeats, 2);
}

#[tokio::test(start_paused = true)]
async fn when_the_points_are_no_longer_read_it_ends_instead_of_saying_that_all_holds() {
    let site = Site::new();
    for is_gone_before in [false, true] {
        let mut api = Api::new(&site);
        tokio::time::sleep(Duration::from_secs(1)).await;
        if is_gone_before {
            api.kill_the_desk();
            // Nothing that was read by now may be given out as new.
            site.clock.advance(Duration::from_secs(60));
        }
        let mut follower = Follower::open(&mut api, None).await;
        if !is_gone_before {
            follower.expect("snapshot").await;
            api.kill_the_desk();
        }
        let began = Instant::now();
        let closing = follower.expect("closing").await;
        assert_eq!(closing, json!({"code": "points_stopped"}));
        assert_eq!(follower.next().await, None);
        assert!(began.elapsed() <= Limits::default().silent_after);
    }
}

#[tokio::test(start_paused = true)]
async fn when_reading_the_points_hangs_it_ends_too() {
    let site = Site::new();
    let limits = Limits {
        // The first reading comes at once, and the next one not in time.
        tick: Duration::from_secs(3600),
        ..Limits::default()
    };
    let mut api = Api::with(&site, limits);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let began = Instant::now();
    let closing = follower.expect_after_heartbeats("closing").await;
    assert_eq!(closing, json!({"code": "points_stopped"}));
    assert!(began.elapsed() <= Limits::default().silent_after + Duration::from_millis(50));
}

#[tokio::test(start_paused = true)]
async fn it_says_that_the_node_stops() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    api.stop();
    let began = Instant::now();
    assert_eq!(
        follower.expect("closing").await,
        json!({"code": "stopping"})
    );
    assert_eq!(follower.next().await, None);
    assert_eq!(began.elapsed(), Duration::ZERO);
}

/// Whoever would tell the API to stop may hang. When it is told all the same, no stream has a last word, in whatever order the
/// tasks hear of both: this node does not stop.
#[tokio::test(start_paused = true)]
async fn a_stream_and_an_idle_connection_of_an_api_that_is_over_end_at_once_and_without_a_word() {
    for round in 0..16 {
        let site = Site::new();
        let mut api = Api::new(&site);
        let mut idle = api.connect(512);
        let mut follower = Follower::open(&mut api, None).await;
        follower.expect("snapshot").await;
        let began = Instant::now();
        if round > 0 {
            api.stop();
        }
        site.fence.close();
        assert_eq!(follower.next().await, None);
        let mut said = Vec::new();
        idle.read_to_end(&mut said).await.unwrap();
        assert_eq!((said, began.elapsed()), (Vec::new(), Duration::ZERO));
    }
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_is_too_slow_learns_why_and_holds_nobody_else_up() {
    let site = Site::new();
    let mut api = Api::new(&site);
    // Its buffer holds less than a snapshot, so the stream waits for it at once.
    let mut slow = Follower::new(api.connect(512), &format!("localhost:{PORT}"), None).await;
    let mut other = Follower::open(&mut api, None).await;
    other.expect("snapshot").await;
    until_open(&api, 2).await;

    let began = Instant::now();
    let mut number = 0.0;
    while api.app.streams.available_permits() < Limits::default().streams - 1 {
        number += 1.0;
        site.take(COUNTER, Value::Number(number));
        let changes = other.expect("changes").await;
        let state = &shown(&changes, COUNTER).unwrap()["state"];
        assert_eq!(state["value"]["number"], number);
    }
    let waited = began.elapsed();
    let longest = Limits::default().slow_reader;
    assert!(
        (longest..=longest + Duration::from_secs(1)).contains(&waited),
        "{waited:?}"
    );

    // Now it reads on. After what was on its way it finds the reason.
    slow.expect("snapshot").await;
    let last = loop {
        let said = slow.next().await.unwrap();
        if said.event != "changes" {
            break said;
        }
    };
    assert_eq!(
        (&*last.event, last.data),
        ("closing", json!({"code": "too_slow"}))
    );
    assert_eq!(slow.next().await, None);
    drop(other);
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_pauses_for_a_while_goes_on_and_ends_with_what_holds() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut follower = Follower::new(api.connect(512), &format!("localhost:{PORT}"), None).await;
    for number in 1..=8 {
        site.clock.advance(Duration::from_secs(1));
        site.take(COUNTER, Value::Number(f64::from(number)));
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let mut said = follower.expect("snapshot").await;
    while said["at"] != "2027-01-15T08:00:08.000000Z" {
        said = follower.expect("changes").await;
    }
    let state = &shown(&said, COUNTER).unwrap()["state"];
    assert_eq!(state["value"]["number"], 8.0);
    follower.expect("heartbeat").await;
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_is_over_holds_no_connection_for_a_reader_that_drips() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let host = format!("localhost:{PORT}");
    let mut slow = Follower::new(api.connect(512), &host, None).await;
    while api.app.streams.available_permits() < Limits::default().streams {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let over = Instant::now();
    let drip = async {
        while slow.take_a_byte().await {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    };
    tokio::join!(drip, api.until_all_connections_ended());
    // What was in the buffer can still be read after the cut.
    let longest = Limits::default().request_time * 2 + Duration::from_secs(520);
    assert!(over.elapsed() < longest, "{:?}", over.elapsed());
}

#[tokio::test(start_paused = true)]
async fn a_reader_for_whom_too_much_waits_is_cut_off_for_good() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let host = format!("localhost:{PORT}");
    let mut slow = Follower::new(api.connect(512), &host, None).await;
    api.until_all_connections_ended().await;
    // It never read on, so it does not learn why.
    while slow.next().await.is_some() {}
    until_open(&api, 0).await;
}

#[tokio::test(start_paused = true)]
async fn only_so_many_are_open_and_one_that_ends_makes_room() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let most = Limits::default().streams;
    let mut open = Vec::new();
    for _ in 0..most {
        let mut follower = Follower::open(&mut api, None).await;
        follower.expect("snapshot").await;
        open.push(follower);
    }
    let answer = api.get("/api/v0/stream").await;
    assert_eq!((answer.status, &*answer.code()), (503, "too_many_streams"));
    assert_eq!(answer.header("retry-after"), Some("1"));
    // Reading goes on.
    assert_eq!(api.get("/api/v0/points").await.status, 200);

    drop(open.pop());
    until_open(&api, most - 1).await;
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
}

#[tokio::test(start_paused = true)]
async fn one_that_asks_for_the_head_alone_or_goes_at_once_keeps_no_place() {
    let site = Site::new();
    let mut api = Api::new(&site);
    for _ in 0..3 * Limits::default().streams {
        let head = format!("HEAD /api/v0/stream HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n");
        let answer = api.send(head).await;
        assert_eq!((answer.status, answer.body.len()), (200, 0));
        until_open(&api, 0).await;

        let mut connection = api.connect(1 << 16);
        let request = get("/api/v0/stream");
        connection.write_all(request.as_bytes()).await.unwrap();
        drop(connection);
        api.until_all_connections_ended().await;
        until_open(&api, 0).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_with_more_points_than_a_stream_carries_has_none() {
    let site = Site::new();
    let count = records().len();
    for (stream_points, status) in [(count, 200), (count - 1, 501)] {
        let limits = Limits {
            stream_points,
            ..Limits::default()
        };
        let mut api = Api::with(&site, limits);
        let mut connection = api.connect(1 << 20);
        let request = get("/api/v0/stream");
        connection.write_all(request.as_bytes()).await.unwrap();
        let mut head = [0; 12];
        connection.read_exact(&mut head).await.unwrap();
        assert_eq!(&head, format!("HTTP/1.1 {status}").as_bytes());
        if status == 501 {
            let answer = api.get("/api/v0/stream").await;
            assert_eq!(answer.code(), "too_many_points");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn text_from_a_device_cannot_make_a_message_of_its_own() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let text = "dirty\n\nevent: fault_event\r\ndata: {}\r\rid: 9\u{2028}";
    site.take(MESSAGE, Value::Text(FieldText::new(text)));
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    let held = shown(&snapshot, MESSAGE).unwrap()["state"]["value"]["text"]["untrusted"].clone();
    assert_eq!(held.as_str(), Some(FieldText::new(text).as_str()));
    assert_eq!(follower.last_id.as_deref(), Some("0"));
    let raw = String::from_utf8(follower.raw).unwrap();
    assert_eq!(
        raw.lines()
            .filter(|line| line.starts_with("event:"))
            .count(),
        1
    );
    assert!(!raw.contains('\r'));
}
