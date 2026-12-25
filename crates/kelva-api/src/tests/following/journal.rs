//! Events among the other entries of the node journal, and a journal that somebody has been at.

use serde_json::{Value as Json, json};

use super::going_on::{ids, missed};
use crate::event_id::EventId;
use crate::place::{LookBack, Place, look_back};
use crate::tests::support::*;

async fn numbers(api: &mut Api, query: &str) -> Vec<u64> {
    let page = api.get(&format!("/api/v0/events{query}")).await.json();
    let events = page["events"].as_array().unwrap().iter();
    events
        .map(|event| event["sequence"].as_u64().unwrap())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn numbers_that_other_entries_have_are_left_out_and_no_event_is() {
    let mut site = Site::new();
    site.until_clear();
    site.others(5);
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    for _ in 0..4 {
        site.frame(true, false);
    }
    site.wait_for_events(9);
    site.others(3);
    follower.expect("changes").await;
    let fault = follower.expect("fault_event").await;
    assert_eq!(fault["event"]["sequence"], 9);

    for (query, expected) in [
        ("", vec![1, 2, 3, 9]),
        ("?limit=3", vec![1, 2, 3]),
        ("?after=3", vec![9]),
        // It is the number of no event, and all of them are after it or before it all the same.
        ("?after=6", vec![9]),
        ("?after=9", vec![]),
    ] {
        assert_eq!(numbers(&mut api, query).await, expected, "{query}");
    }
    let page = api.get("/api/v0/events?limit=3").await.json();
    assert_eq!((&page["newest"], &page["more"]), (&json!(9), &json!(true)));
    // The journal has it, and no event does.
    let answer = api.get("/api/v0/events?after=10").await;
    assert_eq!(answer.code(), "unknown_event");
    let ids = ids(&mut api).await;
    let mut follower = Follower::open(&mut api, Some(&ids[2])).await;
    assert_eq!(missed(&mut follower).await, [9]);
    assert_eq!(follower.last_id.as_ref(), ids.last());
}

/// Each has nearly as much as an entry may have. So a page has fewer of them than were asked for, and nothing is wrong.
#[tokio::test(start_paused = true)]
async fn a_page_of_long_events_ends_early_and_says_that_there_are_more_and_that_each_can_be_read() {
    let mut site = Site::new();
    site.until_clear();
    site.events_again(90, 16_000);
    let mut api = Api::new(&site);
    let mut read = Vec::new();
    for has_more in [true, false] {
        let after = read.last().copied().unwrap_or(0);
        let query = format!("?limit=100&after={after}");
        let page = api.get(&format!("/api/v0/events{query}")).await.json();
        let ends = (&page["more"], &page["ends_before_unreadable"]);
        assert_eq!(ends, (&json!(has_more), &json!(false)), "{query}");
        read.extend(numbers(&mut api, &query).await);
    }
    assert!(read.into_iter().eq(1..=93));
}

/// A look by the numbers would end long before it comes to an event.
#[tokio::test(start_paused = true)]
async fn a_stream_begins_right_after_the_newest_event_however_many_other_entries_are_behind_it() {
    let mut site = Site::new();
    site.until_clear();
    site.others(10_000);
    let reader = site.reader();
    let newest = reader.up_to(u64::MAX).unwrap().unwrap();
    let place = Place::after(EventId::of(&newest));
    assert_eq!((Place::newest(&reader), place.number), (Ok(place), 3));
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    assert_eq!(follower.last_id, Some(place.landmark.to_string()));

    // One look goes over all of them too, from an event behind them that cannot be read to the one before them.
    site.until_fault();
    assert_eq!(reader.newest(), Ok(10_004));
    site.spoil("sequence = 10004");
    let found = look_back(&reader, 10_004);
    assert_eq!(found, Ok(LookBack::Found(place.landmark)));
}

#[tokio::test(start_paused = true)]
async fn without_its_row_a_rule_has_no_last_event_until_the_next_and_a_client_misses_none() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    site.change_by_hand("DELETE FROM faults_newest_event");
    let last_events = async |api: &mut Api| {
        let snapshot = Follower::open(api, None).await.expect("snapshot").await;
        assert_eq!(snapshot["event_log"], json!({"is": "all_stored"}));
        snapshot["last_events"].clone()
    };
    assert_eq!(last_events(&mut Api::new(&site)).await, json!([]));
    assert_eq!(numbers(&mut api, "").await, [1, 2, 3]);
    follower.expect("heartbeat").await;

    site.until_fault();
    follower.expect_after_heartbeats("changes").await;
    let fault = follower.expect("fault_event").await;
    assert_eq!(fault["event"]["sequence"], 4);
    assert_eq!(last_events(&mut Api::new(&site)).await[0], fault["event"]);
}

/// The recorder begins with the first session again then, which has events already.
#[tokio::test(start_paused = true)]
async fn after_a_restart_without_the_row_a_client_goes_on_and_gets_each_new_event_once() {
    let mut site = Site::new();
    site.until_clear();
    let last_id = ids(&mut Api::new(&site)).await.pop().unwrap();
    let site = site.restart();
    assert_eq!(site.status().session, Some(2));
    site.change_by_hand("DELETE FROM faults_newest_event");
    let mut site = site.restart();
    assert_eq!(site.status().session, Some(1));
    let mut api = Api::new(&site);
    let snapshot = Follower::open(&mut api, None)
        .await
        .expect("snapshot")
        .await;
    // Nothing of before is shown as what led to now.
    assert_eq!(snapshot["last_events"], json!([]));
    site.until_clear();
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    // The first stop has an entry before them. The second one has none, because no frame came before it.
    assert_eq!(missed(&mut follower).await, [5, 6, 7]);
    let page = api.get("/api/v0/events").await.json();
    let sessions = page["events"].as_array().unwrap().iter();
    assert!(sessions.into_iter().all(|event| event["session"] == 1));
}

#[tokio::test(start_paused = true)]
async fn without_its_entry_the_last_event_is_not_known_until_the_next_and_a_client_begins_again() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let gone = follower.last_id.clone();
    site.remove("sequence = 3");
    assert_eq!(numbers(&mut api, "").await, [1, 2]);
    let reset = follower.expect("reset").await;
    assert_eq!(reset, json!({"because": "events_replaced"}));
    let snapshot = follower.expect("snapshot").await;
    let known = (&snapshot["last_events"], &snapshot["newest"]);
    assert_eq!(known, (&Json::Null, &json!(2)));

    // It gets the number of the one that is gone, and is not taken for that.
    for _ in 0..4 {
        site.frame(true, false);
    }
    site.wait_for_events(3);
    follower.expect("changes").await;
    let fault = follower.expect("fault_event").await;
    assert_eq!(fault["event"]["sequence"], 3);
    assert!(follower.last_id.is_some() && follower.last_id != gone);
    let snapshot = Follower::open(&mut Api::new(&site), None)
        .await
        .expect("snapshot")
        .await;
    assert_eq!(snapshot["last_events"][0], fault["event"]);
}

/// The index by the kinds is wrong, and each event is whole. Nobody knows then which events are missing.
#[tokio::test(start_paused = true)]
async fn an_index_that_is_out_of_order_is_a_store_that_cannot_be_read_and_never_one_without_events()
{
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let first = ids(&mut api).await.swap_remove(0);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let unavailable = json!({"is": "unavailable", "cause": "failed", "table": null});

    site.misplace(1, 0);
    for query in ["", "?limit=1", &format!("?after={first}")] {
        let answer = api.get(&format!("/api/v0/events{query}")).await;
        assert_eq!(answer.code(), "events_unavailable", "{query}");
    }
    let mut late = Follower::open(&mut api, Some(&first)).await;
    late.expect("snapshot").await;
    let told = late.expect("event_log").await;
    assert_eq!(told["event_log"], unavailable);
    // The recorder looks for nothing there, and whoever is further on gets what comes.
    site.until_fault();
    follower.expect("changes").await;
    let fault = follower.expect("fault_event").await;
    assert_eq!(fault["event"]["sequence"], 4);

    // Now nobody knows the end either.
    site.misplace(1, 100);
    let told = follower.expect_after_heartbeats("event_log").await;
    assert_eq!(told["event_log"], unavailable);
    let mut early = Follower::open(&mut Api::new(&site), None).await;
    let snapshot = early.expect("snapshot").await;
    let known = (&snapshot["event_log"], &snapshot["last_events"]);
    assert_eq!(known, (&unavailable, &Json::Null));

    // Once it is right again each has what it missed.
    site.change_by_hand("REINDEX base_journal_by_kind");
    let is_stored = json!({"is": "all_stored"});
    let told = follower.expect_after_heartbeats("event_log").await;
    assert_eq!(told["event_log"], is_stored);
    assert_eq!(numbers(&mut api, "").await, [1, 2, 3, 4]);
    let mut late = Follower::open(&mut api, Some(&first)).await;
    assert_eq!(missed(&mut late).await, [2, 3, 4]);
}
