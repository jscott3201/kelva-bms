//! Events that are there and cannot be read.

use std::time::Duration;

use kelva_faults::reader::EventReader;
use serde_json::{Value as Json, json};
use tokio::time::{Instant, sleep};

use super::going_on::{ids, with_many_events};
use super::store::{listen, next_of, of_events, two_ticks};
use crate::stream::inspection::Inspection;
use crate::tests::support::*;

/// Makes some events unreadable, as a disk does that goes bad.
fn spoil(site: &Site, which: &str) {
    let spoil = format!("UPDATE faults_event SET outputs = 'nonsense' WHERE {which}");
    site.sqlite().execute(&spoil, []).unwrap();
}

/// They can be read again.
fn mend(site: &Site) {
    let mend = "UPDATE faults_event SET outputs = '[]' WHERE outputs = 'nonsense'";
    site.sqlite().execute(mend, []).unwrap();
}

fn with_unreadable(count: u64) -> Json {
    json!({
        "is": "incomplete",
        "events_waiting": 0,
        "events_lost": 0,
        "events_unreadable": count,
        "frames_dropped": 0,
        "file_is_gone": false,
    })
}

#[tokio::test(start_paused = true)]
async fn an_event_that_cannot_be_read_is_named_and_the_next_ones_come() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    spoil(&site, "sequence = 2");
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, Some("0")).await;
    follower.expect("snapshot").await;
    let mut said = Vec::new();
    for _ in 0..4 {
        let next = follower.next().await.unwrap();
        let unreadable = next.data["sequence"].as_u64();
        let number = unreadable.or_else(|| next.data["event"]["sequence"].as_u64());
        said.push((next.event, number.unwrap(), next.id.is_some()));
    }
    let expected = [
        ("fault_event", 1, true),
        // Without an id, so that a client which loses the stream here is told again.
        ("unreadable_event", 2, false),
        ("fault_event", 3, true),
        ("fault_event", 4, true),
    ];
    assert_eq!(
        said,
        expected.map(|(event, number, has_id)| (event.to_owned(), number, has_id))
    );
}

#[tokio::test(start_paused = true)]
async fn a_newest_event_that_cannot_be_read_is_told_to_one_that_comes_back() {
    let mut site = Site::new();
    site.until_clear();
    spoil(&site, "sequence = 3");
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    // Which event is the last one of the rule is not known then.
    assert_eq!(snapshot["last_events"], Json::Null);
    assert_eq!(snapshot["event_log"], with_unreadable(1));
    assert_eq!(snapshot["newest"], 3);
    let last_id = follower.last_id.clone().unwrap();
    assert!(last_id.starts_with("2."), "{last_id}");

    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    follower.expect("snapshot").await;
    let unreadable = follower.expect("unreadable_event").await;
    assert_eq!(unreadable, json!({"sequence": 3}));
    site.until_fault();
    follower.expect("changes").await;
    let event = follower.expect("fault_event").await;
    assert_eq!(event["event"]["sequence"], 4);
}

#[tokio::test(start_paused = true)]
async fn after_an_event_that_cannot_be_read_a_store_that_was_replaced_is_noticed_too() {
    for replace in [
        // The event before it is another one.
        "UPDATE faults_event SET read_utc_us = read_utc_us + 1 WHERE sequence = 2",
        // It is there again, and can be read: an event that the client never got.
        "UPDATE faults_event SET outputs = '[]' WHERE sequence = 3",
        // It is gone.
        "DELETE FROM faults_event WHERE sequence = 3",
    ] {
        let mut site = Site::new();
        site.until_clear();
        let mut api = Api::new(&site);
        let first = ids(&mut api).await.swap_remove(0);
        spoil(&site, "sequence = 3");
        let mut follower = Follower::open(&mut api, Some(&first)).await;
        follower.expect("snapshot").await;
        follower.expect("fault_event").await;
        follower.expect("unreadable_event").await;
        sleep(Duration::from_secs(3)).await;

        site.sqlite().execute(replace, []).unwrap();
        let reset = loop {
            let said = follower.next().await.unwrap();
            if said.event != "event_log" {
                break said;
            }
        };
        assert_eq!(reset.event, "reset");
        assert_eq!(
            reset.data,
            json!({"because": "events_replaced"}),
            "{replace}"
        );
        follower.expect("snapshot").await;
    }
}

#[tokio::test(start_paused = true)]
async fn when_all_the_newest_events_cannot_be_read_nothing_is_left_out() {
    let (site, count) = with_many_events();
    spoil(&site, "sequence > 5");
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let last_id = follower.last_id.clone();
    // The last one that can be read is too far back to look for it every second.
    assert_eq!(last_id.as_deref(), Some("0"));
    let mut follower = Follower::open(&mut api, last_id.as_deref()).await;
    follower.expect("snapshot").await;
    for number in 1..=count {
        let said = follower.next().await.unwrap();
        let name = if number <= 5 {
            "fault_event"
        } else {
            "unreadable_event"
        };
        assert_eq!(said.event, name, "{number}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_fault_that_cannot_be_read_is_not_gone_without_a_word_when_the_rule_is_clear_again() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let mut api = Api::new(&site);
    let mut early = Tap::open(&api, None).await;
    assert_eq!(
        early.expect("snapshot").await["event_log"],
        json!({"is": "complete"})
    );

    // It goes bad long after it was stored, and after everybody has read it.
    for _ in 0..4 {
        site.frame(true, true);
    }
    site.wait_for_events(5);
    listen(&mut early, Duration::from_secs(5)).await;
    spoil(&site, "sequence = 4");
    let began = Instant::now();
    let told = next_of(&mut early, "event_log").await;
    assert!(began.elapsed() <= two_ticks());
    assert_eq!(told.data["event_log"], with_unreadable(1));
    assert_eq!(told.data["newest"], 5);

    let mut late = Tap::open(&api, None).await;
    let snapshot = late.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], with_unreadable(1));
    assert_eq!(snapshot["rules"][0]["now"]["answer"]["says"], "clear");
    let last = &snapshot["last_events"][0];
    assert_eq!(
        (&last["sequence"], &last["answer"]["says"]),
        (&json!(5), &json!("clear"))
    );
    for query in ["", "?after=4", "?after=5", "?limit=1"] {
        let list = api.get(&format!("/api/v0/events{query}")).await.json();
        assert_eq!(list["event_log"], with_unreadable(1), "{query}");
    }

    mend(&site);
    let told = next_of(&mut late, "event_log").await;
    assert_eq!(told.data["event_log"], json!({"is": "complete"}));
}

#[tokio::test(start_paused = true)]
async fn the_list_tells_of_an_unreadable_event_from_its_first_answer_on() {
    for the_node_had_none in [false, true] {
        let mut site = Site::new();
        site.until_clear();
        site.until_fault();
        spoil(&site, "sequence = 2");
        let mut api = Api::new(&site);
        let hanging = api.app.events.hang().await;
        let store = async {
            if the_node_had_none {
                // Its question gave up at eight seconds, and the next one is behind that of the client.
                sleep(Duration::from_millis(700)).await;
            }
            drop(hanging);
        };
        if the_node_had_none {
            sleep(Duration::from_millis(7_500)).await;
        }
        let (list, ()) = tokio::join!(api.get("/api/v0/events?after=2"), store);
        assert_eq!(list.json()["event_log"], with_unreadable(1));
    }
}

/// Looks until this many are known.
fn look_until(inspection: &mut Inspection, events: &EventReader, count: u64) {
    for look in 0.. {
        inspection.go_on(events, |_| false).unwrap();
        if inspection.unreadable() == count {
            return;
        }
        assert!(look < 10, "{inspection:?}");
    }
}

#[test]
fn an_unreadable_event_that_is_gone_is_not_missed_any_more() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let events = site.reader();
    spoil(&site, "sequence IN (2, 4)");
    let mut inspection = Inspection::default();
    look_until(&mut inspection, &events, 2);
    let delete = |which: &str| {
        let delete = format!("DELETE FROM faults_event WHERE sequence = {which}");
        site.sqlite().execute(&delete, []).unwrap();
    };
    delete("4");
    look_until(&mut inspection, &events, 1);
    delete("2");
    look_until(&mut inspection, &events, 0);
}

#[test]
fn when_the_event_goes_bad_at_which_the_look_goes_on_none_is_forgotten() {
    let (site, _) = with_many_events();
    let events = site.reader();
    spoil(&site, "sequence = 3");
    let mut inspection = Inspection::default();
    look_until(&mut inspection, &events, 1);
    // The look ended there. A store that is another one by now looks the same from here.
    spoil(&site, "sequence = 100");
    for _ in 0..10 {
        inspection.go_on(&events, |_| false).unwrap();
        assert!(inspection.unreadable() >= 1);
    }
    look_until(&mut inspection, &events, 2);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_ends_before_an_unreadable_event_is_not_complete_whenever_that_was_stored() {
    let mut site = Site::new();
    site.until_clear();
    spoil(&site, "sequence = 2");
    let mut site = site.restart();
    site.frame_as_is();
    let mut api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    // It is of before the start, and those since then are all there.
    let complete = json!({"is": "complete"});
    assert_eq!(tap.expect("snapshot").await["event_log"], complete);
    assert!(of_events(listen(&mut tap, Duration::from_secs(5)).await).is_empty());
    let list = api.get("/api/v0/events?after=2").await.json();
    assert_eq!(
        (&list["event_log"], &list["more"]),
        (&complete, &json!(false))
    );
    let list = api.get("/api/v0/events?limit=1").await.json();
    assert_eq!(
        (&list["event_log"], &list["more"]),
        (&complete, &json!(true))
    );

    let list = api.get("/api/v0/events").await.json();
    assert_eq!(list["events"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&list["event_log"], &list["more"]),
        (&with_unreadable(1), &json!(true))
    );
}

#[tokio::test(start_paused = true)]
async fn among_many_events_every_one_that_cannot_be_read_is_found_in_time() {
    let (site, count) = with_many_events();
    assert!(count > 200);
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    tap.expect("snapshot").await;
    sleep(Duration::from_secs(5)).await;
    // More in a row than one look takes, and some on their own.
    let which = format!("sequence BETWEEN 20 AND 140 OR sequence IN (3, 7, {count})");
    spoil(&site, &which);
    let said = of_events(listen(&mut tap, Duration::from_secs(12)).await);
    assert_eq!(said.last().unwrap().data["event_log"], with_unreadable(124));
    // Those that were found stay while the events are looked at again and again.
    let said = of_events(listen(&mut tap, Duration::from_secs(30)).await);
    assert!(said.is_empty(), "{}", said[0]);

    mend(&site);
    let said = of_events(listen(&mut tap, Duration::from_secs(12)).await);
    assert_eq!(
        said.last().unwrap().data["event_log"],
        json!({"is": "complete"})
    );
}

#[tokio::test(start_paused = true)]
async fn after_a_reset_the_newest_event_is_that_of_the_store_as_it_is_now() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let mut api = Api::new(&site);
    let gone = ids(&mut api).await.swap_remove(2);
    sleep(Duration::from_millis(2_300)).await;
    // The client finds out before the node does, whose own question hangs.
    let delete = "DELETE FROM faults_event WHERE sequence > 2";
    site.sqlite().execute(delete, []).unwrap();
    let mut tap = Tap::open(&api, Some(&gone)).await;
    tap.expect("snapshot").await;
    sleep(Duration::from_millis(200)).await;
    let hanging = api.app.events.hang().await;
    next_of(&mut tap, "reset").await;
    let snapshot = tap.expect("snapshot").await;
    assert_eq!(snapshot["last_events"][0]["sequence"], 2);
    assert_eq!(snapshot["newest"], 2);
    drop(hanging);

    for _ in 0..4 {
        site.frame(true, true);
    }
    site.wait_for_events(5);
    listen(&mut tap, Duration::from_secs(3)).await;
    spoil(&site, "sequence = 1");
    let told = next_of(&mut tap, "event_log").await;
    assert_eq!(told.data["newest"], 5);
}
