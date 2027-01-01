//! Events that are there and cannot be read.

use std::fs;
use std::io::Write;
use std::num::NonZeroUsize;
use std::time::Duration;

use kelva_faults::store::StoreError;
use serde_json::{Value as Json, json};
use tokio::time::sleep;

use super::going_on::{events_up_to, ids, with_many_events};
use super::store::{an_hour_later, listen, next_of, numbers, of_events};
use crate::tests::support::*;

#[tokio::test(start_paused = true)]
async fn an_event_that_cannot_be_read_is_named_and_the_next_ones_come() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    site.spoil("sequence = 2");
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
    site.spoil("sequence = 3");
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
    // The last one of the other fan. The newest event of all can be read.
    let mut site = Site::with_the_event_of_another_fan();
    site.until_clear();
    site.spoil("sequence = 1");
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    assert_eq!(tap.expect("snapshot").await["last_events"], Json::Null);
    site.mend("sequence = 1");
    sleep(Duration::from_secs(2)).await;
    let mut tap = Tap::open(&api, None).await;
    let last = tap.expect("snapshot").await["last_events"].clone();
    // Only that of the rule that runs.
    assert_eq!(
        (last[0]["sequence"].as_u64(), last.as_array().unwrap().len()),
        (Some(5), 1)
    );
}

#[tokio::test(start_paused = true)]
async fn after_an_event_that_cannot_be_read_a_store_that_was_replaced_is_noticed_too() {
    let replacements: [fn(&Site); 3] = [
        // The event before it is another one.
        |site| site.replace("sequence = 2", &an_hour_later()),
        // It is there again, and can be read: an event that the client never got.
        |site| site.mend("sequence = 3"),
        // It is gone.
        |site| site.remove("sequence = 3"),
    ];
    for (number, replace) in replacements.into_iter().enumerate() {
        let mut site = Site::new();
        site.until_clear();
        let mut api = Api::new(&site);
        let first = ids(&mut api).await.swap_remove(0);
        site.spoil("sequence = 3");
        let mut follower = Follower::open(&mut api, Some(&first)).await;
        follower.expect("snapshot").await;
        follower.expect("fault_event").await;
        follower.expect("unreadable_event").await;
        follower.expect("heartbeat").await;

        replace(&site);
        let reset = follower.expect_after_heartbeats("reset").await;
        assert_eq!(reset, json!({"because": "events_replaced"}), "{number}");
        follower.expect("snapshot").await;
    }
}

#[tokio::test(start_paused = true)]
async fn when_all_the_newest_events_cannot_be_read_nothing_is_left_out() {
    let (site, count) = with_many_events();
    site.spoil("sequence > 5");
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let last_id = follower.last_id.clone();
    // The last one that can be read is too far back to look for it every second.
    assert_eq!(last_id.as_deref(), Some("0"));
    let mut follower = Follower::open(&mut api, last_id.as_deref()).await;
    follower.expect("snapshot").await;
    for number in events_up_to(count) {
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
    site.go_back_to(2);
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
    site.wait_for_events(3);
    listen(&mut tap, Duration::from_secs(3)).await;
    site.let_storing_fail(true);
    site.until_fault_waits();
    let told = next_of(&mut tap, "event_log").await;
    assert_eq!(told.data["newest"], 3);
}

#[tokio::test(start_paused = true)]
async fn a_page_that_ends_before_an_unreadable_event_says_so() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    site.spoil("sequence = 3");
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

/// Overwrites the page of the file that this event is on, as a disk does that goes bad. Gives the numbers of the events that
/// cannot be read now.
fn damage(site: &Site, sequence: u64) -> Vec<u64> {
    let sqlite = site.sqlite();
    // After so many events the store itself moves its log into the file. SQLite refuses a second checkpoint at once while one
    // runs, so this one is asked for again until it is done.
    wait_until(|| {
        let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
        let is_busy: i64 = sqlite.query_row(checkpoint, [], |row| row.get(0)).unwrap();
        is_busy == 0
    });
    // A page that is still in the log is read from there, and the damage below would reach nobody.
    let log = site.folder.file().with_file_name("node.db-wal");
    assert_eq!(fs::metadata(log).unwrap().len(), 0);
    let size: i64 = sqlite
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    let size = usize::try_from(size).unwrap();
    // The end of its body and its hash follow each other only there.
    let end = "SELECT substr(body, -20), hash FROM base_journal WHERE sequence = ?";
    let end: (String, Vec<u8>) = sqlite
        .query_row(end, [sequence.cast_signed()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    let end = [end.0.into_bytes(), end.1].concat();
    let mut file = fs::read(site.folder.file()).unwrap();
    let mut places = file.windows(end.len()).enumerate();
    let (place, _) = places.find(|(_, bytes)| *bytes == end).unwrap();
    assert!(places.all(|(_, bytes)| bytes != end));
    let page = place / size * size;
    file[page..page + size].fill(0xff);
    // In place, because the node has the file open.
    let mut opened = fs::OpenOptions::new().write(true).open(site.folder.file());
    opened.as_mut().unwrap().write_all(&file).unwrap();

    let reader = site.reader();
    let is_damaged = |number: &u64| {
        let page = reader.after(number - 1, NonZeroUsize::MIN);
        matches!(page, Err(StoreError::Unreadable { sequence, .. }) if sequence == *number)
    };
    let damaged = (1..=reader.newest().unwrap()).filter(is_damaged);
    damaged.collect()
}

#[tokio::test(start_paused = true)]
async fn a_damaged_part_of_the_file_keeps_no_other_event_from_anybody() {
    let (mut site, count) = with_many_events();
    // The last event of the other fan is on it.
    let damaged = damage(&site, 1);
    assert!(damaged[0] == 1 && damaged.len() < 10, "{damaged:?}");
    let mut api = Api::new(&site);

    let mut tap = Tap::open(&api, None).await;
    let snapshot = tap.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], json!({"is": "all_stored"}));
    assert_eq!(snapshot["newest"], count);
    assert_eq!(snapshot["last_events"], Json::Null);

    for _ in 0..5 {
        site.frame(false, false);
    }
    for _ in 0..4 {
        site.frame(true, false);
    }
    let newest = site.reader().newest().unwrap();
    assert!(newest > count + 1);
    let said = listen(&mut tap, Duration::from_secs(5)).await;
    let events = of_events(said);
    let all: Vec<u64> = (count + 1..=newest).collect();
    assert_eq!(numbers(&events), all);
    let fault = &events.last().unwrap().data;
    assert_eq!(fault["event"]["answer"]["says"], "fault");

    // One that reads through it is told which ones are lost to it, and gets every other one.
    let mut follower = Follower::open(&mut api, Some("0")).await;
    follower.expect("snapshot").await;
    for number in events_up_to(newest) {
        let said = follower.next().await.unwrap();
        let (name, sequence) = if damaged.contains(&number) {
            ("unreadable_event", &said.data["sequence"])
        } else {
            ("fault_event", &said.data["event"]["sequence"])
        };
        assert_eq!((&*said.event, sequence), (name, &json!(number)));
    }
    let list = api.get("/api/v0/events?after=150&limit=500").await.json();
    let last = list["events"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["sequence"], &list["more"]),
        (&json!(newest), &json!(false))
    );
    let refused = api.get("/api/v0/events").await;
    assert_eq!(
        (refused.status, &*refused.code()),
        (500, "unreadable_event")
    );
}
