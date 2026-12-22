//! The fault events, as a caller reads them, and what the rules say now beside them.

mod words;

use std::time::Duration;

use kelva_faults::event::{Lost, StoredEvent};
use kelva_faults::store::StoreError;
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::text::FieldText;
use serde_json::{Value as Json, json};

use super::support::*;
use crate::answer::fault::FaultEvent;
use crate::limits::Limits;

async fn list(api: &mut Api, query: &str) -> Json {
    let answer = api.get(&format!("/api/v0/events?{query}")).await;
    assert_eq!(answer.status, 200, "{}", answer.json());
    answer.json()
}

fn said(event: &Json) -> &str {
    event["answer"]["says"].as_str().unwrap()
}

/// Every name and every true or false in a document, with the names that lead to it.
fn yes_or_no(json: &Json, path: &str, found: &mut Vec<String>) {
    match json {
        Json::Bool(_) => found.push(path.to_owned()),
        Json::Array(items) => items.iter().for_each(|item| yes_or_no(item, path, found)),
        Json::Object(fields) => {
            for (name, value) in fields {
                yes_or_no(value, &format!("{path}.{name}"), found);
            }
        }
        _ => {}
    }
}

#[tokio::test(start_paused = true)]
async fn a_rule_says_fault_clear_or_not_evaluated_and_why() {
    let mut site = Site::new();
    let mut api = Api::new(&site);
    let none = list(&mut api, "").await;
    assert_eq!(
        (&none["events"], &none["newest"], &none["more"]),
        (&json!([]), &json!(0), &json!(false))
    );

    site.until_clear();
    site.until_fault();
    let page = list(&mut api, "").await;
    let events = page["events"].as_array().unwrap();
    let mark = json!(false);
    let waiting = json!({"input": "Start_Stop_Command__Supply_Fan", "cause": "never_read"});
    let mut answers: Vec<Json> = events.iter().map(|event| event["answer"].clone()).collect();
    // Which of the two inputs it names is the rule's matter.
    answers[0]["reason"]["waiting_for"]["input"] = waiting["input"].clone();
    assert_eq!(
        answers,
        [
            json!({
                "says": "not_evaluated",
                "reason": {"code": "warming", "waiting_for": waiting},
                "out_of_service_input": mark,
            }),
            json!({
                "says": "not_evaluated",
                "reason": {"code": "restarted"},
                "out_of_service_input": mark,
            }),
            json!({"says": "clear", "out_of_service_input": mark}),
            json!({"says": "fault", "out_of_service_input": mark}),
        ]
    );
    let fault = &events[3];
    assert_eq!(fault["sequence"], 4);
    assert_eq!(fault["rule"], RULE);
    assert_eq!(fault["equipment"], equipment(1).to_string());
    assert_eq!(fault["missing_before"], json!({"is": "nothing"}));
    assert_eq!(fault["read_at"], fault["last_evaluated_at"]);
    let status = &fault["inputs"][usize::from(fault["inputs"][0]["name"] != FAN_STATUS)];
    assert_eq!(
        status,
        &json!({
            "name": FAN_STATUS,
            "quality": "ok",
            "value": {"kind": "boolean", "boolean": false},
            "flags": null,
        })
    );
    let now = &page["rules"][0]["now"];
    assert_eq!((&now["is"], &now["answer"]), (&json!("known"), &answers[3]));

    // Nothing with a yes or a no can be taken for the judgement.
    let mut found = Vec::new();
    yes_or_no(&page, "", &mut found);
    found.sort();
    found.dedup();
    assert_eq!(
        found,
        [
            ".ends_before_unreadable",
            ".events.answer.out_of_service_input",
            ".events.inputs.value.boolean",
            ".events.outputs.value.boolean",
            ".events.run.continuous",
            ".more",
            ".rules.now.answer.out_of_service_input",
            ".rules.recording.file_is_gone",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn an_input_that_is_lost_ends_what_the_rule_says_and_is_named() {
    let mut site = Site::new();
    site.until_clear();
    let at = site.clock.clock().now();
    let reason = FieldText::new("no answer");
    site.intake.mark_down(point(STATUS), reason, at).unwrap();
    site.take(COMMAND, Value::Boolean(false));
    site.frame_as_is();
    site.wait_for_events(4);

    let mut api = Api::new(&site);
    let page = list(&mut api, "after=3").await;
    let held = json!({
        "says": "not_evaluated",
        "reason": {"code": "input_held", "held": {"input": FAN_STATUS, "cause": "down"}},
        "out_of_service_input": false,
    });
    assert_eq!(page["events"][0]["answer"], held);
    assert_eq!(page["rules"][0]["now"]["answer"], held);
    let inputs = page["events"][0]["inputs"].as_array().unwrap();
    let status = inputs.iter().find(|input| input["name"] == FAN_STATUS);
    // No old value stands in its place.
    assert_eq!(
        status,
        Some(&json!({"name": FAN_STATUS, "quality": "down", "value": null, "flags": null}))
    );
    assert_eq!(page["events"][0]["outputs"], json!([]));
    assert!(page["rules"][0]["not_evaluated_since"].is_string());
}

#[tokio::test(start_paused = true)]
async fn a_clear_that_rests_on_a_value_set_by_hand_is_marked() {
    let mut site = Site::new();
    let by_hand = DeviceFlags {
        in_alarm: false,
        fault: false,
        overridden: false,
        out_of_service: true,
    };
    for _ in 0..5 {
        site.take(COMMAND, Value::Boolean(false));
        site.observe(STATUS, Ok(Value::Boolean(false)), Some(by_hand));
        site.frame_as_is();
    }
    let mut api = Api::new(&site);
    let page = list(&mut api, "").await;
    let clear = page["events"].as_array().unwrap().last().unwrap().clone();
    let marked = json!({"says": "clear", "out_of_service_input": true});
    assert_eq!(clear["answer"], marked);
    assert_eq!(page["rules"][0]["now"]["answer"], marked);
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_the_gap_is_not_known_and_the_old_answer_is_not_said_again() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let mut site = site.restart();
    let mut api = Api::new(&site);

    // The last event says fault. What the rule says now is unknown all the same.
    let page = list(&mut api, "after=3").await;
    assert_eq!(said(&page["events"][0]), "fault");
    let rule = &page["rules"][0];
    assert_eq!(
        rule["now"],
        json!({"is": "unknown", "because": {"code": "no_frame_yet"}})
    );
    assert_eq!(
        (&rule["session"], &page["events"][0]["session"]),
        (&json!(2), &json!(1))
    );

    site.frame_as_is();
    site.wait_for_events(5);
    let page = list(&mut api, "after=4").await;
    let first = &page["events"][0];
    assert_eq!(
        (said(first), &first["session"]),
        ("not_evaluated", &json!(2))
    );
    assert_eq!(first["missing_before"], json!({"is": "not_known"}));
    // The first event that there ever was has nobody who knows what came before it either.
    let page = list(&mut api, "limit=1").await;
    assert_eq!(
        page["events"][0]["missing_before"],
        json!({"is": "not_known"})
    );
}

/// The event with `sequence`, as the store holds it.
fn stored(site: &Site, sequence: u64) -> StoredEvent {
    let page = site.reader().after(sequence - 1, 1.try_into().unwrap());
    page.unwrap().events.remove(0)
}

#[test]
fn what_is_missing_before_an_event_is_counted_not_known_or_nothing() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let missing = |stored: &StoredEvent| {
        let event = serde_json::to_value(FaultEvent::new(stored)).unwrap();
        event["missing_before"].clone()
    };
    let mut fault = stored(&site, 4);
    assert_eq!(missing(&fault), json!({"is": "nothing"}));
    for (frames, events) in [(1, 0), (0, 1), (7, 2)] {
        fault.event.lost = Lost { frames, events };
        assert_eq!(
            missing(&fault),
            json!({"is": "counted", "frames": frames, "events": events})
        );
    }

    let mut first = stored(&site, 1);
    assert_eq!(missing(&first), json!({"is": "not_known"}));
    // What was counted since the session began is not all that is missing.
    first.event.lost.frames = 3;
    assert_eq!(missing(&first), json!({"is": "not_known"}));
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_ran_late_at_the_start_does_not_say_that_nothing_is_missing() {
    let mut site = Site::new();
    site.until_clear();
    let mut site = site.restart();
    // The first instants of the new session pass without a frame.
    site.clock.advance(PERIOD * 2);
    site.frame_as_is();
    site.wait_for_events(4);
    let mut api = Api::new(&site);
    let page = list(&mut api, "after=3").await;
    assert_eq!(
        page["events"][0]["missing_before"],
        json!({"is": "not_known"})
    );
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_falls_silent_is_unknown_though_no_event_says_so() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let says = list(&mut api, "").await["rules"][0]["now"].clone();
    assert_eq!(says["answer"]["says"], "clear");

    site.clock.advance(PERIOD * 3);
    let page = list(&mut api, "").await;
    assert_eq!(page["newest"], 3);
    assert_eq!(
        page["rules"][0]["now"],
        json!({
            "is": "unknown",
            "because": {"code": "silent", "since": "2027-01-15T08:00:20.000000Z"},
        })
    );

    let _ = site.end_the_rule();
    let page = list(&mut api, "").await;
    assert_eq!(
        page["rules"][0]["now"],
        json!({"is": "unknown", "because": {"code": "ended"}})
    );
}

#[tokio::test(start_paused = true)]
async fn the_pages_hold_every_event_once_and_in_order() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let mut api = Api::new(&site);
    for limit in 1..=5_u64 {
        for by_number in [false, true] {
            let (mut found, mut after) = (Vec::new(), "0".to_owned());
            loop {
                let page = list(&mut api, &format!("after={after}&limit={limit}")).await;
                assert_eq!(page["newest"], 4);
                let events = page["events"].as_array().unwrap();
                found.extend(
                    events
                        .iter()
                        .map(|event| event["sequence"].as_u64().unwrap()),
                );
                if page["more"] == false {
                    break;
                }
                let last = events.last().unwrap();
                after = if by_number {
                    last["sequence"].to_string()
                } else {
                    last["id"].as_str().unwrap().to_owned()
                };
            }
            assert_eq!(found, [1, 2, 3, 4], "{limit}");
        }
    }
    let last = list(&mut api, "after=3").await["events"][0]["id"].clone();
    let after_last = list(&mut api, &format!("after={}", last.as_str().unwrap())).await;
    assert_eq!(
        (&after_last["events"], &after_last["more"]),
        (&json!([]), &json!(false))
    );
}

#[tokio::test(start_paused = true)]
async fn an_event_that_the_node_does_not_have_is_no_place_to_go_on_from() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let events = list(&mut api, "").await["events"].clone();
    let id = events[1]["id"].as_str().unwrap();
    let [_, session, read_at] = id.split('.').collect::<Vec<_>>()[..] else {
        panic!("{id}");
    };
    for after in [
        "4".to_owned(),
        u64::MAX.to_string(),
        // The right number with another session or time: an event of a store that was replaced.
        format!("2.9.{read_at}"),
        format!("2.{session}.5"),
        format!("3.{session}.{read_at}"),
        format!("0.{session}.{read_at}"),
        format!("{}.{session}.{read_at}", u64::MAX),
    ] {
        let answer = api.get(&format!("/api/v0/events?after={after}")).await;
        assert_eq!(
            (answer.status, &*answer.code()),
            (409, "unknown_event"),
            "{after}"
        );
    }
    for after in [
        "-1",
        "x",
        "1.2",
        "2.unreadable",
        "%00",
        "18446744073709551616",
    ] {
        let answer = api.get(&format!("/api/v0/events?after={after}")).await;
        assert_eq!(answer.code(), "invalid_parameter", "{after}");
        assert_eq!(answer.json()["field"], "after");
    }
}

#[tokio::test(start_paused = true)]
async fn a_store_that_was_replaced_by_an_older_copy_is_noticed() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let old = list(&mut api, "after=2").await["events"][0]["id"].clone();

    // Another life of the node: the same numbers for other events.
    let mut other = Site::new();
    other.clock.advance(Duration::from_secs(3600));
    other.until_clear();
    let mut api = Api::new(&other);
    let after = old.as_str().unwrap();
    let answer = api.get(&format!("/api/v0/events?after={after}")).await;
    assert_eq!(answer.code(), "unknown_event");
    // The number alone cannot tell the two from each other, as its description says.
    assert_eq!(list(&mut api, "after=3").await["events"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn an_event_that_cannot_be_read_is_named_and_the_others_can_be_got() {
    let mut site = Site::new();
    site.until_clear();
    site.until_fault();
    let spoil = "UPDATE faults_event SET inputs = 'nonsense' WHERE sequence = 2";
    site.sqlite().execute(spoil, []).unwrap();

    let mut api = Api::new(&site);
    let page = list(&mut api, "").await;
    assert_eq!(page["events"].as_array().unwrap().len(), 1);
    assert_eq!(page["more"], true);
    let answer = api.get("/api/v0/events?after=1").await;
    assert_eq!((answer.status, &*answer.code()), (500, "unreadable_event"));
    let problem = answer.json();
    assert_eq!(problem["sequence"], 2);
    for word in ["nonsense", "inputs", "column"] {
        assert!(!problem.to_string().contains(word), "{problem}");
    }
    let page = list(&mut api, "after=2").await;
    assert_eq!(page["events"].as_array().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_store_that_fails_is_an_error_that_tells_nothing_of_the_inside() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let sqlite = site.sqlite();
    sqlite.execute("DROP TABLE faults_event", []).unwrap();
    let answer = api.get("/api/v0/events").await;
    assert_eq!(
        (answer.status, &*answer.code()),
        (503, "events_unavailable")
    );
    assert_eq!(answer.header("retry-after"), Some("1"));
    let said = String::from_utf8(answer.body).unwrap().to_lowercase();
    for word in [
        "sqlite",
        "table",
        "select",
        "faults_event",
        "node.db",
        "/var",
        "/tmp",
    ] {
        assert!(!said.contains(word), "{word} in {said}");
    }
}

/// The node looked at the table when it started, and somebody altered it since.
#[tokio::test(start_paused = true)]
async fn a_table_of_events_that_was_altered_is_named_and_nothing_else_of_the_inside() {
    let mut site = Site::new();
    site.until_clear();
    let mut api = Api::new(&site);
    let alter = "ALTER TABLE faults_event RENAME COLUMN inputs TO secrets";
    site.sqlite().execute(alter, []).unwrap();
    let answer = api.get("/api/v0/events").await;
    assert_eq!(
        (answer.status, &*answer.code()),
        (503, "events_unavailable")
    );
    let said = answer.json()["detail"].as_str().unwrap().to_owned();
    assert_eq!(
        said,
        "The table faults_event of the node store is not as this version of the node makes it."
    );

    // An event that comes now cannot be stored, and the recording says why.
    site.until_fault_waits();
    let status = site.status();
    let altered = StoreError::OtherShape("faults_event");
    assert_eq!(status.last_error.unwrap().error, altered);
}

#[tokio::test(start_paused = true)]
async fn an_event_that_waits_while_the_page_is_read_is_told_whenever_it_waited() {
    for waits_before in [true, false] {
        let mut site = Site::new();
        site.until_clear();
        let mut api = Api::new(&site);
        site.let_storing_fail(true);
        if waits_before {
            site.until_fault_waits();
        }
        let hanging = api.app.events.hang().await;
        let meanwhile = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if waits_before {
                site.let_storing_fail(false);
                site.wait_for_events(4);
            } else {
                site.until_fault_waits();
            }
            drop(hanging);
        };
        let (page, ()) = tokio::join!(list(&mut api, ""), meanwhile);
        let log = &page["event_log"];
        assert_eq!(
            (&log["is"], &log["events_waiting"]),
            (&json!("not_all_stored"), &json!(1)),
            "{waits_before}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_disk_that_hangs_keeps_no_point_from_a_caller() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let hanging = api.app.events.hang().await;
    let began = tokio::time::Instant::now();
    let answer = api.get("/api/v0/events").await;
    assert_eq!(answer.code(), "events_unavailable");
    assert_eq!(began.elapsed(), Limits::default().store_time);
    assert_eq!(api.get("/api/v0/points").await.status, 200);
    assert!(began.elapsed() < Limits::default().store_time + Duration::from_millis(100));

    drop(hanging);
    assert_eq!(api.get("/api/v0/events").await.status, 200);
}
