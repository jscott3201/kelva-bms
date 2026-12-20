//! A store of events that is slow, hangs, fails or is not the one that it was.

use std::fs;
use std::time::Duration;

use kelva_faults::reader::EventReader;
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use serde_json::{Value as Json, json};
use tokio::sync::OwnedMutexGuard;
use tokio::time::{Instant, sleep, timeout};

use super::going_on::{ids, missed, with_many_events};
use super::shown;
use crate::limits::Limits;
use crate::tests::support::*;

/// The longest way of a change to a client that reads: until the next reading, and one more for the rest.
fn two_ticks() -> Duration {
    Limits::default().tick * 2
}

fn unavailable(cause: &str) -> Json {
    json!({"is": "unavailable", "cause": cause})
}

/// The next message with this name, whatever comes before it.
async fn next_of(tap: &mut Tap, event: &str) -> Said {
    loop {
        let said = tap.next().await.unwrap();
        assert_ne!(said.event, "closing", "{said}");
        if said.event == event {
            return said;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn while_the_store_hangs_all_the_rest_comes_as_fast_as_ever() {
    let mut site = Site::new();
    site.until_clear();
    for last_id in [None, Some("0")] {
        let api = Api::new(&site);
        let mut tap = Tap::open(&api, last_id).await;
        tap.expect("snapshot").await;
        let _hanging = api.app.events.hang().await;

        let began = Instant::now();
        let mut heard = Vec::new();
        for number in 0..40_u32 {
            let at = site.clock.clock().now();
            let reason = format!("no answer {number}");
            let reason = FieldText::new(&reason);
            site.intake.mark_down(point(MODE), reason, at).unwrap();
            let changed = Instant::now();
            loop {
                let said = tap.next().await.unwrap();
                heard.push((said.event.clone(), began.elapsed()));
                let shown = (said.event == "changes").then(|| shown(&said.data, MODE));
                if let Some(Some(point)) = shown {
                    assert_eq!(
                        point["state"]["reason"]["untrusted"],
                        format!("no answer {number}")
                    );
                    break;
                }
            }
            assert!(changed.elapsed() <= two_ticks(), "{number}");
        }
        let times = |event: &str| -> Vec<Duration> {
            let heard = heard.iter().filter(|(name, _)| name == event);
            heard.map(|(_, at)| *at).collect()
        };
        // Once, when the first question had no answer for so long.
        let [told] = times("event_log")[..] else {
            panic!("{heard:?}");
        };
        assert!(told <= Limits::default().store_time + two_ticks());
        let heartbeats = times("heartbeat");
        assert_eq!(heartbeats.len(), 2);
        for (at, due) in heartbeats.iter().zip([15, 30]) {
            let due = Duration::from_secs(due);
            assert!((due..=due + two_ticks()).contains(at), "{at:?}");
        }
        assert!(times("closing").is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn what_a_rule_says_comes_while_the_store_hangs_and_its_event_when_it_is_back() {
    let mut site = Site::new();
    site.until_clear();
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, None).await;
    tap.expect("snapshot").await;
    let hanging = api.app.events.hang().await;
    let said = next_of(&mut tap, "event_log").await;
    assert_eq!(said.data["event_log"], unavailable("took_too_long"));
    assert_eq!(said.data["at"], "2027-01-15T08:00:25.000000Z");

    site.until_fault();
    let began = Instant::now();
    let changes = tap.expect("changes").await;
    assert!(began.elapsed() <= two_ticks());
    assert_eq!(changes["rules"][0]["now"]["answer"]["says"], "fault");

    drop(hanging);
    let back = Instant::now();
    let readable = next_of(&mut tap, "event_log").await;
    assert_eq!(readable.data["event_log"], json!({"is": "complete"}));
    let event = tap.expect("fault_event").await;
    assert_eq!(event["event"]["sequence"], 4);
    assert!(back.elapsed() <= Limits::default().store_time + two_ticks());
}

/// Everything that comes in this time.
async fn listen(tap: &mut Tap, time: Duration) -> Vec<Said> {
    let mut heard = Vec::new();
    let _ = timeout(time, async {
        loop {
            heard.push(tap.next().await.unwrap());
        }
    })
    .await;
    heard
}

/// The events among these, and what was said of the store of events.
fn of_events(said: Vec<Said>) -> Vec<Said> {
    let is_of_events = |said: &Said| {
        assert_ne!(said.event, "closing", "{said}");
        !["changes", "heartbeat"].contains(&&*said.event)
    };
    said.into_iter().filter(is_of_events).collect()
}

/// Follows a stream that was opened while the store hangs, and lets the store go on after some time in which
/// the fan failed. Gives what was said of events from then on.
async fn open_while_it_hangs(
    site: &mut Site,
    api: &Api,
    hanging: OwnedMutexGuard<EventReader>,
    last_id: Option<&str>,
) -> Vec<Said> {
    let began = Instant::now();
    let mut tap = Tap::open(api, last_id).await;
    let snapshot = tap.next().await.unwrap();
    assert!(began.elapsed() <= two_ticks());
    assert_eq!(snapshot.event, "snapshot");
    assert_eq!(snapshot.data["points"].as_array().unwrap().len(), 7);
    assert_eq!(snapshot.data["rules"].as_array().unwrap().len(), 1);
    let mut stands = snapshot.data["event_log"].clone();
    if stands != unavailable("took_too_long") {
        stands = next_of(&mut tap, "event_log").await.data["event_log"].clone();
    }
    assert_eq!(stands, unavailable("took_too_long"));
    assert!(began.elapsed() <= Limits::default().store_time + two_ticks());

    site.until_fault();
    let meanwhile = listen(&mut tap, Duration::from_secs(20)).await;
    assert!(of_events(meanwhile).is_empty());
    drop(hanging);
    of_events(listen(&mut tap, Duration::from_secs(20)).await)
}

/// The numbers of the events among these, which are all that is there.
fn numbers(said: &[Said]) -> Vec<u64> {
    let numbers = said.iter().map(|said| {
        assert_eq!(said.event, "fault_event", "{said}");
        assert_eq!(said.id.as_deref(), said.data["event"]["id"].as_str());
        said.data["event"]["sequence"].as_u64().unwrap()
    });
    numbers.collect()
}

#[tokio::test(start_paused = true)]
async fn one_that_comes_while_the_store_hangs_gets_every_event_from_its_place_on() {
    for (after, expected) in [(0_usize, &[1, 2, 3, 4][..]), (2, &[3, 4]), (3, &[4])] {
        let mut site = Site::new();
        site.until_clear();
        let mut api = Api::new(&site);
        let ids = ids(&mut api).await;
        let last_id = after.checked_sub(1).map_or("0", |last| &*ids[last]);
        let hanging = api.app.events.hang().await;
        let said = open_while_it_hangs(&mut site, &api, hanging, Some(last_id)).await;
        assert_eq!(said[0].data["event_log"], json!({"is": "complete"}));
        assert_eq!(numbers(&said[1..]), expected, "{after}");
    }
}

#[tokio::test(start_paused = true)]
async fn one_that_begins_with_now_while_the_store_hangs_misses_nothing_from_then_on() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    ids(&mut api).await;
    sleep(Duration::from_secs(2)).await;
    let hanging = api.app.events.hang().await;
    let said = open_while_it_hangs(&mut site, &api, hanging, None).await;
    assert_eq!(said[0].data["event_log"], json!({"is": "complete"}));
    assert_eq!(numbers(&said[1..]), [4]);
}

#[tokio::test(start_paused = true)]
async fn one_that_begins_before_the_first_answer_of_the_store_misses_nothing_of_this_session() {
    // More of them than one look back takes, and those of an earlier session before them.
    let (site, earlier) = with_many_events();
    let mut site = site.restart();
    for number in 0..120 {
        site.frame(false, false);
        let wrong = Value::Number(f64::from(number));
        site.take(COMMAND, Value::Boolean(false));
        site.take(STATUS, wrong);
        site.frame_as_is();
    }
    let api = Api::new(&site);
    let hanging = api.app.events.hang().await;
    let began = Instant::now();
    let mut tap = Tap::open(&api, None).await;
    let snapshot = tap.next().await.unwrap();
    assert!(began.elapsed() <= two_ticks());
    assert_eq!(snapshot.id, None);
    assert_eq!(snapshot.data["last_events"], Json::Null);
    assert_eq!(snapshot.data["event_log"], unavailable("took_too_long"));
    drop(hanging);

    let readable = next_of(&mut tap, "event_log").await;
    assert_eq!(readable.data["event_log"], json!({"is": "complete"}));
    // From here on the client has a place to come back to.
    let place = readable.id.unwrap();
    assert!(place.starts_with(&format!("{earlier}.1.")), "{place}");
    let said = of_events(listen(&mut tap, Duration::from_secs(20)).await);
    let newest = crate::place::newest(&site.reader()).unwrap();
    let all: Vec<u64> = (earlier + 1..=newest).collect();
    assert!(all.len() > 200);
    assert_eq!(numbers(&said), all);
}

#[tokio::test(start_paused = true)]
async fn an_id_that_nobody_knows_is_found_out_when_the_store_is_back() {
    for unknown in ["3.9.5", "nonsense"] {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        sleep(Duration::from_secs(2)).await;
        let hanging = api.app.events.hang().await;
        let said = open_while_it_hangs(&mut site, &api, hanging, Some(unknown)).await;
        let names: Vec<_> = said.iter().map(|said| &*said.event).collect();
        let rest = names.strip_prefix(&["event_log"]).unwrap_or(&names);
        assert_eq!(rest, ["reset", "snapshot"], "{unknown}");
        let reset = &said[said.len() - 2];
        assert_eq!(reset.data, json!({"because": "unknown_event"}));
        let snapshot = said.last().unwrap();
        assert_eq!(snapshot.data["event_log"], json!({"is": "complete"}));
        assert!(snapshot.id.as_ref().unwrap().starts_with("4."));
        assert_eq!(snapshot.data["last_events"][0]["sequence"], 4);
    }
}

#[tokio::test(start_paused = true)]
async fn a_store_that_is_broken_is_no_reason_to_have_no_stream() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let last_id = ids(&mut api).await.swap_remove(1);
    let rename = |from: &str, to: &str| {
        let rename = format!("ALTER TABLE {from} RENAME TO {to}");
        site.sqlite().execute(&rename, []).unwrap();
    };
    rename("faults_event", "away");
    sleep(Duration::from_secs(2)).await;
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], unavailable("failed"));
    assert_eq!(snapshot["last_events"], Json::Null);
    site.take(COUNTER, Value::Number(1.0));
    follower.expect("changes").await;
    follower.expect("heartbeat").await;

    rename("away", "faults_event");
    let readable = follower.expect("event_log").await;
    assert_eq!(readable["event_log"], json!({"is": "complete"}));
    let event = follower.expect("fault_event").await;
    assert_eq!(event["event"]["sequence"], 3);
}

#[tokio::test(start_paused = true)]
async fn with_much_to_catch_up_on_a_change_comes_as_fast_as_ever_and_no_event_is_left_out() {
    let (site, count) = with_many_events();
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, Some("0")).await;
    tap.expect("snapshot").await;
    let began = Instant::now();
    let mut events = Vec::new();
    let mut number = 0.0;
    let mut changed = None;
    while events.len() < usize::try_from(count).unwrap() {
        let since = changed.get_or_insert_with(|| {
            number += 1.0;
            site.take(COUNTER, Value::Number(number));
            Instant::now()
        });
        let said = tap.next().await.unwrap();
        match &*said.event {
            "fault_event" => events.push(said.data["event"]["sequence"].as_u64().unwrap()),
            "changes" => {
                let point = shown(&said.data, COUNTER).unwrap();
                assert_eq!(point["state"]["value"]["number"], number);
                assert!(since.elapsed() <= two_ticks(), "{:?}", since.elapsed());
                changed = None;
            }
            "heartbeat" => {}
            _ => panic!("{said}"),
        }
        // A client that takes its time with each one.
        sleep(Duration::from_millis(150)).await;
    }
    let all: Vec<u64> = (1..=count).collect();
    assert_eq!(events, all);
    assert!(began.elapsed() > Duration::from_secs(30));
    assert!(number > 25.0, "{number}");
}

#[tokio::test(start_paused = true)]
async fn one_that_takes_a_message_a_second_hears_of_points_and_of_events() {
    let (site, _) = with_many_events();
    let api = Api::new(&site);
    let mut tap = Tap::open(&api, Some("0")).await;
    tap.expect("snapshot").await;
    let (mut changes, mut events, mut heartbeats) = (0, 0, 0);
    let mut reasons = Vec::new();
    for number in 0..60_u32 {
        site.take(COUNTER, Value::Number(f64::from(number)));
        // A change that comes once, on the turn of either.
        if number % 5 == 0 {
            let at = site.clock.clock().now();
            let reason = FieldText::new(&format!("no answer {number}"));
            site.intake.mark_down(point(MODE), reason, at).unwrap();
        }
        sleep(Duration::from_secs(1)).await;
        for said in tap.next_all().await.unwrap() {
            match &*said.event {
                "changes" => {
                    changes += 1;
                    if let Some(point) = shown(&said.data, MODE) {
                        reasons.push(point["state"]["reason"]["untrusted"].clone());
                    }
                }
                "fault_event" => events += 1,
                "heartbeat" => heartbeats += 1,
                _ => panic!("{said}"),
            }
        }
    }
    assert!(changes >= 29, "{changes}");
    assert!(events >= 29, "{events}");
    assert_eq!(heartbeats, 3);
    let all: Vec<_> = (0..60)
        .step_by(5)
        .map(|n| format!("no answer {n}"))
        .collect();
    assert_eq!(reasons, all);
}

#[tokio::test(start_paused = true)]
async fn when_the_store_failed_only_one_question_the_events_come_all_the_same() {
    let mut site = Site::new();
    site.until_clear();
    let api = Api::new(&site);
    // The stream asks half a second before the node does. The store is back when only the first had to give up.
    sleep(Duration::from_millis(2_500)).await;
    let hanging = api.app.events.hang().await;
    let mut tap = Tap::open(&api, Some("0")).await;
    tap.expect("snapshot").await;
    let trouble = next_of(&mut tap, "event_log").await;
    assert_eq!(trouble.data["event_log"], unavailable("took_too_long"));
    drop(hanging);
    let said = of_events(listen(&mut tap, Duration::from_secs(3)).await);
    assert_eq!(said[0].data["event_log"], json!({"is": "complete"}));
    assert_eq!(numbers(&said[1..]), [1, 2, 3]);
}

#[tokio::test(start_paused = true)]
async fn the_end_of_the_node_does_not_wait_for_a_store_that_hangs() {
    let mut site = Site::new();
    site.until_clear();
    for last_id in [None, Some("0")] {
        let api = Api::new(&site);
        let mut tap = Tap::open(&api, last_id).await;
        let _hanging = api.app.events.hang().await;
        tap.expect("snapshot").await;
        listen(&mut tap, Duration::from_secs(3)).await;
        let began = Instant::now();
        api.stop();
        assert_eq!(tap.expect("closing").await, json!({"code": "stopping"}));
        assert_eq!(tap.next().await, None);
        assert_eq!(began.elapsed(), Duration::ZERO);
    }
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
    let spoil = "UPDATE faults_event SET outputs = 'nonsense' WHERE sequence = 3";
    site.sqlite().execute(spoil, []).unwrap();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    // Which event is the last one of the rule is not known then.
    assert_eq!(snapshot["last_events"], Json::Null);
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

/// Waits for a reset, and gives the number of the last event in the snapshot after it.
async fn until_reset(follower: &mut Follower) -> Json {
    let began = Instant::now();
    let reset = follower.expect_after_heartbeats("reset").await;
    assert_eq!(reset, json!({"because": "events_replaced"}));
    assert!(began.elapsed() <= two_ticks());
    let snapshot = follower.expect("snapshot").await;
    snapshot["last_events"][0]["sequence"].clone()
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
    assert_eq!(until_reset(&mut follower).await, 1);
    assert!(follower.last_id.unwrap().starts_with("1."));
}

#[tokio::test(start_paused = true)]
async fn other_events_with_the_same_numbers_are_noticed_without_a_new_one() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    let before = follower.last_id.clone();
    let replace = "UPDATE faults_event SET read_utc_us = read_utc_us + 1";
    site.sqlite().execute(replace, []).unwrap();
    assert_eq!(until_reset(&mut follower).await, 3);
    assert_ne!(follower.last_id, before);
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
        let spoil = "UPDATE faults_event SET outputs = 'nonsense' WHERE sequence = 3";
        site.sqlite().execute(spoil, []).unwrap();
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
    let spoil = "UPDATE faults_event SET outputs = 'nonsense' WHERE sequence > 5";
    site.sqlite().execute(spoil, []).unwrap();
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
async fn events_that_do_not_reach_the_store_are_told_beside_the_others() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], json!({"is": "complete"}));
    let list = api.get("/api/v0/events").await.json();
    assert_eq!(list["event_log"], json!({"is": "complete"}));

    site.let_storing_fail(true);
    site.until_fault_waits();
    let incomplete = json!({
        "is": "incomplete",
        "events_waiting": 1,
        "events_lost": 0,
        "frames_dropped": 0,
        "file_is_gone": false,
    });
    let said = follower.expect("event_log").await;
    assert_eq!(said["event_log"], incomplete);
    let changes = follower.expect("changes").await;
    assert_eq!(changes["rules"][0]["now"]["answer"]["says"], "fault");
    let list = api.get("/api/v0/events").await.json();
    assert_eq!(list["event_log"], incomplete);
    assert_eq!((&list["newest"], &list["more"]), (&json!(3), &json!(false)));
    // One that opens a stream now is told at once.
    let snapshot = Follower::open(&mut api, None)
        .await
        .expect("snapshot")
        .await;
    assert_eq!(snapshot["event_log"], incomplete);

    site.let_storing_fail(false);
    site.wait_for_events(4);
    let mut said = Vec::new();
    while said.len() < 2 {
        let next = follower.next().await.unwrap();
        match &*next.event {
            "event_log" => assert_eq!(next.data["event_log"], json!({"is": "complete"})),
            "fault_event" => assert_eq!(next.data["event"]["sequence"], 4),
            "changes" | "heartbeat" => continue,
            _ => panic!("{next}"),
        }
        said.push(next.event);
    }
    said.sort();
    assert_eq!(said, ["event_log", "fault_event"]);
}

#[tokio::test(start_paused = true)]
async fn a_file_that_was_moved_away_is_told_beside_the_events() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let last_id = ids(&mut api).await.pop().unwrap();
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;

    let file = site.folder.file();
    fs::rename(&file, file.with_extension("away")).unwrap();
    site.until_fault_waits();
    assert!(site.status().file_is_gone);
    let gone = json!({
        "is": "incomplete",
        "events_waiting": 1,
        "events_lost": 0,
        "frames_dropped": 0,
        "file_is_gone": true,
    });
    let said = follower.expect("event_log").await;
    assert_eq!(said["event_log"], gone);
    let list = api.get("/api/v0/events").await.json();
    assert_eq!(list["event_log"], gone);
    // The events of before can still be read, and the client goes on from its place.
    assert_eq!(list["newest"], 3);
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    assert_eq!(missed(&mut follower).await, [] as [u64; 0]);
}
