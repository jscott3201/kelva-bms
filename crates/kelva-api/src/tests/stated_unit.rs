//! The mark of a unit that a person has stated: at the value of a point, at its last good one, and nowhere else.

use std::time::Duration;

use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{Instead, Point as Simulated};
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Value, Via};
use kelva_points::text::FieldText;
use serde_json::{Value as Json, json};
use tokio::time::sleep;

use super::support::*;

/// The point with the statement that its device gives the unit.
fn stated(mut point: Point) -> Point {
    let Accepts::Number { unit_is_stated, .. } = &mut point.accepts else {
        panic!("{point:?}");
    };
    *unit_is_stated = true;
    point
}

/// The site whose supply air temperature has a unit that is stated.
fn site_with_a_statement() -> Site {
    let declared = |it: Point| match it.id == point(SUPPLY_AIR) {
        true => stated(it),
        false => it,
    };
    Site::of(records().into_iter().map(declared).collect())
}

/// Takes in a supply air temperature, whose unit the device said or did not say.
fn take(site: &Site, number: f64, unit_stated: bool) {
    let observation = Observation {
        value: Ok(Value::Number(number)),
        unit_stated,
        flags: None,
        via: Via::Poll,
        arrived: site.clock.clock().now(),
    };
    site.intake.take(point(SUPPLY_AIR), observation).unwrap();
}

/// How many fields of this name are anywhere in an answer.
fn count(answer: &Json, name: &str) -> usize {
    match answer {
        Json::Object(fields) => {
            let here = usize::from(fields.contains_key(name));
            here + fields.values().map(|it| count(it, name)).sum::<usize>()
        }
        Json::Array(entries) => entries.iter().map(|it| count(it, name)).sum(),
        _ => 0,
    }
}

#[tokio::test(start_paused = true)]
async fn a_stated_unit_is_marked_at_the_ok_value_and_at_the_last_good_one_until_the_device_names_it()
 {
    let site = site_with_a_statement();
    let mut api = Api::new(&site);
    let take = |number, unit_stated| take(&site, number, unit_stated);
    let path = format!("/api/v0/points/{}", point(SUPPLY_AIR));
    let never = api.get(&path).await.json();
    assert_eq!(count(&never, "unit_stated"), 0, "{never}");
    for is_stated in [true, false] {
        let value = |number: f64, age_ms: u64| {
            let unit = json!({"code": "DEG_C", "scale": "absolute"});
            let value = json!({"kind": "number", "number": number, "unit": unit});
            json!({"value": value, "age_ms": age_ms, "unit_stated": is_stated})
        };
        take(14.5, is_stated);
        let ok = api.get(&path).await.json();
        let mut expected = value(14.5, 0);
        expected["quality"] = json!("ok");
        assert_eq!(ok["state"], expected);
        // The answer with every point has the same.
        let list = api.get("/api/v0/points").await.json();
        let of_all = list["points"].as_array().unwrap();
        let listed = of_all.iter().find(|it| it["id"] == ok["id"]).unwrap();
        assert_eq!(listed["state"], expected);

        site.clock.advance(Duration::from_secs(15));
        let stale = api.get(&path).await.json();
        assert_eq!(stale["state"]["quality"], "stale");
        assert_eq!(stale["state"]["last_good"], value(14.5, 15_000));
        // One that is refused says nothing of the one before it, whatever the device said of its unit.
        for refused in [true, false] {
            take(f64::NAN, refused);
            let bad = api.get(&path).await.json();
            assert_eq!(bad["state"]["quality"], "bad");
            assert_eq!(bad["state"]["last_good"], value(14.5, 15_000));
            assert_eq!(count(&bad, "unit_stated"), 1, "{bad}");
        }
        let (reason, at) = (FieldText::new("no answer"), site.clock.clock().now());
        let down = site.intake.mark_down(point(SUPPLY_AIR), reason, at);
        down.unwrap();
        let down = api.get(&path).await.json();
        assert_eq!(down["state"]["quality"], "down");
        assert_eq!(down["state"]["last_good"], value(14.5, 15_000));
    }
}

/// Nothing but the mark changes: the device begins to name the unit, and stops again.
#[tokio::test(start_paused = true)]
async fn the_next_message_of_the_stream_says_it_when_only_the_mark_has_changed() {
    let site = site_with_a_statement();
    let mut api = Api::new(&site);
    take(&site, 14.5, true);
    let mut follower = Follower::open(&mut api, None).await;
    let id = json!(point(SUPPLY_AIR).to_string());
    let snapshot = follower.expect("snapshot").await;
    let of_all = snapshot["points"].as_array().unwrap();
    let begun = of_all.iter().find(|it| it["id"] == id).unwrap();
    assert_eq!(begun["state"]["unit_stated"], true);
    for is_stated in [false, true] {
        take(&site, 14.5, is_stated);
        let changes = follower.expect("changes").await;
        let [told] = changes["points"].as_array().unwrap().as_slice() else {
            panic!("{changes}");
        };
        let state = &told["state"];
        assert_eq!((&told["id"], &state["quality"]), (&id, &json!("ok")));
        assert_eq!(state["value"], begun["state"]["value"]);
        assert_eq!(state["unit_stated"], is_stated);
    }
}

/// Nobody states a unit there: what was commanded is in the unit of the point, and a slot holds what somebody wrote.
#[tokio::test(start_paused = true)]
async fn no_answer_about_a_claim_or_a_slot_says_that_a_unit_was_stated() {
    let setpoint = Simulated::SupplyAirTemperatureSetpoint;
    let building = Building::new().await;
    let mut settings = settings();
    settings.allowed = settings.allowed.into_iter().take(1).map(stated).collect();
    let mut node = building.start(settings).await;
    building.written_by_another(5, 18.0).await;
    // The device names the unit, so it takes the command although the unit is stated.
    let claim = node.set("first", 21.0).await;
    let read = node.look_up(&claim).await;
    let path = format!("/api/v0/points/{}", point(SETPOINT));
    let named = node.api.get(&path).await.json();
    assert_eq!(named["state"]["unit_stated"], false, "{named}");

    let no_units = Instead::Value(PropertyValue::Enumerated(95));
    let object = setpoint.object();
    building
        .device
        .answer_with(object, PropertyIdentifier::UNITS, no_units);
    sleep(10 * SECOND).await;
    let silent = node.api.get(&path).await.json();
    assert_eq!(silent["state"]["quality"], "ok", "{silent}");
    assert_eq!(silent["state"]["unit_stated"], true, "{silent}");
    let refused = node.command(SETPOINT, "second", &to(22.0)).await;
    assert_eq!(refused.code(), "device_unit_differs");
    let released = node.release(&claim).await;
    assert_eq!(released.status, 200);
    for answer in [claim, read, refused.json(), released.json()] {
        // Each has the value that was commanded with its unit, and the first two and the last what the slot holds.
        assert!(count(&answer, "number") > 0, "{answer}");
        assert!(count(&answer, "scale") > 0, "{answer}");
        assert_eq!(count(&answer, "unit_stated"), 0, "{answer}");
    }
    assert_eq!(building.sent(), (1, 1));
}
