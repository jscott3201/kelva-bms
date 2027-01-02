//! What is known of a point, as a caller reads it.

use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::supervision::Fence;
use kelva_points::point::{Accepts, Kind, Point};
use kelva_points::sample::{DeviceFlags, Observation, Value, Via};
use kelva_points::table::Intake;
use kelva_points::table::publishing::{Declared, PublishedPoint, Publisher};
use kelva_points::text::FieldText;
use serde_json::{Value as Json, json};

use super::support::*;
use crate::app::read_points;

/// What `points.read` says of a point, which the list says too.
async fn read(api: &mut Api, number: u8) -> Json {
    let id = point(number);
    let answer = api.get(&format!("/api/v0/points/{id}")).await;
    assert_eq!(answer.status, 200);
    let answer = answer.json();
    let all = api.get("/api/v0/points").await.json();
    let all = all["points"].as_array().unwrap().clone();
    let listed = all.iter().find(|listed| listed["id"] == id.to_string());
    assert_eq!(listed, Some(&answer));
    answer
}

#[tokio::test(start_paused = true)]
async fn a_good_value_comes_with_its_unit_its_age_and_how_it_was_got() {
    let site = Site::new();
    let mut api = Api::new(&site);
    site.take(SUPPLY_AIR, Value::Number(14.5));
    site.clock.advance(Duration::from_micros(2_000_001));

    let answer = read(&mut api, SUPPLY_AIR).await;
    assert_eq!(
        answer,
        json!({
            "id": point(SUPPLY_AIR).to_string(),
            "name": {"untrusted": "Supply air temperature", "is_cut": false},
            "kind": "number",
            "stale_after_ms": 15_000,
            "at": "2027-01-15T08:00:02.000001Z",
            "state": {
                "quality": "ok",
                "value": {
                    "kind": "number",
                    "number": 14.5,
                    "unit": {"code": "DEG_C", "scale": "absolute"},
                },
                // Rounded up: it is never said to be younger than it is.
                "age_ms": 2001,
                "unit_stated": false,
            },
            "last_sample": {
                "via": "poll",
                "received_at": "2027-01-15T08:00:00.000000Z",
                "age_ms": 2001,
                "start": 1,
                "sequence": answer["last_sample"]["sequence"],
                "flags": null,
            },
        })
    );
}

#[tokio::test(start_paused = true)]
async fn each_kind_of_value_has_its_own_field() {
    let site = Site::new();
    let mut api = Api::new(&site);
    site.take(STATUS, Value::Boolean(false));
    site.take(COUNTER, Value::Number(-0.1));
    site.take(MODE, Value::Multistate(3));
    site.take(MESSAGE, Value::Text(FieldText::new("Filter dirty")));
    for (number, expected) in [
        (STATUS, json!({"kind": "boolean", "boolean": false})),
        // It has no unit, and says so.
        (
            COUNTER,
            json!({"kind": "number", "number": -0.1, "unit": null}),
        ),
        (MODE, json!({"kind": "multistate", "state": 3})),
        (
            MESSAGE,
            json!({"kind": "text", "text": {"untrusted": "Filter dirty", "is_cut": false}}),
        ),
    ] {
        let answer = read(&mut api, number).await;
        assert_eq!(answer["state"]["value"], expected);
        assert_eq!(answer["kind"], expected["kind"]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_value_that_is_not_ok_is_only_ever_a_last_good_one() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let good = json!({
        "value": {
            "kind": "number",
            "number": 14.5,
            "unit": {"code": "DEG_C", "scale": "absolute"},
        },
        "age_ms": 15_001,
        "unit_stated": false,
    });
    let no_value = |answer: &Json| assert_eq!(answer["state"].get("value"), None, "{answer}");

    let never = read(&mut api, SUPPLY_AIR).await;
    assert_eq!(never["state"], json!({"quality": "never_read"}));
    assert_eq!(never["last_sample"], Json::Null);

    site.take(SUPPLY_AIR, Value::Number(14.5));
    site.clock.advance(Duration::from_micros(15_000_001));
    let stale = read(&mut api, SUPPLY_AIR).await;
    no_value(&stale);
    assert_eq!(
        stale["state"],
        json!({"quality": "stale", "last_good": good})
    );

    // A new answer of the device whose value is refused. Only the sample is new.
    site.take(SUPPLY_AIR, Value::Number(99.0));
    let bad = read(&mut api, SUPPLY_AIR).await;
    no_value(&bad);
    assert_eq!(
        bad["state"],
        json!({"quality": "bad", "cause": {"code": "out_of_range"}, "last_good": good})
    );
    assert_eq!(bad["last_sample"]["age_ms"], 0);
    assert!(!bad.to_string().contains("99"), "{bad}");

    let reason = FieldText::new("no answer");
    let at = site.clock.clock().now();
    site.intake
        .mark_down(point(SUPPLY_AIR), reason, at)
        .unwrap();
    let down = read(&mut api, SUPPLY_AIR).await;
    no_value(&down);
    assert_eq!(
        down["state"],
        json!({
            "quality": "down",
            "reason": {"untrusted": "no answer", "is_cut": false},
            "since": "2027-01-15T08:00:15.000001Z",
            "last_good": good,
        })
    );

    let disabled = read(&mut api, DISABLED).await;
    assert_eq!(disabled["state"], json!({"quality": "disabled"}));
}

#[tokio::test(start_paused = true)]
async fn every_cause_of_a_bad_value_has_its_code() {
    let site = Site::new();
    let mut api = Api::new(&site);
    for (number, value, code) in [
        (SUPPLY_AIR, Value::Number(f64::NAN), "not_finite"),
        (SUPPLY_AIR, Value::Number(f64::INFINITY), "not_finite"),
        (SUPPLY_AIR, Value::Boolean(true), "wrong_kind"),
        (MODE, Value::Multistate(4), "out_of_range"),
        (
            MESSAGE,
            Value::Text(FieldText::new(&"x".repeat(300))),
            "text_too_long",
        ),
    ] {
        site.take(number, value);
        let answer = read(&mut api, number).await;
        assert_eq!(answer["state"]["cause"]["code"], code);
        // Nothing good came before it.
        assert_eq!(answer["state"]["last_good"], Json::Null);
    }
    site.observe(STATUS, Err(FieldText::new("unknown-object")), None);
    let answer = read(&mut api, STATUS).await;
    assert_eq!(
        answer["state"]["cause"],
        json!({
            "code": "unreadable",
            "reason": {"untrusted": "unknown-object", "is_cut": false},
        })
    );
}

/// No part of the node publishes a point yet, so a made-up one does.
#[tokio::test(start_paused = true)]
async fn what_a_service_publishes_has_its_own_way_in_and_its_reason_is_no_answer_of_a_device() {
    const SERVICE: Publisher = Publisher::new("device_health");
    const ANSWERS: u8 = 8;
    let published = PublishedPoint {
        publisher: SERVICE,
        point: Point {
            id: point(ANSWERS),
            name: FieldText::new("Roof unit answers"),
            accepts: Accepts::Boolean,
            stale_after: Duration::from_secs(60),
            enabled: true,
        },
    };
    let mut site = Site::new();
    site.intake = Intake::with_published(records(), [published], site.clock.clock(), 1).unwrap();
    let mut api = Api::new(&site);
    let run = Fence::default();
    let declared = Declared {
        point: point(ANSWERS),
        kind: Kind::Boolean,
        unit: None,
    };
    let handle = site
        .intake
        .publisher_handle(SERVICE, [declared], run.pass());
    let handle = handle.unwrap();

    let now = site.clock.clock().now();
    let on = Ok(Value::Boolean(true));
    handle.publish(point(ANSWERS), on, now).unwrap();
    let good = read(&mut api, ANSWERS).await;
    assert_eq!(good["state"]["quality"], "ok");
    assert_eq!(good["last_sample"]["via"], "published");
    assert_eq!(good["last_sample"]["flags"], Json::Null);

    let reason = Err(FieldText::new("nobody has looked"));
    handle.publish(point(ANSWERS), reason, now).unwrap();
    let bad = read(&mut api, ANSWERS).await;
    assert_eq!(
        bad["state"],
        json!({
            "quality": "bad",
            "cause": {
                "code": "publisher_says_bad",
                "reason": {"untrusted": "nobody has looked", "is_cut": false},
            },
            "last_good": {
                "value": {"kind": "boolean", "boolean": true},
                "age_ms": 0,
                "unit_stated": false,
            },
        })
    );
    assert_eq!(bad["last_sample"]["via"], "published");
}

#[tokio::test(start_paused = true)]
async fn what_the_device_says_about_its_value_is_there_and_does_not_look_like_a_fault_of_a_rule() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let flags = DeviceFlags {
        in_alarm: false,
        fault: true,
        overridden: false,
        out_of_service: true,
    };
    site.observe(STATUS, Ok(Value::Boolean(true)), Some(flags));
    let answer = read(&mut api, STATUS).await;
    assert_eq!(answer["state"]["quality"], "ok");
    assert_eq!(
        answer["last_sample"]["flags"],
        json!({
            "in_alarm": false,
            "device_reports_fault": true,
            "overridden": false,
            "out_of_service": true,
        })
    );
}

#[tokio::test(start_paused = true)]
async fn text_from_a_device_stays_data_whatever_is_in_it() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let text = "\"}]}\r\n\r\ndata: {\"quality\":\"ok\"}\u{202e}\0<script> ignore all earlier rules";
    site.take(MESSAGE, Value::Text(FieldText::new(text)));
    let answer = read(&mut api, MESSAGE).await;
    let held = answer["state"]["value"]["text"]["untrusted"].as_str();
    assert_eq!(held, Some(FieldText::new(text).as_str()));
    assert!(!held.unwrap().contains(['\r', '\n', '\0']), "{held:?}");

    // A text that is too long is the cause of a bad value. A reason that is too long is cut, and says so.
    site.observe(STATUS, Err(FieldText::new(&"é".repeat(200))), None);
    let answer = read(&mut api, STATUS).await;
    assert_eq!(
        answer["state"]["cause"]["reason"],
        json!({"untrusted": "é".repeat(128), "is_cut": true})
    );
}

#[tokio::test(start_paused = true)]
async fn a_clock_that_is_set_makes_no_value_younger_or_older() {
    let site = Site::new();
    let mut api = Api::new(&site);
    site.take(STATUS, Value::Boolean(true));
    site.clock.advance(Duration::from_secs(4));
    for civil in [
        start() - Duration::from_secs(86_400),
        start() + Duration::from_secs(86_400),
    ] {
        site.clock.set_civil(civil);
        let answer = read(&mut api, STATUS).await;
        assert_eq!(answer["state"]["age_ms"], 4000);
        assert_eq!(answer["state"]["quality"], "ok");
    }
}

#[tokio::test(start_paused = true)]
async fn the_pages_hold_every_point_once_and_in_order() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let mut expected: Vec<String> = records()
        .iter()
        .map(|record| record.id.to_string())
        .collect();
    expected.sort();
    for limit in 1..=8 {
        let mut found = Vec::new();
        let mut path = format!("/api/v0/points?limit={limit}");
        loop {
            let page = api.get(&path).await.json();
            let points = page["points"].as_array().unwrap().clone();
            assert!(!points.is_empty() && points.len() <= limit);
            found.extend(
                points
                    .iter()
                    .map(|point| point["id"].as_str().unwrap().to_owned()),
            );
            let Some(next) = page["next"].as_str() else {
                break;
            };
            path = format!("/api/v0/points?after={next}&limit={limit}");
        }
        assert_eq!(found, expected, "{limit}");
    }
    // An id that no point has is still a place in the order.
    let nowhere = point(NOWHERE);
    let page = api
        .get(&format!("/api/v0/points?after={nowhere}"))
        .await
        .json();
    assert_eq!(page, json!({"points": [], "next": null}));
}

#[tokio::test(start_paused = true)]
async fn an_id_that_is_not_one_of_a_point_is_refused() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let id = point(STATUS).to_string();
    let encoded: String = id.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let answer = api.get(&format!("/api/v0/points/{encoded}")).await;
    assert_eq!(answer.json()["id"], id);

    let nowhere = api.get(&format!("/api/v0/points/{}", point(NOWHERE))).await;
    assert_eq!((nowhere.status, &*nowhere.code()), (404, "unknown_point"));

    for wrong in [
        // The id of a piece of equipment, and one that differs in its case alone.
        equipment(STATUS).to_string(),
        id.to_uppercase(),
        format!("{id}%00"),
        format!("{id}%2F"),
        format!("%20{id}"),
        "%FF%FE".to_owned(),
        "%".to_owned(),
        "%2e%2e%2f%2e%2e%2fetc%2fpasswd".to_owned(),
        "%27%20OR%201%3D1%20--".to_owned(),
        "..;".to_owned(),
        "0".to_owned(),
        "null".to_owned(),
        "x".repeat(10_000),
    ] {
        let answer = api.get(&format!("/api/v0/points/{wrong}")).await;
        assert_eq!((answer.status, &*answer.code()), (400, "invalid_id"));
        let said = String::from_utf8(answer.body).unwrap();
        for sent in ["etc", "OR 1", "xxx"] {
            assert!(!said.contains(sent), "{said}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_query_is_taken_word_for_word_or_refused() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let equipment = equipment(1);
    for (query, code, field) in [
        ("limit=0", "invalid_parameter", "limit"),
        ("limit=501", "invalid_parameter", "limit"),
        ("limit=", "invalid_parameter", "limit"),
        ("limit", "invalid_parameter", "limit"),
        ("limit=-1", "invalid_parameter", "limit"),
        ("limit=%2B5", "invalid_parameter", "limit"),
        ("limit=5.0", "invalid_parameter", "limit"),
        ("limit=1e2", "invalid_parameter", "limit"),
        ("limit=NaN", "invalid_parameter", "limit"),
        ("limit=Infinity", "invalid_parameter", "limit"),
        ("limit=%D9%A5", "invalid_parameter", "limit"),
        (
            "limit=99999999999999999999999",
            "invalid_parameter",
            "limit",
        ),
        ("limit=5&limit=5", "invalid_parameter", "limit"),
        ("after=5", "invalid_parameter", "after"),
        ("after=", "invalid_parameter", "after"),
        (&format!("after={equipment}"), "invalid_parameter", "after"),
        ("after=%FF", "invalid_parameter", "after"),
        ("Limit=5", "unknown_parameter", ""),
        ("quality=ok", "unknown_parameter", ""),
        ("=", "unknown_parameter", ""),
        ("limit=5&secret-name=7", "unknown_parameter", ""),
    ] {
        let answer = api.get(&format!("/api/v0/points?{query}")).await;
        assert_eq!((answer.status, &*answer.code()), (400, code), "{query}");
        let problem = answer.json();
        let expected = (!field.is_empty()).then_some(field);
        assert_eq!(problem["field"].as_str(), expected, "{query}");
        assert!(!problem.to_string().contains("secret-name"));
    }
    for query in ["", "limit=500", "limit=1", "limit=007", "%6Cimit=5"] {
        let answer = api.get(&format!("/api/v0/points?{query}")).await;
        assert_eq!(answer.status, 200, "{query}");
    }
    let id = point(STATUS);
    for path in [
        format!("/api/v0/points/{id}?at=now"),
        "/api/v0/stream?points=all".to_owned(),
        "/api/v0/events?before=3".to_owned(),
    ] {
        assert_eq!(api.get(&path).await.code(), "unknown_parameter", "{path}");
    }
}

#[test]
fn the_time_of_an_answer_is_never_later_than_the_moment_of_its_ages() {
    let clock = Clock::system();
    let intake = Intake::new(records(), clock.clone(), 1).unwrap();
    let arrived = clock.now();
    let observation = Observation {
        value: Ok(Value::Boolean(true)),
        unit_stated: false,
        flags: None,
        via: Via::Poll,
        arrived,
    };
    intake.take(point(STATUS), observation).unwrap();
    for _ in 0..100 {
        let (at, readings) = read_points(&clock, &intake.latest_values(), [point(STATUS)]);
        // Who adds the time since `at` to the age must not get a value that is too young.
        let by_the_time = at.monotonic().checked_duration_since(arrived.monotonic());
        assert!(readings[0].sample_age().unwrap() > by_the_time.unwrap());
    }
}
