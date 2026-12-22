//! Events that are there and cannot be read.

use std::fs;
use std::io::Write;
use std::num::NonZeroUsize;
use std::time::Duration;

use kelva_faults::store::StoreError;
use serde_json::{Value as Json, json};
use tokio::time::sleep;

use super::going_on::{ids, with_many_events};
use super::store::{listen, next_of, numbers, of_events};
use crate::tests::support::*;

/// Makes some events unreadable, as a disk does that goes bad.
fn spoil(site: &Site, which: &str) {
    let spoil = format!("UPDATE faults_event SET outputs = 'nonsense' WHERE {which}");
    site.sqlite().execute(&spoil, []).unwrap();
}

/// Makes the event the only one of a rule on other equipment, and so the last one there.
fn move_to_another_rule(site: &Site, sequence: u64) {
    let other = equipment(2);
    let change =
        format!("UPDATE faults_event SET equipment = '{other}' WHERE sequence = {sequence}");
    site.sqlite().execute(&change, []).unwrap();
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
async fn the_last_events_are_there_again_once_they_can_be_read() {
    let mut site = Site::new();
    site.until_clear();
    // The last one of another rule. The newest event of all can be read.
    move_to_another_rule(&site, 1);
    spoil(&site, "sequence = 1");
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    assert_eq!(tap.expect("snapshot").await["last_events"], Json::Null);
    let mend = "UPDATE faults_event SET outputs = '[]' WHERE sequence = 1";
    site.sqlite().execute(mend, []).unwrap();
    sleep(Duration::from_secs(2)).await;
    let mut tap = Tap::open(&api, None).await;
    let last = tap.expect("snapshot").await["last_events"].clone();
    assert_eq!(last[0]["sequence"], 3);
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
        follower.expect("heartbeat").await;

        site.sqlite().execute(replace, []).unwrap();
        let reset = follower.expect_after_heartbeats("reset").await;
        assert_eq!(reset, json!({"because": "events_replaced"}), "{replace}");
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
    site.let_storing_fail(true);
    site.until_fault_waits();
    let told = next_of(&mut tap, "event_log").await;
    assert_eq!(told.data["newest"], 5);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_ends_before_an_unreadable_event_says_so() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    spoil(&site, "sequence = 3");
    let mut api = Api::new(&site);
    for (query, count, more, ends_before_unreadable) in [
        ("", 2, true, true),
        ("?limit=2", 2, true, false),
        ("?limit=1", 1, true, false),
        ("?after=3", 1, false, false),
        ("?after=4", 0, false, false),
    ] {
        let list = api.get(&format!("/api/v0/events{query}")).await.json();
        assert_eq!(list["events"].as_array().unwrap().len(), count, "{query}");
        assert_eq!(list["more"], more, "{query}");
        assert_eq!(
            list["ends_before_unreadable"], ends_before_unreadable,
            "{query}"
        );
        // All the same, every event got into the store.
        assert_eq!(list["event_log"], json!({"is": "all_stored"}));
    }
}

/// Overwrites the page of the file that this event is on, as a disk does that goes bad.
fn damage(site: &Site, sequence: u64) {
    let sqlite = site.sqlite();
    let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
    let is_busy: i64 = sqlite.query_row(checkpoint, [], |row| row.get(0)).unwrap();
    assert_eq!(is_busy, 0);
    let number = |query: &str| -> i64 { sqlite.query_row(query, [], |row| row.get(0)).unwrap() };
    let size = usize::try_from(number("PRAGMA page_size")).unwrap();
    // The time is in the file as it is, and no other event has it.
    let time = format!("SELECT read_utc_us FROM faults_event WHERE sequence = {sequence}");
    let time = number(&time).to_be_bytes();
    let mut file = fs::read(site.folder.file()).unwrap();
    let mut places = file.windows(time.len()).enumerate();
    let (place, _) = places.find(|(_, bytes)| *bytes == time).unwrap();
    assert!(places.all(|(_, bytes)| bytes != time));
    let page = place / size * size;
    file[page..page + size].fill(0xff);
    // In place, because the node has the file open.
    let mut opened = fs::OpenOptions::new().write(true).open(site.folder.file());
    opened.as_mut().unwrap().write_all(&file).unwrap();

    let one = NonZeroUsize::MIN;
    let error = site.reader().after(sequence - 1, one).unwrap_err();
    assert!(matches!(error, StoreError::Sqlite(_)), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_damaged_part_of_the_file_keeps_no_later_event_from_anybody() {
    let (mut site, count) = with_many_events();
    // The last event of another rule is on it.
    move_to_another_rule(&site, 100);
    damage(&site, 100);
    let mut api = Api::new(&site);

    let mut tap = Tap::open(&api, None).await;
    let snapshot = tap.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], json!({"is": "all_stored"}));
    assert_eq!(snapshot["newest"], count);
    assert_eq!(snapshot["last_events"], Json::Null);
    // One that has to read through it is told so, and hears of everything else.
    let mut stuck = Tap::open(&api, Some("0")).await;
    stuck.expect("snapshot").await;
    let unavailable = json!({"is": "unavailable", "cause": "failed", "table": null});
    let told = next_of(&mut stuck, "event_log").await;
    assert_eq!(told.data["event_log"], unavailable);

    for _ in 0..5 {
        site.frame(false, false);
    }
    for _ in 0..4 {
        site.frame(true, false);
    }
    let newest = crate::place::newest(&site.reader()).unwrap();
    assert!(newest > count + 1);
    let said = listen(&mut tap, Duration::from_secs(5)).await;
    let events = of_events(said);
    let all: Vec<u64> = (count + 1..=newest).collect();
    assert_eq!(numbers(&events), all);
    let fault = &events.last().unwrap().data;
    assert_eq!(fault["event"]["answer"]["says"], "fault");
    let changes = next_of(&mut stuck, "changes").await;
    assert_eq!(changes.data["rules"][0]["now"]["answer"]["says"], "fault");

    let list = api.get("/api/v0/events?after=150&limit=500").await.json();
    let last = list["events"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["sequence"], &list["more"]),
        (&json!(newest), &json!(false))
    );
    let refused = api.get("/api/v0/events?after=99").await;
    assert_eq!(
        (refused.status, &*refused.code()),
        (503, "events_unavailable")
    );
}
