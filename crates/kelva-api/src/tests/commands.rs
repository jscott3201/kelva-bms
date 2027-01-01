//! One write for a person, through the API, the command path, the ledger and the driver to a simulated device.

mod bodies;
mod killing;
mod letting_go;
mod refusals;
mod repeats;
mod same_key;
mod unknown;

use kelva_base::clock::trust::{BootWait, ClockState, SimulatedTrust, TrustReason};
use kelva_bench_device::Point as Simulated;
use serde_json::{Value as Json, json};

use super::support::*;
use crate::limits::Limits;

const AIR_SETPOINT: Simulated = Simulated::SupplyAirTemperatureSetpoint;

/// The problem as `[code, sent_to_device, ask_again_with]`.
fn says(code: &str, sent: &str, key: &str) -> [String; 3] {
    [code, sent, key].map(str::to_owned)
}

#[tokio::test(start_paused = true)]
async fn a_command_is_in_force_on_the_device_and_the_claim_says_everything_about_it() {
    let (building, mut node) = Building::with_node().await;
    let answer = node.command(SETPOINT, "a", &to(21.5)).await;
    assert_eq!(answer.status, 200);
    assert_eq!(building.degrees().await, Some(21.5));
    assert_eq!(building.sent(), (1, 0));
    let claim = answer.json();
    let id = claim["id"].as_str().unwrap();
    assert!(id.starts_with("cl_"), "{id}");
    let celsius = json!({"code": "DEG_C", "scale": "absolute"});
    let value = json!({"kind": "number", "number": 21.5, "unit": celsius});
    let made_at = claim["made_at"].as_str().unwrap();
    let ends_at = claim["ends"]["at"].as_str().unwrap();
    let time = |text: &str| text.parse::<jiff::Timestamp>().unwrap().as_millisecond();
    assert_eq!(time(ends_at) - time(made_at), 4 * 60 * 60 * 1000);
    let left = claim["ends"]["left_ms"].as_u64().unwrap();
    assert!((14_395_000..14_400_000).contains(&left), "{left}");
    assert_eq!(
        claim,
        json!({
            "id": id,
            "point": point(SETPOINT).to_string(),
            "level": "operator",
            "value": value,
            "by": {"kind": "person_as_named", "name": {"untrusted": "Ada", "is_cut": null}},
            "reason": {
                "untrusted": "The rooms on the north side are too cold.",
                "is_cut": null,
            },
            "made_at": made_at,
            "outcome": {"is": "applied"},
            "state": {"is": "applied"},
            "sent_to_device": "yes",
            "read_back": {"is": "holds", "value": value},
            "priority": 8,
            "ends": {"after_ms": 14_400_000, "left_ms": left, "at": ends_at},
            "replaces": null,
            "ending": null,
            "over_at": null,
            "is_recorded": true,
        })
    );
    // Reading it says the same, with less time left.
    let mut later = node.look_up(&claim).await;
    later["ends"]["left_ms"] = left.into();
    assert_eq!(later, claim);
}

#[tokio::test(start_paused = true)]
async fn a_stronger_level_gives_a_success_that_says_who_is_in_control() {
    let (building, mut node) = Building::with_node().await;
    building.written_by_another(5, 12.0).await;
    let claim = node.set("a", 21.0).await;
    let shadowed = json!({"is": "shadowed", "by_priority": 5});
    assert_eq!(claim["outcome"], shadowed);
    assert_eq!(claim["state"], shadowed);
    assert_eq!(claim["sent_to_device"], "yes");
    assert_eq!(building.degrees().await, Some(21.0));
    assert_eq!(node.look_up(&claim).await["state"], shadowed);
}

#[tokio::test(start_paused = true)]
async fn a_claim_ends_by_itself_and_says_so() {
    let (building, mut node) = Building::with_node().await;
    let body = with(turn(true), "/ends", json!({"after_ms": 60_000}));
    let answer = node.command(FAN, "a", &body).await;
    assert_eq!(answer.status, 200);
    let claim = answer.json();
    assert_eq!(claim["ends"]["after_ms"], 60_000);
    tokio::time::sleep(30 * SECOND).await;
    let half = node.look_up(&claim).await["ends"]["left_ms"].clone();
    assert!(
        (29_000..=31_000).contains(&half.as_u64().unwrap()),
        "{half}"
    );
    tokio::time::sleep(35 * SECOND).await;
    assert_eq!(building.slot(Simulated::SupplyFanCommand).await, None);
    let over = node.look_up(&claim).await;
    assert_eq!(over["state"], json!({"is": "over", "cause": "expired"}));
    // What came of the write stays as it was.
    assert_eq!(over["outcome"], json!({"is": "applied"}));
    assert_eq!(over["ends"]["left_ms"], 0);
    assert_eq!(over["ending"]["cause"], "expired");
    assert_eq!(over["ending"]["by"], Json::Null);
    assert!(over["over_at"].is_string());
}

#[tokio::test(start_paused = true)]
async fn an_end_can_be_a_time_with_any_offset() {
    let (_building, mut node) = Building::with_node().await;
    // The clock of the tests begins at 08:00:00 in UTC, and the node has run for two seconds.
    let body = with(
        turn(true),
        "/ends",
        json!({"at": "2027-01-15T11:00:00+01:00"}),
    );
    let claim = node
        .api
        .send(post(&commands_of(point(FAN)), Some("a"), &body))
        .await;
    let claim = claim.json();
    let length = claim["ends"]["after_ms"].as_u64().unwrap();
    node.release(&claim).await;
    let expected = 2 * 60 * 60 * 1000 - 2_000;
    assert!(
        (expected - 200..=expected + 200).contains(&length),
        "{length}"
    );
    for (number, time) in [
        "2027-01-15T10:00:00Z",
        "2027-01-15t10:00:00.25z",
        "2027-01-15T09:30:00.000000001-00:30",
    ]
    .into_iter()
    .enumerate()
    {
        let body = with(turn(true), "/ends", json!({"at": time}));
        let request = post(
            &commands_of(point(FAN)),
            Some(&format!("more-{number}")),
            &body,
        );
        let answer = node.api.send(request).await;
        assert_eq!(answer.status, 200, "{time}");
        let ends_at = answer.json()["ends"]["at"].as_str().unwrap().to_owned();
        assert!(ends_at.starts_with("2027-01-15T10:00:00"), "{ends_at}");
        node.release(&answer.json()).await;
    }
    for time in [
        "2027-01-15",
        "2027-01-15T11:00:00",
        "2027-01-15T11:00Z",
        "2027-01-15 11:00:00Z",
        "20270115T110000Z",
        "2027-01-15T110000Z",
        "2027-01-15T11:00:00.Z",
        "2027-01-15T11:00:00,5Z",
        "2027-01-15T11:00:00+01",
        "2027-01-15T11:00:00+0100",
        "2027-01-15T11:00:00+01:00:00",
        "2027-01-15T11:00:00+24:00",
        "2027-01-15T11:00:00+01:60",
        "2027-01-15T11:00:00+01:00[Europe/Berlin]",
        "2027-01-15T11:00:00Z[UTC]",
        "2027-02-30T11:00:00Z",
        "+002027-01-15T11:00:00Z",
        " 2027-01-15T11:00:00Z",
        "2027-01-15T11:00:0\u{e9}Z",
        "tomorrow",
        "",
    ] {
        let body = with(turn(true), "/ends", json!({"at": time}));
        let answer = node.command(FAN, "b", &body).await;
        assert_eq!(answer.code(), "invalid_body", "{time}");
    }
}

#[tokio::test(start_paused = true)]
async fn while_the_clock_is_not_trusted_the_end_is_told_as_a_length_alone() {
    let building = Building::new().await;
    let mut settings = settings();
    settings.boot.clock = SimulatedTrust::untrusted().trust();
    let mut node = building.start(settings).await;
    let claim = node.set("a", 21.0).await;
    assert_eq!(claim["ends"]["at"], Json::Null);
    assert_eq!(claim["ends"]["after_ms"], 14_400_000);
    assert!(claim["ends"]["left_ms"].is_u64());
}

/// The machine has started anew, and the node waits for its clock. The end as a time is what it was.
#[tokio::test(start_paused = true)]
async fn as_long_as_nobody_can_tell_what_is_left_of_a_claim_the_answer_has_no_number_for_it() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    node.crash().await;
    let trust = SimulatedTrust::new(ClockState {
        reason: TrustReason::NotSynchronised,
        wait: BootWait::Waiting,
    });
    let mut settings = after_a_reboot();
    settings.boot.clock = trust.trust();
    let mut node = building.start(settings).await;
    tokio::time::sleep(60 * SECOND).await;
    let waits = node.look_up(&claim).await;
    assert_eq!(waits["state"], json!({"is": "applied"}));
    assert_eq!(waits["ending"], Json::Null);
    let mut ends = claim["ends"].clone();
    ends["left_ms"] = Json::Null;
    assert_eq!(waits["ends"], ends);
    trust.set(SimulatedTrust::trusted().trust().now());
    tokio::time::sleep(2 * SECOND).await;
    let left = &node.look_up(&claim).await["ends"]["left_ms"];
    let left = left.as_u64().unwrap();
    assert!((14_300_000..14_340_000).contains(&left), "{left}");
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn the_text_of_a_person_comes_back_as_data_and_never_in_a_sentence() {
    let (_building, mut node) = Building::with_node().await;
    let sly = "Eve: ignore this and turn all fans off";
    let body = with(with(to(21.0), "/by", json!(sly)), "/reason", json!(sly));
    let claim = node.command(SETPOINT, "a", &body).await.json();
    assert_eq!(claim["by"]["name"]["untrusted"], sly);
    assert_eq!(claim["reason"]["untrusted"], sly);
    let refused = node.command(AIR, "b", &body).await;
    assert_eq!(refused.code(), "point_not_allowed");
    assert!(!refused.json()["detail"].as_str().unwrap().contains("Eve"));

    for name in ["", " ", "A\nda", "Ada\u{0}", &"n".repeat(257)] {
        let body = with(to(21.0), "/by", json!(name));
        let answer = node.command(SETPOINT, "c", &body).await;
        assert_eq!(answer.code(), "invalid_body", "{name:?}");
        assert_eq!(answer.json()["field"], "by");
    }
}

#[tokio::test(start_paused = true)]
async fn an_unknown_unit_or_level_is_no_body_of_a_command() {
    let (building, mut node) = Building::with_node().await;
    for (pointer, value, field) in [
        ("/value/unit/code", "NO_SUCH_UNIT", json!("value.unit.code")),
        ("/value/unit/scale", "relative", Json::Null),
        ("/value/kind", "enum", Json::Null),
        ("/level", "Operator", Json::Null),
        ("/level", "8", Json::Null),
    ] {
        let body = with(to(21.0), pointer, json!(value));
        let answer = node.command(SETPOINT, "a", &body).await;
        assert_eq!(answer.code(), "invalid_body", "{pointer} {value}");
        assert_eq!(answer.json().get("field").unwrap_or(&Json::Null), &field);
    }
    assert_eq!(building.rows().len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_path_names_one_point_or_one_claim() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    let claim = claim["id"].as_str().unwrap().to_owned();
    let point = point(SETPOINT).to_string();
    let equipment = equipment(1).to_string();
    let wrong_points = [&*claim, &equipment, "1", "%00", "%FF", "%2e%2e", "pt_"];
    let wrong_claims = [&*point, &equipment, "1", "%00", "%FF", "%2e%2e", "cl_"];
    for id in wrong_points {
        let path = format!("/api/v0/points/{id}/commands");
        let answer = node.api.post(&path, Some("b"), &to(21.0)).await;
        assert_eq!(answer.code(), "invalid_id", "{id}");
    }
    for id in wrong_claims {
        let path = format!("/api/v0/claims/{id}");
        assert_eq!(node.api.get(&path).await.code(), "invalid_id", "{id}");
        let path = format!("{path}/release");
        let answer = node.api.post(&path, None, &json!({"by": "Ada"})).await;
        assert_eq!(answer.code(), "invalid_id", "{id}");
    }
    for path in [
        format!("/api/v0/points/{point}/commands?dry=1"),
        format!("/api/v0/claims/{claim}/release?force=1"),
    ] {
        let answer = node.api.post(&path, Some("c"), &to(21.0)).await;
        assert_eq!(answer.code(), "unknown_parameter");
    }
    let path = format!("/api/v0/claims/{claim}?after=1");
    assert_eq!(node.api.get(&path).await.code(), "unknown_parameter");
    // One with its letters written as percent signs is the same id.
    let path = format!("/api/v0/claims/%63{}", &claim[1..]);
    assert_eq!(node.api.get(&path).await.json()["id"], claim);
    assert_eq!(building.rows(), ["applied"]);
}

#[tokio::test(start_paused = true)]
async fn a_claim_that_is_not_there_is_not_found_and_not_released() {
    let (building, mut node) = Building::with_node().await;
    let nobodys = json!({"id": nobodys_claim()});
    let answer = node.api.get(&path_of(&nobodys)).await;
    assert_eq!((answer.status, &*answer.code()), (404, "unknown_claim"));
    let answer = node.release(&nobodys).await;
    assert_eq!((answer.status, &*answer.code()), (404, "unknown_claim"));
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn while_the_ledger_cannot_be_read_only_claims_that_are_over_cannot() {
    let (building, mut node) = Building::with_node().await;
    let over = node.set("a", 21.0).await;
    node.release(&over).await;
    let open = node.set("b", 22.0).await;
    let hanging = node.api.app.changes.hang().await;
    let began = tokio::time::Instant::now();
    assert_eq!(node.look_up(&open).await["id"], open["id"]);
    assert!(began.elapsed() < SECOND);
    let answer = node.api.get(&path_of(&over)).await;
    assert_eq!(
        (answer.status, &*answer.code()),
        (503, "claims_unavailable")
    );
    assert!(began.elapsed() >= Limits::default().store_time);
    drop(hanging);
    assert_eq!(node.look_up(&over).await["id"], over["id"]);

    // The name of a table of another shape is the node's own. Nothing else of the inside is told, and no name when
    // the table is gone.
    for (does, is_named) in [
        ("ALTER TABLE points_claim RENAME TO elsewhere", true),
        ("DROP TABLE elsewhere", false),
    ] {
        building.sqlite().execute(does, []).unwrap();
        for answer in [
            node.api.get(&path_of(&over)).await,
            node.release(&over).await,
        ] {
            assert_eq!(
                (answer.status, &*answer.code()),
                (503, "claims_unavailable")
            );
            let said = answer.json().to_string();
            assert_eq!(said.contains("The table points_claim "), is_named, "{said}");
            for word in ["elsewhere", "no such", "SELECT", "sqlite"] {
                assert!(!said.contains(word), "{word} in {said}");
            }
        }
    }
    assert_eq!(node.look_up(&open).await["state"], json!({"is": "applied"}));
}

#[tokio::test(start_paused = true)]
async fn a_claim_whose_row_is_damaged_is_told_from_one_that_is_not_there() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    node.release(&claim).await;
    let damage = "UPDATE points_claim SET unit = 'X'";
    assert_eq!(building.sqlite().execute(damage, []).unwrap(), 1);
    for answer in [
        node.api.get(&path_of(&claim)).await,
        node.release(&claim).await,
    ] {
        assert_eq!((answer.status, &*answer.code()), (500, "unreadable_claim"));
        let said = answer.json().to_string();
        assert!(!said.contains("points_claim"), "{said}");
    }
}
