//! A store of events that is slow, hangs, fails or is not the one that it was.

use std::fs;
use std::time::Duration;

use kelva_faults::reader::EventReader;
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use serde_json::{Value as Json, json};
use tokio::sync::OwnedMutexGuard;
use tokio::time::{Instant, advance, sleep, sleep_until, timeout};

use super::going_on::{events_up_to, ids, missed, with_many_events};
use super::shown;
use crate::answer::recording::StoreCause;
use crate::limits::Limits;
use crate::tests::support::*;

/// The longest way of a change to a client that reads: until the next reading, and one more for the rest.
pub(super) fn two_ticks() -> Duration {
    Limits::default().tick * 2
}

fn unavailable(cause: &str) -> Json {
    json!({"is": "unavailable", "cause": cause, "table": null})
}

/// Another life of the node, with the numbers of [`Site::until_clear`] for other events.
pub(super) fn an_hour_later() -> Site {
    let mut site = Site::new();
    site.clock.advance(Duration::from_secs(3600));
    site.until_clear();
    site
}

/// The next message with this name, whatever comes before it.
pub(super) async fn next_of(tap: &mut Tap, event: &str) -> Said {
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
    assert_eq!(readable.data["event_log"], json!({"is": "all_stored"}));
    let event = tap.expect("fault_event").await;
    assert_eq!(event["event"]["sequence"], 4);
    assert!(back.elapsed() <= Limits::default().store_time + two_ticks());
}

/// Everything that comes in this time.
pub(super) async fn listen(tap: &mut Tap, time: Duration) -> Vec<Said> {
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
pub(super) fn of_events(said: Vec<Said>) -> Vec<Said> {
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
pub(super) fn numbers(said: &[Said]) -> Vec<u64> {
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
        assert_eq!(said[0].data["event_log"], json!({"is": "all_stored"}));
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
    assert_eq!(said[0].data["event_log"], json!({"is": "all_stored"}));
    assert_eq!(numbers(&said[1..]), [4]);
}

#[tokio::test(start_paused = true)]
async fn one_that_begins_before_the_first_answer_of_the_store_misses_nothing_of_this_start() {
    // More of them than a page takes, and those of an earlier start before them.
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
    assert_eq!(snapshot.data["newest"], Json::Null);
    drop(hanging);

    let readable = next_of(&mut tap, "event_log").await;
    assert_eq!(readable.data["event_log"], json!({"is": "all_stored"}));
    // It gets the events up to this one now, and can tell when it has them.
    let newest = site.reader().newest().unwrap();
    assert_eq!(readable.data["newest"], newest);
    // From here on the client has a place to come back to.
    let place = readable.id.unwrap();
    assert!(place.starts_with(&format!("{earlier}.1.")), "{place}");
    let said = of_events(listen(&mut tap, Duration::from_secs(20)).await);
    // The first one is the entry of the stop.
    let all: Vec<u64> = (earlier + 2..=newest).collect();
    assert!(all.len() > 200);
    assert_eq!(numbers(&said), all);
}

/// Opens a stream before the store has answered anything, does `act`, and lets the store go on. Gives the number of each event
/// that the stream tells of then, with its session.
async fn told_from_the_start(site: &mut Site, act: impl FnOnce(&mut Site)) -> Vec<(u64, u64)> {
    let api = Api::new(site);
    let hanging = api.app.events.hang().await;
    let mut tap = Tap::open(&api, None).await;
    let snapshot = tap.next().await.unwrap();
    assert_eq!(
        (&snapshot.id, &snapshot.data["newest"]),
        (&None, &Json::Null)
    );
    act(site);
    drop(hanging);
    let readable = next_of(&mut tap, "event_log").await;
    assert_eq!(readable.data["event_log"], json!({"is": "all_stored"}));
    let said = of_events(listen(&mut tap, Duration::from_secs(20)).await);
    let session = |said: &Said| said.data["event"]["session"].as_u64().unwrap();
    let sessions: Vec<_> = said.iter().map(session).collect();
    numbers(&said).into_iter().zip(sessions).collect()
}

/// An event waits for the disk when the recorder is replaced for the first time, and the next one stores it.
#[tokio::test(start_paused = true)]
async fn one_that_begins_before_the_first_answer_misses_no_event_of_a_recorder_that_was_replaced() {
    for replacements in [1, 2] {
        let mut site = Site::new();
        site.until_clear();
        let mut site = site.restart();
        site.until_clear();
        let told = told_from_the_start(&mut site, |site| {
            site.let_storing_fail(true);
            site.until_fault_waits();
            site.let_storing_fail(false);
            for _ in 0..replacements {
                site.replace_the_recorder();
                // The first frame of each is an event.
                site.frame_as_is();
            }
        });
        // The first four are of the start of the node before this one, with the entry of its stop.
        let mut expected = vec![(5, 2), (6, 2), (7, 2), (8, 2)];
        expected.extend((1..=replacements).map(|it| (8 + it, 2 + it)));
        assert_eq!(told.await, expected);
        assert_eq!(site.status().session, Some(2 + replacements));
    }
}

/// Without the row of the newest event the sessions begin at 1 again.
#[tokio::test(start_paused = true)]
async fn one_that_begins_before_the_first_answer_gets_no_event_of_an_earlier_start_with_its_session()
 {
    let mut site = Site::new();
    site.until_clear();
    site.change_by_hand("DELETE FROM faults_newest_event");
    let mut site = site.restart();
    assert_eq!(site.status().session, Some(1));
    let told = told_from_the_start(&mut site, Site::until_clear).await;
    assert_eq!(told, [(4, 1), (5, 1), (6, 1)]);
}

/// Another program holds the store while the node starts, so its recorder does not know its session.
#[tokio::test(start_paused = true)]
async fn one_that_begins_before_any_session_is_known_gets_all_events_from_this_start_on_and_no_other()
 {
    for is_replaced in [false, true] {
        let mut site = Site::new();
        site.until_clear();
        site.refuse_the_next_recorder();
        let mut site = site.restart();
        let api = Api::new(&site);
        let hanging = api.app.events.hang().await;
        let mut tap = Tap::open(&api, None).await;
        tap.expect("snapshot").await;
        site.frame_unstored();
        if is_replaced {
            site.replace_the_recorder();
            site.frame_unstored();
        }
        assert_eq!(site.status().session, None);
        drop(hanging);
        let readable = next_of(&mut tap, "event_log").await;
        assert!(readable.id.unwrap().starts_with("3.1."));
        let said = listen(&mut tap, Duration::from_secs(5)).await;
        assert!(said.iter().all(|said| said.event != "fault_event"));

        site.take_the_recorder();
        let events = if is_replaced { 5 } else { 4 };
        site.wait_for_events(events);
        let mut said = listen(&mut tap, Duration::from_secs(5)).await;
        said.retain(|said| said.event == "fault_event");
        assert_eq!(numbers(&said), Vec::from_iter(4..=events));
    }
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
        assert_eq!(snapshot.data["event_log"], json!({"is": "all_stored"}));
        assert!(snapshot.id.as_ref().unwrap().starts_with("4."));
        assert_eq!(snapshot.data["last_events"][0]["sequence"], 4);
    }
}

/// The answer can come much later than that, and others can have had a good one since.
#[tokio::test(start_paused = true)]
async fn a_trouble_is_from_when_the_store_was_asked_or_from_the_end_of_its_time() {
    for (cause, after) in [
        (StoreCause::Failed, Duration::ZERO),
        (StoreCause::TookTooLong, Limits::default().store_time),
    ] {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        sleep(Duration::from_millis(500)).await;
        // The node asks in half a second, and once a second.
        let expected = Instant::now() + Duration::from_millis(500) + after;
        let mut hanging = api.app.events.hang().await;
        sleep(Duration::from_secs(1)).await;
        if cause == StoreCause::Failed {
            site.change_by_hand("DROP TABLE base_journal");
            sleep(Duration::from_secs(5)).await;
            drop(hanging);
            // It stands in the line behind that question, so the next one has no answer yet.
            hanging = api.app.events.hang().await;
        } else {
            // The node is held up, and hears of nothing for half a minute.
            advance(Duration::from_secs(30)).await;
        }
        let mut log = api.app.news.log.clone();
        let log = log.wait_for(|log| log.trouble.is_some()).await.unwrap();
        let trouble = log.trouble.unwrap();
        assert_eq!(trouble.cause, cause.into());
        assert!(expected.elapsed() > Duration::from_secs(5));
        // As exact as a timer is.
        let first = expected.checked_sub(Duration::from_millis(10)).unwrap();
        let is_then = (first..first + Duration::from_millis(20)).contains(&trouble.from);
        assert!(is_then, "{cause:?} {:?}", trouble.from.elapsed());
        drop(hanging);
    }
}

/// The store answers one question at a time, and the stream's before the one of the node.
#[tokio::test(start_paused = true)]
async fn when_the_stream_is_told_that_the_store_can_be_read_the_newest_event_is_the_real_one() {
    // When somebody else gets into the line, and when the store is free for the one before them.
    let never_answered = [(2_000, 8_500), (10_000, 16_200)].as_slice();
    let answered_once = &[(500, 2_000), (9_500, 12_000), (13_000, 18_500)];
    for (line, end) in [(never_answered, 17_000), (answered_once, 19_500)] {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        let began = Instant::now();
        let at = |millis| sleep_until(began + Duration::from_millis(millis));
        let mut hanging = api.app.events.hang().await;
        let heard = async {
            let mut tap = Tap::open(&api, None).await;
            of_events(listen(&mut tap, Duration::from_secs(30)).await)
        };
        let in_line = async {
            for (number, (comes, is_free)) in line.iter().enumerate() {
                at(*comes).await;
                let (next, ()) = tokio::join!(api.app.events.hang(), async {
                    at(*is_free).await;
                    drop(hanging);
                });
                hanging = next;
                if number == 0 {
                    site.until_fault();
                }
            }
            at(end).await;
            drop(hanging);
        };
        let (said, ()) = tokio::join!(heard, in_line);
        assert_eq!(said[0].data["event_log"], unavailable("took_too_long"));
        assert_eq!(said[1].data["event_log"], json!({"is": "all_stored"}));
        assert_eq!(said[1].data["newest"], 4, "{end}");
        assert_eq!(numbers(&said[2..]), [1, 2, 3, 4]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_store_that_is_in_trouble_again_right_after_a_reset_is_told_at_the_next_look() {
    let limits = Limits::default();
    for (cause, longest) in [
        ("failed", two_ticks()),
        ("took_too_long", limits.store_time + two_ticks()),
    ] {
        let mut site = Site::new();
        site.until_clear();
        let api = Api::new(&site);
        sleep(Duration::from_secs(2)).await;
        let hanging = api.app.events.hang().await;
        let mut tap = Tap::open(&api, Some("nonsense")).await;
        let said = next_of(&mut tap, "event_log").await;
        assert_eq!(said.data["event_log"], unavailable("took_too_long"));
        drop(hanging);
        next_of(&mut tap, "reset").await;
        let snapshot = tap.expect("snapshot").await;
        assert_eq!(snapshot["event_log"], json!({"is": "all_stored"}));

        let mut hanging = None;
        if cause == "failed" {
            site.change_by_hand("DROP TABLE base_journal");
        } else {
            hanging = Some(api.app.events.hang().await);
        }
        let began = Instant::now();
        let said = next_of(&mut tap, "event_log").await;
        assert_eq!(said.data["event_log"], unavailable(cause));
        assert!(began.elapsed() <= longest, "{:?}", began.elapsed());
        drop(hanging);
    }
}

#[tokio::test(start_paused = true)]
async fn a_store_that_is_broken_is_no_reason_to_have_no_stream() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let last_id = ids(&mut api).await.swap_remove(1);
    let rename = |from: &str, to: &str| {
        site.change_by_hand(&format!("ALTER TABLE {from} RENAME TO {to}"));
    };
    rename("base_journal_subject", "away");
    sleep(Duration::from_secs(2)).await;
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    let snapshot = follower.expect("snapshot").await;
    // The table is there by another name, and with the index of the node's.
    let table = "base_journal_subject";
    let altered = json!({"is": "unavailable", "cause": "wrong_file", "table": table});
    assert_eq!(snapshot["event_log"], altered);
    assert_eq!(snapshot["last_events"], Json::Null);
    site.take(COUNTER, Value::Number(1.0));
    follower.expect("changes").await;
    follower.expect("heartbeat").await;

    rename("away", "base_journal_subject");
    let readable = follower.expect("event_log").await;
    assert_eq!(readable["event_log"], json!({"is": "all_stored"}));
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
    let all: Vec<u64> = events_up_to(count).collect();
    let mut events = Vec::new();
    let mut number = 0.0;
    let mut changed = None;
    while events.len() < all.len() {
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
    let began = Instant::now();
    let mut tap = Tap::open(&api, Some("0")).await;
    tap.expect("snapshot").await;
    let trouble = next_of(&mut tap, "event_log").await;
    // It is the stream's own question that failed. The other one has half a second left.
    assert_eq!(began.elapsed(), Limits::default().store_time);
    assert_eq!(trouble.data["event_log"], unavailable("took_too_long"));
    assert_eq!(trouble.data["newest"], Json::Null);
    assert_eq!(api.app.news.log.borrow().trouble, None);
    drop(hanging);
    let said = of_events(listen(&mut tap, Duration::from_secs(3)).await);
    assert_eq!(said[0].data["newest"], 3);
    assert_eq!(said[0].data["event_log"], json!({"is": "all_stored"}));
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

/// Waits for a reset, and gives the number of the last event in the snapshot after it.
async fn until_reset(follower: &mut Follower) -> Json {
    let began = Instant::now();
    let reset = follower.expect_after_heartbeats("reset").await;
    assert_eq!(reset, json!({"because": "events_replaced"}));
    assert!(began.elapsed() <= two_ticks());
    let snapshot = follower.expect("snapshot").await;
    let newest = snapshot["last_events"][0]["sequence"].clone();
    assert_eq!(snapshot["newest"], newest);
    newest
}

#[tokio::test(start_paused = true)]
async fn when_events_go_missing_under_a_stream_it_begins_again() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    follower.expect("snapshot").await;
    site.go_back_to(1);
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
    site.replace("true", &an_hour_later());
    assert_eq!(until_reset(&mut follower).await, 3);
    assert_ne!(follower.last_id, before);
}

#[tokio::test(start_paused = true)]
async fn events_that_do_not_reach_the_store_are_told_beside_the_others() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let mut follower = Follower::open(&mut api, None).await;
    let snapshot = follower.expect("snapshot").await;
    assert_eq!(snapshot["event_log"], json!({"is": "all_stored"}));
    let list = api.get("/api/v0/events").await.json();
    assert_eq!(list["event_log"], json!({"is": "all_stored"}));

    site.let_storing_fail(true);
    site.until_fault_waits();
    let not_all_stored = json!({
        "is": "not_all_stored",
        "events_waiting": 1,
        "events_lost": 0,
        "frames_dropped": 0,
        "file_is_gone": false,
    });
    let said = follower.expect("event_log").await;
    assert_eq!(said["event_log"], not_all_stored);
    let changes = follower.expect("changes").await;
    assert_eq!(changes["rules"][0]["now"]["answer"]["says"], "fault");
    let list = api.get("/api/v0/events").await.json();
    assert_eq!(list["event_log"], not_all_stored);
    assert_eq!((&list["newest"], &list["more"]), (&json!(3), &json!(false)));
    // One that opens a stream now is told at once.
    let snapshot = Follower::open(&mut api, None)
        .await
        .expect("snapshot")
        .await;
    assert_eq!(snapshot["event_log"], not_all_stored);

    site.let_storing_fail(false);
    site.wait_for_events(4);
    let mut said = Vec::new();
    while said.len() < 2 {
        let next = follower.next().await.unwrap();
        match &*next.event {
            "event_log" => assert_eq!(next.data["event_log"], json!({"is": "all_stored"})),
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
        "is": "not_all_stored",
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
