//! Every rule by which the ledger refuses a write, as a caller sees it.

use std::collections::BTreeSet;

use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::primitives::PropertyValue;
use kelva_base::supervision::Fence;
use kelva_bench_device::Instead;
use kelva_points::command::{EndCause, LevelTable, Refusal, Sent};
use kelva_points::point::{Accepts, PointUnit, Scale, Unit};
use serde_json::json;
use tokio::time::sleep;

use super::*;
use crate::problem::Code;

/// The status of each rule, and which key to use after it. The rule that is not met here cannot be: JSON has no
/// number that is none.
const ANSWERS: [(Refusal, u16, &str); 28] = [
    (Refusal::KeyOfAnotherRequest, 422, "new_key"),
    (Refusal::LevelTableNotConfirmed, 409, "new_key"),
    (Refusal::PointNotAllowed, 403, "new_key"),
    (Refusal::NotOnLoopback, 403, "new_key"),
    (Refusal::LevelNotOffered, 403, "new_key"),
    (Refusal::WrongKind, 422, "new_key"),
    (Refusal::NotFinite, 422, "new_key"),
    (Refusal::WrongUnit, 422, "new_key"),
    (Refusal::OutOfRange, 422, "new_key"),
    (Refusal::EndNotAfterNow, 422, "new_key"),
    (Refusal::EndTooFar, 422, "new_key"),
    (Refusal::NoReason, 422, "new_key"),
    (Refusal::ReasonTooLong, 422, "new_key"),
    (Refusal::ReasonNotPlain, 422, "new_key"),
    (Refusal::EarlierClaimUnreadable, 409, "new_key"),
    (Refusal::NotCommandable, 409, "new_key"),
    (Refusal::PointMoved, 409, "new_key"),
    (Refusal::ValueNotHeld, 422, "new_key"),
    (Refusal::AnotherDevice, 409, "new_key"),
    (Refusal::DeviceUnreachable, 503, "new_key"),
    (Refusal::EarlierClaimOpen, 409, "new_key"),
    (Refusal::DeviceUnitDiffers, 409, "new_key"),
    (Refusal::HeldByAnotherSystem, 409, "new_key"),
    (Refusal::TooLate, 503, "new_key"),
    (Refusal::StorageFailed, 503, "same_key"),
    (Refusal::StorageNotKnown, 503, "same_key"),
    (Refusal::TooManyWaiting, 503, "same_key"),
    (Refusal::PartEnded, 503, "same_key"),
];

/// Checks that this is the answer for `rule`, and that the claim in it says the same. Nothing of the store is told.
fn check(answer: &Answer, rule: Refusal) {
    check_all_but_the_table(answer, rule);
    let words = answer.json().to_string();
    assert!(!words.contains("points_claim"), "{words}");
}

/// The same for the one refusal that may name the table of the claims: when somebody altered it.
fn check_all_but_the_table(answer: &Answer, rule: Refusal) {
    let code = rule.code();
    let of_rule = ANSWERS.iter().find(|(of, ..)| *of == rule);
    let (_, status, key) = of_rule.unwrap();
    assert_eq!(answer.problem(), says(code, "no", key));
    assert_eq!(answer.status, *status, "{code}");
    let problem = answer.json();
    let claim = &problem["claim"];
    assert_eq!(claim["outcome"]["is"], "refused", "{problem}");
    assert_eq!(claim["outcome"]["rule"], code);
    assert_eq!(claim["state"], json!({"is": "refused"}));
    assert_eq!(claim["sent_to_device"], "no");
    let words = problem.to_string();
    for inside in ["SQL", "sqlite", "node.db", "constraint"] {
        assert!(!words.contains(inside), "{words}");
    }
}

#[test]
fn every_rule_and_every_failure_of_the_ledger_has_a_code_that_is_spelled_the_same() {
    for rule in Refusal::ALL {
        assert_eq!(Code::from(rule).as_str(), rule.code());
        let answer = ANSWERS.iter().find(|(of, ..)| *of == rule);
        let (_, status, _) = answer.unwrap_or_else(|| panic!("{rule:?} has no answer"));
        assert_eq!(Code::from(rule).status(), *status, "{rule:?}");
    }
    let codes: BTreeSet<_> = Refusal::ALL.map(Code::from).into_iter().collect();
    assert_eq!(codes.len(), Refusal::ALL.len());
    let failures = [
        EndCause::WriteFailed,
        EndCause::WriteNotConfirmed,
        EndCause::ReplacedByAnotherWriter,
    ];
    for cause in failures {
        let why = kelva_points::command::Failed {
            cause,
            text: "why".to_owned(),
        };
        let problem = crate::problem::Problem::failed(&why, Sent::Yes, None);
        let problem: Json = serde_json::from_slice(&problem.to_json()).unwrap();
        assert_eq!(problem["code"], cause.code());
        assert_eq!(problem["status"], 502);
        assert_eq!(problem["sent_to_device"], "yes");
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_request_itself_breaks_is_refused_with_a_claim_that_says_so() {
    let (building, mut node) = Building::with_node().await;
    let body = |pointer: &str, value: Json| with(to(21.0), pointer, value);
    let days = 24 * 60 * 60 * 1000_u64;
    let difference = json!({"code": "DEG_C", "scale": "difference"});
    let cases = [
        (AIR, to(21.0), Refusal::PointNotAllowed),
        (NOWHERE, to(21.0), Refusal::PointNotAllowed),
        (
            SETPOINT,
            body("/level", json!("emergency")),
            Refusal::LevelNotOffered,
        ),
        (
            SETPOINT,
            body("/level", json!("agent")),
            Refusal::LevelNotOffered,
        ),
        (SETPOINT, turn(true), Refusal::WrongKind),
        (
            SETPOINT,
            body("/value", json!({"kind": "multistate", "state": 21})),
            Refusal::WrongKind,
        ),
        (
            SETPOINT,
            body("/value", json!({"kind": "text", "text": "21"})),
            Refusal::WrongKind,
        ),
        (
            SETPOINT,
            body("/value", json!({"kind": "number", "number": 21})),
            Refusal::WrongUnit,
        ),
        (
            SETPOINT,
            body("/value/unit", Json::Null),
            Refusal::WrongUnit,
        ),
        (
            SETPOINT,
            body("/value/unit", difference),
            Refusal::WrongUnit,
        ),
        (
            SETPOINT,
            body("/value/unit/code", json!("DEG_F")),
            Refusal::WrongUnit,
        ),
        (SETPOINT, to(30.01), Refusal::OutOfRange),
        (SETPOINT, to(-1e300), Refusal::OutOfRange),
        (
            SETPOINT,
            body("/ends", json!({"after_ms": 0})),
            Refusal::EndNotAfterNow,
        ),
        (
            SETPOINT,
            body("/ends", json!({"at": "1970-01-01T00:00:00Z"})),
            Refusal::EndNotAfterNow,
        ),
        (
            SETPOINT,
            body("/ends", json!({"after_ms": 7 * days + 1})),
            Refusal::EndTooFar,
        ),
        (
            SETPOINT,
            body("/ends", json!({"after_ms": u64::MAX})),
            Refusal::EndTooFar,
        ),
        (
            SETPOINT,
            body("/ends", json!({"at": "9999-12-30T00:00:00Z"})),
            Refusal::EndTooFar,
        ),
        (SETPOINT, body("/reason", json!(" ")), Refusal::NoReason),
        (
            SETPOINT,
            body("/reason", json!("r".repeat(257))),
            Refusal::ReasonTooLong,
        ),
        (
            SETPOINT,
            body("/reason", json!("too\ncold")),
            Refusal::ReasonNotPlain,
        ),
    ];
    for (number, (point, body, rule)) in cases.into_iter().enumerate() {
        let key = format!("key-{number}");
        let answer = node.command(point, &key, &body).await;
        check(&answer, rule);
        assert_eq!(answer.header("retry-after"), None);
        // The node keeps the refusal. The claim of it can be read, and there is nothing to let go of.
        let again = node.command(point, &key, &body).await;
        assert_eq!(again.json(), answer.json());
        let claim = answer.json()["claim"].clone();
        assert_eq!(claim["ends"], Json::Null);
        assert_eq!(node.look_up(&claim).await, claim);
        let released = node.release(&claim).await;
        assert_eq!((released.status, released.json()), (200, claim));
        assert_eq!(building.rows().len(), number + 1);
        sleep(5 * SECOND).await;
    }
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_written_before_a_person_has_confirmed_the_level_table() {
    let building = Building::new().await;
    let mut settings = settings();
    settings.table = LevelTable::shipped();
    let mut node = building.start(settings).await;
    let answer = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&answer, Refusal::LevelTableNotConfirmed);
    assert_eq!(building.sent(), (0, 0));
}

/// The address is one that no machine has (RFC 5737), and the link is in memory.
#[tokio::test(start_paused = true)]
async fn a_device_off_loopback_gets_no_write_and_no_release() {
    let (building, mut node) = Building::with_node().await;
    let held = node.set("a", 21.0).await;
    node.crash().await;
    building
        .link
        .move_device("192.0.2.2:47808".parse().unwrap());
    let mut node = building.start(settings()).await;
    let answer = node.command(SETPOINT, "b", &to(22.0)).await;
    check(&answer, Refusal::NotOnLoopback);
    // A release is taken, and its claim says that it is not over.
    sleep(60 * SECOND).await;
    assert_eq!(node.look_up(&held).await["state"]["is"], "unconfirmed");
    let answer = node.release(&held).await;
    assert_eq!(answer.status, 200);
    sleep(300 * SECOND).await;
    let ending = json!({"is": "ending", "is_abandoned": false});
    for claim in [answer.json(), node.look_up(&held).await] {
        assert_eq!(claim["state"], ending);
        assert_eq!(claim["ending"]["cause"], "released");
    }
    assert_eq!(building.sent(), (1, 0));
    assert_eq!(building.degrees().await, Some(21.0));
}

#[tokio::test(start_paused = true)]
async fn what_the_device_cannot_take_is_refused() {
    let building = Building::new().await;
    let mut settings = settings();
    settings.allowed = outputs();
    // The setpoint is at the fan by mistake. A number is no state.
    let objects = [
        Simulated::SupplyFanCommand,
        Simulated::SupplyAirTemperatureSetpoint,
        Simulated::SupplyAirTemperature,
    ];
    let mut node = building.start_on(settings, &objects).await;
    let answer = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&answer, Refusal::ValueNotHeld);
    let answer = node.command(AIR, "b", &to(21.0)).await;
    check(&answer, Refusal::NotCommandable);
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_silent_or_another_one_gets_nothing() {
    let (mut building, mut node) = Building::with_node().await;
    building.device.stop_answering();
    let answer = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&answer, Refusal::DeviceUnreachable);
    // It was to last for 4 hours, and was never in force.
    let ends = &answer.json()["claim"]["ends"];
    assert_eq!(ends["after_ms"], 14_400_000);
    assert_eq!(ends["left_ms"], Json::Null);
    // Nobody knows when it answers again, and the node keeps the refusal for this key.
    assert_eq!(answer.header("retry-after"), None);
    building.exchange_device().await;
    sleep(60 * SECOND).await;
    let answer = node.command(SETPOINT, "b", &to(21.0)).await;
    check(&answer, Refusal::AnotherDevice);
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_number_with_hundreds_of_digits_is_told_in_a_few() {
    let (building, mut node) = Building::with_node().await;
    for (number, told) in [
        (1e300, "1e300"),
        (5e-324, "5e-324"),
        (-1.5e25, "-1.5e25"),
        (30.000_000_000_000_004, "30.000000000000004"),
    ] {
        let answer = node.command(SETPOINT, told, &to(number)).await;
        check(&answer, Refusal::OutOfRange);
        let expected = format!("{told} is not between 10 and 30.");
        assert_eq!(answer.json()["detail"], *expected);
        assert_eq!(answer.json()["claim"]["outcome"]["detail"], *expected);
        assert_eq!(answer.json()["claim"]["value"]["number"], number);
    }
    assert_eq!(building.sent(), (0, 0));
}

/// The API knows the name of each of them, or the answer would be that the body is none.
#[tokio::test(start_paused = true)]
async fn a_command_can_be_in_any_unit_of_the_node_and_only_one_in_that_of_its_point_is_sent() {
    let building = Building::new().await;
    let units = PropertyIdentifier::UNITS;
    let fahrenheit = Instead::Value(PropertyValue::Enumerated(64));
    building
        .device
        .answer_with(AIR_SETPOINT.object(), units, fahrenheit);
    let mut settings = settings();
    settings.allowed[0].accepts = Accepts::Number {
        unit: Some(PointUnit {
            unit: Unit::DegreesFahrenheit,
            scale: Scale::Absolute,
        }),
        unit_is_stated: false,
        range: Some(50.0..=86.0),
    };
    let mut node = building.start(settings).await;
    let body = |unit: &str| with(to(70.5), "/value/unit/code", json!(unit));
    for unit in Unit::ALL {
        if *unit != Unit::DegreesFahrenheit {
            let answer = node
                .command(SETPOINT, unit.code(), &body(unit.code()))
                .await;
            check(&answer, Refusal::WrongUnit);
        }
    }
    assert_eq!(building.sent(), (0, 0));

    let answer = node.command(SETPOINT, "own", &body("DEG_F")).await;
    assert_eq!(answer.status, 200, "{:?}", answer.json());
    let value =
        json!({"kind": "number", "number": 70.5, "unit": {"code": "DEG_F", "scale": "absolute"}});
    assert_eq!(answer.json()["value"], value);
    assert_eq!(answer.json()["outcome"], json!({"is": "applied"}));
    assert_eq!(building.degrees().await, Some(70.5));
    assert_eq!(building.sent(), (1, 0));
    // The reading of the point is in its own unit too.
    sleep(6 * SECOND).await;
    let reading = node
        .api
        .get(&format!("/api/v0/points/{}", point(SETPOINT)))
        .await;
    assert_eq!(reading.json()["state"]["value"], value);
}

#[tokio::test(start_paused = true)]
async fn a_unit_that_is_another_one_on_the_device_is_refused() {
    let (building, mut node) = Building::with_node().await;
    // Degrees Fahrenheit.
    let fahrenheit = Instead::Value(PropertyValue::Enumerated(64));
    let units = PropertyIdentifier::UNITS;
    building
        .device
        .answer_with(AIR_SETPOINT.object(), units, fahrenheit);
    let answer = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&answer, Refusal::DeviceUnitDiffers);
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn the_value_of_another_system_stays() {
    let (building, mut node) = Building::with_node().await;
    building.written_by_another(8, 25.0).await;
    let answer = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&answer, Refusal::HeldByAnotherSystem);
    let detail = answer.json()["detail"].as_str().unwrap().to_owned();
    assert_eq!(detail, "Slot 8 holds 25, and the node has no claim there.");
    assert_eq!(building.degrees().await, Some(25.0));
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn a_write_whose_time_is_over_before_it_is_sent_is_not_sent() {
    let (building, mut node) = Building::with_node().await;
    building.device.answer_after(SECOND);
    let body = with(to(21.0), "/ends", json!({"after_ms": 500}));
    let answer = node.command(SETPOINT, "a", &body).await;
    check(&answer, Refusal::TooLate);
    assert_eq!(building.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn an_earlier_claim_at_another_place_or_damaged_is_in_the_way() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    node.crash().await;
    let mut moved = settings();
    moved.table = {
        let grace = kelva_points::command::PersonName::new("Grace").unwrap();
        let table = LevelTable::new([7, 9, 10, 12, 13, 14, 15]).unwrap();
        table.confirmed(grace, std::time::UNIX_EPOCH)
    };
    let mut node = building.start(moved).await;
    let answer = node.command(SETPOINT, "b", &to(22.0)).await;
    check(&answer, Refusal::PointMoved);
    node.crash().await;

    let damage = format!(
        "UPDATE points_claim SET unit = 'X' WHERE claim = '{}'",
        claim["id"].as_str().unwrap()
    );
    assert_eq!(building.sqlite().execute(&damage, []).unwrap(), 1);
    let mut node = building.start(settings()).await;
    let answer = node.command(SETPOINT, "c", &to(22.0)).await;
    check(&answer, Refusal::EarlierClaimUnreadable);
    let detail = answer.json()["detail"].as_str().unwrap().to_owned();
    assert!(!detail.contains(SAYS_NOTHING), "{detail}");
    // The node cannot end what it cannot read, and does not say that it did.
    let answer = node.release(&claim).await;
    assert_eq!((answer.status, &*answer.code()), (500, "unreadable_claim"));
    assert_eq!(building.sent(), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_write_that_may_still_land_keeps_the_next_one_waiting_for_a_number_of_seconds() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.answer_after(SECOND / 2);
    let path = format!("{}/release", path_of(&claim));
    let releasing = node.api.begin(post(&path, None, &json!({"by": "Ada"})));
    while building.sent().1 == 0 {
        sleep(SECOND / 100).await;
    }
    building.device.lose_answers();
    building.device.answer_truly();
    let answer = releasing.await.unwrap();
    assert_eq!(answer.json()["state"]["is"], "ending");
    building.device.resume_answering();

    let answer = node.command(SETPOINT, "b", &to(22.0)).await;
    check(&answer, Refusal::EarlierClaimOpen);
    let wait = answer.json()["retry_after_s"].as_u64().unwrap();
    assert!((1..=6).contains(&wait), "{wait}");
    // The words say the same, and the header too.
    let detail = answer.json()["detail"].as_str().unwrap().to_owned();
    assert!(
        detail.ends_with(&format!("try again in {wait} s.")),
        "{detail}"
    );
    assert_eq!(answer.header("retry-after"), Some(&*wait.to_string()));
    let claim = answer.json()["claim"].clone();
    assert!(!claim.to_string().contains("try again"), "{claim}");
    sleep(u32::try_from(wait).unwrap() * SECOND).await;
    // The same key gives the old refusal, whose seconds are over. Another one is written.
    let again = node.command(SETPOINT, "b", &to(22.0)).await;
    check(&again, Refusal::EarlierClaimOpen);
    assert_eq!(again.json().get("retry_after_s"), None);
    assert_eq!(again.header("retry-after"), None);
    let first = "This is the answer to the first request with this key. An earlier claim on the point had not ended then. A new key asks again.";
    assert_eq!(again.json()["detail"], first);
    assert!(!again.json().to_string().contains("try again"));
    let claim = node.set("c", 22.0).await;
    assert_eq!(claim["outcome"]["is"], "applied");
    assert_eq!(building.degrees().await, Some(22.0));

    node.crash().await;
    let mut node = building.start(after_a_reboot()).await;
    let again = node.command(SETPOINT, "b", &to(22.0)).await;
    check(&again, Refusal::EarlierClaimOpen);
    assert_eq!(again.json()["detail"], first);
}

#[tokio::test(start_paused = true)]
async fn when_only_an_answer_of_the_device_is_missing_no_time_is_named() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    building.device.stop_answering();
    assert_eq!(node.release(&claim).await.json()["state"]["is"], "ending");
    let mut with_a_time = 0;
    let answer = loop {
        let key = format!("later-{with_a_time}");
        let answer = node.command(SETPOINT, &key, &to(22.0)).await;
        check(&answer, Refusal::EarlierClaimOpen);
        if answer.json().get("retry_after_s").is_none() {
            break answer;
        }
        with_a_time += 1;
    };
    let detail = answer.json()["detail"].as_str().unwrap().to_owned();
    assert!(
        detail.ends_with("the device has to answer first."),
        "{detail}"
    );
    assert_eq!(answer.header("retry-after"), None);
}

/// The API that took the command was given up before the write began. The next one carries out the very same command.
#[tokio::test(start_paused = true)]
async fn a_command_of_an_api_that_is_over_is_sent_by_the_next_one_with_the_same_key() {
    let (building, mut node) = Building::with_node().await;
    let (one, next) = (Fence::default(), Fence::default());
    node.serve_for(&one);
    let claim = node.set("a", 21.0).await;
    one.close();
    let refused = node.command(FAN, "b", &turn(true)).await;
    check(&refused, Refusal::PartEnded);
    assert_eq!(refused.header("retry-after"), Some("1"));
    assert_eq!(refused.json()["claim"]["state"]["is"], "refused");
    // The first command has the key that this one asks with, and is in force. The refusal does not hide that.
    let of_the_first = node.command(SETPOINT, "a", &to(22.0)).await;
    check(&of_the_first, Refusal::PartEnded);
    for answer in [&refused, &of_the_first] {
        let detail = answer.json()["detail"].as_str().unwrap().to_owned();
        let earlier = "An earlier request with the same key may have sent its value all the same.";
        assert!(detail.ends_with(earlier), "{detail}");
    }
    assert_eq!(building.sent(), (1, 0));
    // What it has written is let go through it all the same.
    assert_eq!(node.release(&claim).await.json()["state"]["is"], "over");

    node.serve_for(&next);
    let sent = node.command(FAN, "b", &turn(true)).await;
    assert_eq!(sent.status, 200, "{:?}", sent.json());
    assert_eq!(building.sent(), (2, 1));
}

/// From here on the last step of every change of the claims fails, after which nobody can know whether it is
/// stored.
const FAIL_AT_THE_END: &str = "\
    CREATE TABLE one (x INTEGER PRIMARY KEY); \
    CREATE TABLE two (x REFERENCES one (x) DEFERRABLE INITIALLY DEFERRED); \
    CREATE TRIGGER made AFTER INSERT ON points_claim BEGIN INSERT INTO two VALUES (7); END; \
    CREATE TRIGGER changed AFTER UPDATE ON points_claim BEGIN INSERT INTO two VALUES (7); END";

#[tokio::test(start_paused = true)]
async fn a_disk_that_fails_lets_nothing_be_sent_and_the_same_key_works_afterwards() {
    let (building, mut node) = Building::with_node().await;
    let disk = building.sqlite();
    disk.execute_batch(FAIL_AT_THE_END).unwrap();
    let not_known = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&not_known, Refusal::StorageNotKnown);
    assert_eq!(not_known.header("retry-after"), Some("1"));
    assert_eq!(not_known.json()["claim"]["is_recorded"], false);
    // The second one comes in the pause after the first, and is not even tried.
    let failed = node.command(FAN, "b", &turn(true)).await;
    check(&failed, Refusal::StorageFailed);
    assert_eq!(failed.header("retry-after"), Some("60"));
    // The triggers are another shape too. The table is not named, because the error comes when the change is
    // committed: by then no statement and no row has failed.
    assert_eq!(
        failed.json()["detail"],
        "The ledger cannot store it or look for its key, so nothing was sent."
    );
    assert_eq!(building.sent(), (0, 0));
    disk.execute_batch("DROP TRIGGER made; DROP TRIGGER changed")
        .unwrap();
    sleep(60 * SECOND).await;
    assert_eq!(node.set("a", 21.0).await["outcome"]["is"], "applied");
    let answer = node.command(FAN, "b", &turn(true)).await;
    assert_eq!(answer.status, 200);
    assert_eq!(building.sent(), (2, 0));
}

/// The disk works, and another process writes for longer than a command waits.
#[tokio::test(start_paused = true)]
async fn a_command_that_finds_the_store_busy_is_told_so_and_can_be_asked_for_again_at_once() {
    let (building, mut node) = Building::with_node().await;
    let other = building.sqlite();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let busy = node.command(SETPOINT, "a", &to(21.0)).await;
    check(&busy, Refusal::StorageFailed);
    assert_eq!(busy.header("retry-after"), Some("1"));
    let detail = "The node store was busy with other changes for too long, so nothing was sent.";
    assert_eq!(busy.json()["detail"], detail);
    assert_eq!(building.sent(), (0, 0));
    other.execute_batch("ROLLBACK").unwrap();
    assert_eq!(node.set("a", 21.0).await["outcome"]["is"], "applied");
    assert_eq!(building.sent(), (1, 0));
}

const SAYS_NOTHING: &str =
    "An earlier request with the same key may have sent its value all the same.";

/// The ledger holds so many rows that it could not store, and then it records no more refusals.
#[tokio::test(start_paused = true)]
async fn a_refusal_that_the_ledger_does_not_keep_has_no_claim_and_leaves_the_key_free() {
    let (building, mut node) = Building::with_node().await;
    node.serve_with(crate::limits::Limits::default(), 10_000);
    building.take_file_away(true);
    let mut kept = 0;
    let not_kept = loop {
        let key = format!("key-{kept}");
        let answer = node.command(AIR, &key, &to(21.0)).await;
        if answer.json().get("claim").is_none() {
            break answer;
        }
        kept += 1;
        assert!(kept < 2000, "it keeps them all");
    };
    assert_eq!(not_kept.status, 403);
    let expected = says("point_not_allowed", "no", "same_key");
    assert_eq!(not_kept.problem(), expected);
    let detail = not_kept.json()["detail"].as_str().unwrap().to_owned();
    assert!(detail.ends_with(SAYS_NOTHING), "{detail}");
}

/// What a refused command says when somebody altered the table of the claims.
const ALTERED: &str = "The ledger cannot store it or look for its key, so nothing was sent: the table \
                       points_claim of the node store is not as this version of the node makes it.";

/// The key can still be looked for, and the claim cannot be stored. The second command comes in the pause after the
/// first, and is not even tried.
#[tokio::test(start_paused = true)]
async fn a_command_whose_claim_cannot_be_stored_in_an_altered_table_names_the_table() {
    let (building, mut node) = Building::with_node().await;
    let alters = "ALTER TABLE points_claim RENAME COLUMN reason TO secrets";
    building.sqlite().execute(alters, []).unwrap();
    for (point, key, body) in [(SETPOINT, "a", to(21.0)), (FAN, "b", turn(true))] {
        let refused = node.command(point, key, &body).await;
        check_all_but_the_table(&refused, Refusal::StorageFailed);
        let said = refused.json();
        assert_eq!(said["detail"], ALTERED);
        assert_eq!(said["claim"]["outcome"]["detail"], ALTERED);
        assert_eq!(said["claim"]["is_recorded"], false);
        // What SQLite says of it stays in the node.
        for word in ["secrets", "column", "INSERT"] {
            assert!(!said.to_string().contains(word), "{word} in {said}");
        }
    }
    assert_eq!(building.sent(), (0, 0));
}

/// This very request was carried out, and the node cannot know it.
#[tokio::test(start_paused = true)]
async fn when_the_row_with_the_key_cannot_be_read_only_a_new_key_helps() {
    let (building, mut node) = Building::with_node().await;
    let claim = node.set("a", 21.0).await;
    node.release(&claim).await;
    let damage = "UPDATE points_claim SET unit = 'X'";
    assert_eq!(building.sqlite().execute(damage, []).unwrap(), 1);
    for _ in 0..2 {
        let answer = node.command(SETPOINT, "a", &to(21.0)).await;
        check(&answer, Refusal::EarlierClaimUnreadable);
        let detail = answer.json()["detail"].as_str().unwrap().to_owned();
        assert!(detail.ends_with(SAYS_NOTHING), "{detail}");
    }
    assert_eq!(building.sent(), (1, 1));
    assert_eq!(node.set("b", 22.0).await["outcome"]["is"], "applied");
}

/// The table is not found, or the row is found and cannot be read. This very request was carried out, so a new key
/// would send the value again once the table is put right.
#[tokio::test(start_paused = true)]
async fn a_key_in_an_altered_table_gives_its_claim_again_once_the_table_is_put_right() {
    for (alters, undoes) in [
        ("RENAME TO elsewhere", "elsewhere RENAME TO points_claim"),
        (
            "RENAME COLUMN reason TO secrets",
            "points_claim RENAME COLUMN secrets TO reason",
        ),
    ] {
        let (building, mut node) = Building::with_node().await;
        let claim = node.set("a", 21.0).await;
        node.release(&claim).await;
        let disk = building.sqlite();
        let alters = format!("ALTER TABLE points_claim {alters}");
        disk.execute(&alters, []).unwrap();
        let answer = node.command(SETPOINT, "a", &to(21.0)).await;
        assert_eq!(answer.status, 503, "{alters}");
        assert_eq!(answer.problem(), says("storage_failed", "no", "same_key"));
        assert!(answer.json().get("claim").is_none());
        assert_eq!(answer.json()["detail"], format!("{ALTERED} {SAYS_NOTHING}"));
        for answer in [
            node.api.get(&path_of(&claim)).await,
            node.release(&claim).await,
        ] {
            let (code, said) = (answer.code(), answer.json().to_string());
            assert_eq!((answer.status, &*code), (503, "claims_unavailable"));
            assert!(said.contains("The table points_claim "), "{said}");
            assert!(!said.contains("secrets"), "{said}");
        }
        disk.execute(&format!("ALTER TABLE {undoes}"), []).unwrap();
        sleep(60 * SECOND).await;
        let again = node.set("a", 21.0).await;
        assert_eq!(
            (&again["id"], &again["state"]["is"]),
            (&claim["id"], &json!("over"))
        );
        assert_eq!(building.sent(), (1, 1));
    }
}
