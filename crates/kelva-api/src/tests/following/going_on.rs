//! A client that goes on from the last event it got.

use std::time::Duration;

use kelva_points::sample::Value;
use serde_json::json;

use super::until_open;
use crate::limits::Limits;
use crate::tests::support::*;

/// The numbers of the events that come after the first snapshot, as long as there are any.
pub(super) async fn missed(follower: &mut Follower) -> Vec<u64> {
    follower.expect("snapshot").await;
    let mut numbers = Vec::new();
    loop {
        let said = follower.next().await.unwrap();
        match &*said.event {
            "fault_event" => numbers.push(said.data["event"]["sequence"].as_u64().unwrap()),
            "changes" => {}
            // It comes 15 seconds after the beginning. All that was missed is there by then.
            "heartbeat" => return numbers,
            _ => panic!("{said}"),
        }
    }
}

/// The ids of all events, beginning with the first.
pub(super) async fn ids(api: &mut Api) -> Vec<String> {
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

/// The API ends in the middle of the stream, and things go on before the next one is there.
#[tokio::test(start_paused = true)]
async fn one_that_comes_back_to_the_next_api_misses_no_event_and_gets_none_twice() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let last_id = follower.last_id.clone().unwrap();
    drop(api);
    while follower.next().await.is_some() {}
    site.until_fault();

    let mut api = Api::new(&site);
    let ids = ids(&mut api).await;
    let got_before = 1 + ids.iter().position(|id| *id == last_id).unwrap();
    let expected: Vec<u64> = (got_before as u64 + 1..=ids.len() as u64).collect();
    assert!(!expected.is_empty());
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    assert_eq!(missed(&mut follower).await, expected);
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
async fn what_was_missed_comes_after_a_snapshot_and_with_what_the_rule_says_now() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    // It is over again by the time that the client comes back.
    for _ in 0..4 {
        site.frame(true, true);
    }
    let mut api = Api::new(&site);
    let ids = ids(&mut api).await;
    let mut follower = Follower::open(&mut api, Some(&ids[2])).await;

    let snapshot = follower.next().await.unwrap();
    assert_eq!(snapshot.event, "snapshot");
    // It has no id: the client is not that far yet.
    assert_eq!(snapshot.id, None);
    let now = &snapshot.data["rules"][0]["now"];
    assert_eq!(now["answer"]["says"], "clear");
    let last = snapshot.data["last_events"][0]["sequence"].as_u64();
    assert_eq!(last, Some(ids.len() as u64));

    for (number, id) in ids.iter().enumerate().skip(3) {
        let said = follower.next().await.unwrap();
        assert_eq!((&*said.event, &said.id), ("fault_event", &Some(id.clone())));
        assert_eq!(said.data["event"]["sequence"], number + 1);
        assert_eq!(said.data["event"]["id"], **id);
        // Whatever it says of then.
        assert_eq!(&said.data["now"], now);
        assert_eq!(said.data["at"], snapshot.data["at"]);
    }
    follower.expect("heartbeat").await;
}

#[tokio::test(start_paused = true)]
async fn an_event_of_a_rule_that_the_node_no_longer_has_says_that_nothing_is_known() {
    let mut site = Site::new();
    site.until_clear();
    let mut state = site.state();
    state.rules.clear();
    let mut api = Api::of(state, Limits::default());
    let mut follower = Follower::open(&mut api, Some("0")).await;
    follower.expect("snapshot").await;
    for _ in 0..3 {
        let said = follower.expect("fault_event").await;
        assert_eq!(
            said["now"],
            json!({"is": "unknown", "because": {"code": "no_such_rule"}})
        );
    }
}

#[tokio::test(start_paused = true)]
async fn an_event_of_a_moment_ago_is_not_left_out() {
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

#[tokio::test(start_paused = true)]
async fn one_that_begins_with_now_gets_an_event_that_the_node_has_not_noticed_yet() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    ids(&mut api).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    site.until_fault();
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.next().await.unwrap();
    // The event is not among the last ones, so it must come.
    assert_eq!(snapshot.data["last_events"][0]["sequence"], 3);
    assert!(snapshot.id.unwrap().starts_with("3."));
    let said = follower.expect("fault_event").await;
    assert_eq!(said["event"]["sequence"], 4);
}

/// A site with more events than the buffers of a connection hold, and how many they are.
pub(super) fn with_many_events() -> (Site, u64) {
    let mut site = Site::with_the_event_of_another_fan();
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
    let count = site.reader().newest().unwrap();
    assert!(count > 200, "{count}");
    (site, count)
}

/// The numbers of the events of that site up to `last`. The recorder of the other fan was stopped in order after the first
/// one, and that entry is no event.
pub(super) fn events_up_to(last: u64) -> impl Iterator<Item = u64> {
    (1..=last).filter(|number| *number != 2)
}

#[tokio::test(start_paused = true)]
async fn many_events_come_page_by_page_and_all_of_them() {
    let (site, count) = with_many_events();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, Some("0")).await;
    let all: Vec<u64> = events_up_to(count).collect();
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
        // Points do not wait until the node has looked for the event.
        follower.expect("snapshot").await;
        assert_eq!(follower.last_id.as_ref(), Some(&unknown));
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
        follower.expect("snapshot").await;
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
    follower.expect("snapshot").await;
    follower.expect("reset").await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["last_events"][0]["sequence"], 4);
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

/// The recorder has an entry of its own for a stop in order, behind the last event.
#[tokio::test(start_paused = true)]
async fn one_that_comes_back_after_a_planned_restart_sees_nothing_of_the_entry_of_the_stop() {
    let mut site = Site::new();
    site.until_clear();
    let before = Api::new(&site).get("/api/v0/events").await.json();
    let last_id = ids(&mut Api::new(&site)).await.pop().unwrap();
    let mut site = site.restart();
    assert_eq!(site.last_entry(), 4);
    let mut api = Api::new(&site);
    let after = api.get("/api/v0/events").await.json();
    for part in ["events", "newest", "more"] {
        assert_eq!(after[part], before[part], "{part}");
    }
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    assert_eq!(missed(&mut follower).await, [] as [u64; 0]);
    until_gone(&api, follower).await;
    site.until_clear();
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    assert_eq!(missed(&mut follower).await, [5, 6, 7]);
}

/// As when another program holds the store while the node starts. Then nobody knows which session it is, but no event in
/// the store is of it.
#[tokio::test(start_paused = true)]
async fn while_the_session_is_not_known_no_event_is_shown_as_what_led_to_now() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    site.refuse_the_next_recorder();
    let site = site.restart();
    assert_eq!(site.status().session, None);
    let mut api = Api::new(&site);
    let page = api.get("/api/v0/events").await.json();
    assert_eq!(page["rules"][0]["session"], json!(null));
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["last_events"], json!([]));
    assert_eq!(snapshot["newest"], 4);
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
    follower.expect("snapshot").await;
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
