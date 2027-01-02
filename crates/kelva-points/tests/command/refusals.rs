//! What is refused before anything is sent.

use std::time::{Duration, UNIX_EPOCH};

use bacnet_types::enums::{ErrorClass, ErrorCode, PropertyIdentifier};
use bacnet_types::primitives::PropertyValue;
use kelva_bench_device::{Instead, Point as Simulated};
use kelva_points::command::{
    Answer, AskedEnd, Claim, ClaimState, CommandSettings, Level, LevelTable, Outcome, RequestKey,
    Sent, WriteRequest,
};
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::sample::Value;
use kelva_points::text::FieldText;

use crate::support::{
    CELSIUS, FAN, MINUTE, SECOND, SETPOINT, Site, boot, id, lasting, set, setpoint, settings, turn,
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The code and the text of a refusal, for which nothing was sent.
fn refusal(answer: &Answer) -> (&'static str, &str) {
    let Outcome::Refused(why) = &answer.outcome else {
        panic!("{answer:?}");
    };
    assert_eq!(answer.sent, Sent::No);
    (why.rule.code(), &why.text)
}

/// The row of a refusal says the same, and that nothing was sent.
async fn check_row(site: &Site, node: &crate::support::Node, answer: &Answer) -> Claim {
    let claim = answer.claim.clone().unwrap();
    assert!(claim.is_recorded);
    assert_eq!(claim.state, ClaimState::Refused);
    assert_eq!(claim.write.sent, Sent::No);
    let id = claim.id.to_string();
    let last = site.rows().pop().unwrap();
    assert_eq!(last, [&id, "refused", "refused", ""].map(str::to_owned));
    // What is no number is not equal to itself.
    let found = site.look_up(node, claim.id).await;
    assert_eq!(format!("{found:?}"), format!("{claim:?}"));
    claim
}

#[tokio::test(start_paused = true)]
async fn each_rule_refuses_by_its_own_code_with_a_row_and_without_a_request_that_writes() {
    let (site, node) = Site::with_node().await;
    let with = |change: &dyn Fn(&mut WriteRequest)| {
        let mut request = set("key", 21.0);
        change(&mut request);
        request
    };
    let difference = PointUnit {
        unit: Unit::DegreesCelsius,
        scale: Scale::Difference,
    };
    let fahrenheit = PointUnit {
        unit: Unit::DegreesFahrenheit,
        scale: Scale::Absolute,
    };
    let long = "r".repeat(300);
    let cases = [
        (with(&|ask| ask.point = id(3)), "point_not_allowed"),
        (with(&|ask| ask.point = id(9)), "point_not_allowed"),
        (
            with(&|ask| ask.level = Level::Emergency),
            "level_not_offered",
        ),
        (with(&|ask| ask.level = Level::Agent), "level_not_offered"),
        (
            with(&|ask| ask.level = Level::Schedule),
            "level_not_offered",
        ),
        (with(&|ask| ask.value = Value::Boolean(true)), "wrong_kind"),
        (with(&|ask| ask.value = Value::Multistate(21)), "wrong_kind"),
        (
            with(&|ask| ask.value = Value::Number(f64::NAN)),
            "not_finite",
        ),
        (
            with(&|ask| ask.value = Value::Number(f64::NEG_INFINITY)),
            "not_finite",
        ),
        (with(&|ask| ask.unit = None), "wrong_unit"),
        (with(&|ask| ask.unit = Some(difference)), "wrong_unit"),
        // 21 is in the point's range. It would be a warm room in the one unit, and ice in the other.
        (with(&|ask| ask.unit = Some(fahrenheit)), "wrong_unit"),
        (
            with(&|ask| ask.value = Value::Number(30.01)),
            "out_of_range",
        ),
        (
            with(&|ask| ask.value = Value::Number(-21.0)),
            "out_of_range",
        ),
        (
            with(&|ask| ask.end = AskedEnd::After(Duration::ZERO)),
            "end_not_after_now",
        ),
        (
            with(&|ask| ask.end = AskedEnd::At(UNIX_EPOCH)),
            "end_not_after_now",
        ),
        (
            with(&|ask| ask.end = AskedEnd::After(8 * DAY)),
            "end_too_far",
        ),
        (
            with(&|ask| ask.end = AskedEnd::At(UNIX_EPOCH + 100_000 * DAY)),
            "end_too_far",
        ),
        (with(&|ask| ask.reason = FieldText::new(" ")), "no_reason"),
        (
            with(&|ask| ask.reason = FieldText::new(&long)),
            "reason_too_long",
        ),
        (
            with(&|ask| ask.reason = FieldText::new("\u{200D}")),
            "no_reason",
        ),
        (
            with(&|ask| ask.reason = FieldText::new("too\ncold")),
            "reason_not_plain",
        ),
        (
            with(&|ask| ask.reason = FieldText::new("too\0cold")),
            "reason_not_plain",
        ),
    ];
    for (number, (mut request, code)) in cases.into_iter().enumerate() {
        request.key = set(&format!("key-{number}"), 0.0).key;
        let answer = site.write(&node, request.clone()).await;
        assert_eq!(refusal(&answer).0, code);
        let claim = check_row(&site, &node, &answer).await;
        assert_eq!(claim.hold, None);
        // The same request again has the same answer, and makes no other row.
        assert_eq!(site.write(&node, request).await.claim.unwrap().id, claim.id);
        assert_eq!(site.rows().len(), number + 1);
    }
    assert_eq!(site.sent(), (0, 0));
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.slots(SETPOINT).await, []);
}

/// The device has the states 1 to 4 and would take each of them. So nothing but the range of the point refuses the two
/// beside it.
#[tokio::test(start_paused = true)]
async fn a_state_outside_the_range_of_the_point_is_refused_and_not_moved_into_it() {
    let site = Site::new().await;
    let selector = site.device.add_mode_selector(1).await.unwrap();
    let mode = Point {
        accepts: Accepts::Multistate { range: Some(2..=3) },
        ..setpoint()
    };
    let settings = CommandSettings {
        allowed: vec![mode],
        ..settings(boot("first", false))
    };
    let node = site.start_node_for(settings, &[selector]).await.unwrap();
    let choose = |state| WriteRequest {
        value: Value::Multistate(state),
        unit: None,
        ..set(&format!("key-{state}"), 0.0)
    };
    for state in [1, 4] {
        let answer = site.write(&node, choose(state)).await;
        let text = format!("{state} is not between 2 and 3");
        assert_eq!(refusal(&answer), ("out_of_range", text.as_str()));
        let claim = check_row(&site, &node, &answer).await;
        assert_eq!((claim.value, claim.hold), (Value::Multistate(state), None));
    }
    assert_eq!(site.rows().len(), 2);
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.sent(), (0, 0));

    // The first and the last state of the range are taken as they are.
    for (number, state) in (1..).zip([2, 3]) {
        let answer = site.write(&node, choose(state)).await;
        assert_eq!(answer.outcome, Outcome::Applied, "{state}");
        let slots = site.device.priority_array(selector).await.unwrap();
        assert_eq!(slots[7], PropertyValue::Unsigned(state));
        assert_eq!(site.sent(), (number, 0));
    }
}

#[tokio::test(start_paused = true)]
async fn until_a_person_has_confirmed_the_level_table_nothing_is_written() {
    let site = Site::new().await;
    let unconfirmed = CommandSettings {
        table: LevelTable::shipped(),
        ..settings(boot("first", true))
    };
    let node = site.start_node_with(unconfirmed).await.unwrap();
    let answer = site.write(&node, set("a", 21.0)).await;
    let text = "nobody has confirmed the level table for this site";
    assert_eq!(refusal(&answer), ("level_table_not_confirmed", text));
    check_row(&site, &node, &answer).await;
    assert_eq!(site.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn what_the_device_cannot_take_is_refused_before_it_is_sent() {
    let site = Site::new().await;
    let number = |number: u8, last: f64| Point {
        id: id(number),
        accepts: Accepts::Number {
            unit: Some(CELSIUS),
            unit_is_stated: false,
            range: Some(10.0..=last),
        },
        ..setpoint()
    };
    let settings = CommandSettings {
        allowed: vec![number(1, 90.0), number(2, f64::MAX), number(3, 90.0)],
        ..settings(boot("first", false))
    };
    let points = [Simulated::SupplyAirTemperature, SETPOINT, FAN];
    let node = site.start_node_on(settings, &points).await.unwrap();
    for (number, value, code) in [
        // An input has no slots.
        (1, 21.0, "not_commandable"),
        // It is finite here and infinite on the device.
        (2, 1e300, "value_not_held"),
        // A state is not given as a number.
        (3, 11.0, "value_not_held"),
    ] {
        let request = WriteRequest {
            point: id(number),
            ..set(&format!("key-{number}"), value)
        };
        let answer = site.write(&node, request).await;
        assert_eq!(refusal(&answer).0, code);
        check_row(&site, &node, &answer).await;
    }
    assert_eq!(site.sent(), (0, 0));
}

/// A reading may come with a further code of the unit, such as 29 for relative humidity, and a write goes out with the plain
/// one. So the device that names another is asked to take nothing (AIO-535).
#[tokio::test(start_paused = true)]
async fn a_write_lands_only_on_a_device_that_names_the_unit_by_its_plain_code() {
    for (name, scale, plain, others) in [
        ("PERCENT", Scale::Absolute, 98, [29, 95]),
        ("DEG_C", Scale::Difference, 62, [121, 64]),
        ("DEG_F", Scale::Difference, 64, [120, 62]),
        ("K", Scale::Difference, 63, [121, 62]),
        ("FT3-PER-MIN", Scale::Absolute, 84, [85, 87]),
        ("M3-PER-SEC", Scale::Absolute, 85, [84, 87]),
    ] {
        let unit = Unit::from_code(name).unwrap();
        let unit = Some(PointUnit { unit, scale });
        let range = Some(10.0..=30.0);
        let point = Point {
            accepts: Accepts::Number {
                unit,
                unit_is_stated: false,
                range,
            },
            ..setpoint()
        };
        let site = Site::new().await;
        let settings = CommandSettings {
            allowed: vec![point],
            ..settings(boot("first", false))
        };
        let node = site.start_node_on(settings, &[SETPOINT]).await.unwrap();
        let write_while_it_says = async |code| {
            let says = Instead::Value(PropertyValue::Enumerated(code));
            let (object, units) = (SETPOINT.object(), PropertyIdentifier::UNITS);
            site.device.answer_with(object, units, says);
            let request = WriteRequest {
                unit,
                ..set(&format!("key-{code}"), 21.0)
            };
            site.write(&node, request).await
        };
        for code in others {
            let answer = write_while_it_says(code).await;
            assert_eq!(
                refusal(&answer).0,
                "device_unit_differs",
                "{code} at {name}"
            );
            let claim = check_row(&site, &node, &answer).await;
            assert_eq!(claim.unit, unit);
        }
        // Nor does anything of them come later.
        site.pass(MINUTE).await;
        assert_eq!(node.commands.open_claims(), []);
        assert_eq!(site.slots(SETPOINT).await, []);
        assert_eq!(site.sent(), (0, 0));

        let answer = write_while_it_says(plain).await;
        assert_eq!(answer.outcome, Outcome::Applied, "{plain} at {name}");
        let held = vec![(8, PropertyValue::Real(21.0))];
        assert_eq!(site.slots(SETPOINT).await, held);
        assert_eq!(site.sent(), (1, 0));
    }
}

/// The setpoint in this unit, and a request for it.
fn setpoint_in(unit: &str, unit_is_stated: bool) -> (Point, WriteRequest) {
    let unit = Some(PointUnit {
        unit: Unit::from_code(unit).unwrap(),
        scale: Scale::Absolute,
    });
    let point = Point {
        accepts: Accepts::Number {
            unit,
            unit_is_stated,
            range: Some(10.0..=30.0),
        },
        ..setpoint()
    };
    (
        point,
        WriteRequest {
            unit,
            ..set("key", 21.0)
        },
    )
}

/// A person states in which unit the device gives a value. Nobody states what it would make of one that it is given, so a
/// write needs the unit from the device itself (AIO-633).
#[tokio::test(start_paused = true)]
async fn a_stated_unit_is_good_for_no_write_until_the_device_names_the_unit_itself() {
    let site = Site::new().await;
    let (point, request) = setpoint_in("DEG_C", true);
    let settings = CommandSettings {
        allowed: vec![point],
        ..settings(boot("first", false))
    };
    let node = site.start_node_on(settings, &[SETPOINT]).await.unwrap();
    let write_while_it_says = async |key: &str, instead| {
        let (object, units) = (SETPOINT.object(), PropertyIdentifier::UNITS);
        site.device.answer_with(object, units, instead);
        let request = WriteRequest {
            key: RequestKey::new(key).unwrap(),
            ..request.clone()
        };
        site.write(&node, request).await
    };
    let unit = |code| Instead::Value(PropertyValue::Enumerated(code));
    let no_such_property = Instead::Error(ErrorClass::PROPERTY, ErrorCode::UNKNOWN_PROPERTY);
    for (key, instead) in [
        ("no-units", unit(95)),
        ("no-such-property", no_such_property),
        ("left-out", Instead::Nothing),
        ("another-unit", unit(64)),
    ] {
        let answer = write_while_it_says(key, instead).await;
        assert_eq!(refusal(&answer).0, "device_unit_differs", "{key}");
        check_row(&site, &node, &answer).await;
    }
    // Nor does anything of them come later.
    site.pass(MINUTE).await;
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.sent(), (0, 0));

    let answer = write_while_it_says("its-unit", unit(62)).await;
    assert_eq!(answer.outcome, Outcome::Applied);
    let held = vec![(8, PropertyValue::Real(21.0))];
    assert_eq!(site.slots(SETPOINT).await, held);
    assert_eq!(site.sent(), (1, 0));
}

/// A number without a unit fits a device that says "no-units", so nothing behind this check would stop it.
#[tokio::test(start_paused = true)]
async fn a_write_without_a_unit_is_refused_at_a_point_whose_unit_is_stated() {
    let site = Site::new().await;
    let (point, request) = setpoint_in("DEG_C", true);
    let settings = CommandSettings {
        allowed: vec![point],
        ..settings(boot("first", false))
    };
    let node = site.start_node_on(settings, &[SETPOINT]).await.unwrap();
    let no_units = Instead::Value(PropertyValue::Enumerated(95));
    let object = SETPOINT.object();
    site.device
        .answer_with(object, PropertyIdentifier::UNITS, no_units);
    let request = WriteRequest {
        unit: None,
        ..request
    };
    let answer = site.write(&node, request).await;
    assert_eq!(refusal(&answer).0, "wrong_unit");
    check_row(&site, &node, &answer).await;
    site.pass(MINUTE).await;
    assert_eq!(node.commands.open_claims(), []);
    assert_eq!(site.slots(SETPOINT).await, []);
    assert_eq!(site.sent(), (0, 0));
}

/// There "no-units" is the unit, and the device has named it.
#[tokio::test(start_paused = true)]
async fn a_point_without_a_dimension_takes_a_write_on_a_device_that_says_no_units_stated_or_not() {
    for is_stated in [false, true] {
        let site = Site::new().await;
        let (point, request) = setpoint_in("UNITLESS", is_stated);
        let settings = CommandSettings {
            allowed: vec![point],
            ..settings(boot("first", false))
        };
        let node = site.start_node_on(settings, &[SETPOINT]).await.unwrap();
        let no_units = Instead::Value(PropertyValue::Enumerated(95));
        let object = SETPOINT.object();
        site.device
            .answer_with(object, PropertyIdentifier::UNITS, no_units);
        let answer = site.write(&node, request).await;
        assert_eq!(answer.outcome, Outcome::Applied, "{is_stated}");
        assert_eq!(site.sent(), (1, 0));
    }
}

#[tokio::test(start_paused = true)]
async fn a_device_that_does_not_answer_gets_no_write_then_or_later() {
    let (site, node) = Site::with_node().await;
    site.device.stop_answering();
    // It is not known yet that it is silent.
    let answer = site.write(&node, set("a", 21.0)).await;
    assert_eq!(refusal(&answer).0, "device_unreachable");
    check_row(&site, &node, &answer).await;
    site.pass(MINUTE).await;
    let answer = site.write(&node, set("b", 21.0)).await;
    assert_eq!(refusal(&answer).0, "device_unreachable");
    site.device.resume_answering();
    site.pass(5 * MINUTE).await;
    assert_eq!(site.sent(), (0, 0));
    assert_eq!(site.slots(SETPOINT).await, []);
}

#[tokio::test(start_paused = true)]
async fn a_write_whose_end_comes_before_it_could_be_sent_is_not_sent() {
    let (site, node) = Site::with_node().await;
    site.device.answer_after(SECOND);
    // The read of the slot takes longer than the write was to last.
    let answer = site.write(&node, lasting(SECOND / 2, set("a", 21.0))).await;
    assert_eq!(refusal(&answer).0, "too_late");
    check_row(&site, &node, &answer).await;
    assert_eq!(site.sent(), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn more_requests_than_can_wait_are_refused_and_those_that_wait_are_all_done() {
    let (site, node) = Site::with_node().await;
    site.device.answer_after(SECOND / 4);
    let first = tokio::spawn(node.commands.write(set("first", 20.0)));
    site.pass(SECOND / 4).await;
    let waiting: Vec<_> = (0..64)
        .map(|number| {
            let on = number % 2 == 0;
            tokio::spawn(node.commands.write(turn(&format!("key-{number}"), on)))
        })
        .collect();
    tokio::task::yield_now().await;
    let answer = site.write(&node, set("last", 22.0)).await;
    let text = "too many requests wait already";
    assert_eq!(refusal(&answer), ("too_many_waiting", text));
    assert_eq!(answer.claim, None);
    site.device.answer_truly();
    let first = site.finish(first).await.unwrap();
    assert_eq!(first.outcome, Outcome::Applied);
    for answer in waiting {
        let answer = site.finish(answer).await.unwrap();
        assert_eq!(answer.outcome, Outcome::Applied);
    }
    let last = (8, PropertyValue::Enumerated(0));
    assert_eq!(site.slots(FAN).await, [last]);
    assert_eq!(site.rows().len(), 65);
}
