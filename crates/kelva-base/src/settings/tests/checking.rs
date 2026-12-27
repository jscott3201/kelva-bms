//! Which values a setting takes, and what is said of those that it does not.

use proptest::prelude::*;

use super::*;

const fn ms(ms: u64) -> Value<'static> {
    Value::Duration(Duration::from_millis(ms))
}

const COUNT_KEY: &str = "supervision.service.restart_count";
const CEILING: &str = "supervision.service.back_off_ceiling";
const STALL_LIMIT: &str = "supervision.service.stall_limit";

/// The bounds of every figure, in milliseconds but for the first, and of every part that has its own. They are from
/// `supervision-recovery.md`, "Settings", and `settings-and-rights.md`, "Tunables compiled in today".
const BOUNDS: [(&str, Option<&str>, u64, u64); 8] = [
    (COUNT_KEY, None, 1, 20),
    (
        "supervision.service.restart_window",
        None,
        60_000,
        7_200_000,
    ),
    ("supervision.service.back_off_first", None, 100, 30_000),
    (CEILING, None, 1_000, 900_000),
    (CEILING, Some("api"), 1_000, 60_000),
    (STALL_LIMIT, None, 10_000, 600_000),
    (STALL_LIMIT, Some("event_recorder"), 18_000, 600_000),
    ("runtime.warming_limit", None, 60_000, 3_600_000),
];

/// A value of this setting, one step for each one.
fn value_of(key: &str, steps: u64) -> Value<'static> {
    if key == COUNT_KEY {
        Value::Count(steps)
    } else {
        ms(steps)
    }
}

/// Where the bounds of a row hold: for its part, or everywhere else.
fn places(declared: &Declaration, part: Option<&'static str>) -> Vec<Place<'static>> {
    match part {
        Some(part) => vec![Place::Part(part)],
        // No part of a setting that has narrower ones is called so.
        None if declared.scopes == [Scope::Node, Scope::Part] => {
            vec![Place::Node, Place::Part("loader"), Place::Part("")]
        }
        None => vec![Place::Deployment],
    }
}

/// Holds one value against one row.
fn judge(row: (&str, Option<&'static str>, u64, u64), steps: u64) {
    let (key, part, lowest, highest) = row;
    let declared = by_key(key).unwrap();
    let value = value_of(key, steps);
    let refused = Refused::OutOfBounds {
        setting: declared,
        part,
        lowest: value_of(key, lowest),
        highest: value_of(key, highest),
    };
    for place in places(declared, part) {
        let is_inside = lowest <= steps && steps <= highest;
        let expected = if is_inside { Ok(value) } else { Err(refused) };
        assert_eq!(
            declared.check(place, value),
            expected,
            "{key} {place:?} {steps}"
        );
    }
}

#[test]
fn a_value_at_a_bound_is_taken_and_one_step_outside_it_is_refused_with_both_bounds() {
    for row in BOUNDS {
        let (_, _, lowest, highest) = row;
        for steps in [0, lowest - 1, lowest, lowest + 1] {
            judge(row, steps);
        }
        for steps in [highest - 1, highest, highest + 1, u64::MAX] {
            judge(row, steps);
        }
    }
    // A setting or a part that is declared tomorrow needs its row above.
    let rows = ALL.iter().map(|it| match it.value {
        ValueType::Duration(it) => 1 + it.narrower.len(),
        ValueType::Count(it) => 1 + it.narrower.len(),
        ValueType::Text(_) => 0,
    });
    assert_eq!(rows.sum::<usize>(), BOUNDS.len());
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// What comes back is what went in, and never the nearest value that may stand there.
    #[test]
    fn a_value_inside_of_the_bounds_comes_back_as_it_is_and_no_other_is_taken(
        row in proptest::sample::select(&BOUNDS[..]),
        is_at_the_lowest in any::<bool>(),
        near in 0_u64..2_000,
        anywhere in 0_u64..8_000_000,
    ) {
        let bound = if is_at_the_lowest { row.2 } else { row.3 };
        judge(row, (bound + near).saturating_sub(1_000));
        judge(row, anywhere);
        judge(row, anywhere % (row.3 + 2));
    }
}

/// A count is read as 32 bits. One that has more is not cut to its last ones, which could be a value inside of the bounds.
#[test]
fn a_count_that_no_reader_could_hold_is_out_of_bounds() {
    for count in [u64::from(u32::MAX) + 4, (1 << 32) + 3, u64::MAX] {
        judge(BOUNDS[0], count);
    }
}

#[test]
fn a_value_of_another_type_or_with_a_fraction_of_a_millisecond_is_of_the_wrong_type() {
    let thirty = Duration::from_secs(30);
    let fractions = [1, 500_000, 999_999].map(|nanos| thirty + Duration::from_nanos(nanos));
    for (setting, others) in [
        (&DOORS, vec![Value::Duration(thirty), Value::Text("5")]),
        (
            by_key(STALL_LIMIT).unwrap(),
            vec![Value::Count(30), Value::Text("30")],
        ),
        (
            by_key(STALL_LIMIT).unwrap(),
            fractions.map(Value::Duration).to_vec(),
        ),
        (
            by_key(STALL_LIMIT).unwrap(),
            vec![Value::Duration(Duration::MAX)],
        ),
    ] {
        for value in others {
            let refused = setting.check(Place::Node, value);
            assert_eq!(refused, Err(Refused::WrongType(setting)), "{value:?}");
        }
    }
    let zone = SITE_TIME_ZONE.declaration();
    for value in [Value::Count(1), Value::Duration(thirty)] {
        assert_eq!(
            zone.check(Place::Site, value),
            Err(Refused::WrongType(zone))
        );
    }
}

#[test]
fn a_zone_has_64_characters_at_most_and_only_such_as_a_zone_name_has() {
    let zone = SITE_TIME_ZONE.declaration();
    let (longest, too_long) = ("A".repeat(64), "A".repeat(65));
    // That nobody knows a zone is found by whoever looks it up.
    for name in [
        &longest,
        "Etc/GMT+12",
        "America/Port-au-Prince",
        "US/East_ern.1",
        "Nowhere",
    ] {
        let value = Value::Text(name);
        assert_eq!(zone.check(Place::Site, value), Ok(value), "{name}");
    }
    let none_of_a_name = [
        "Etc/UTC\n",
        "Etc UTC",
        "Z\u{fc}rich",
        "Etc\\UTC",
        "\u{202e}UTC",
        "a,b",
    ];
    for name in none_of_a_name.into_iter().chain([&*too_long]) {
        let refused = zone.check(Place::Site, Value::Text(name));
        assert_eq!(refused, Err(Refused::WrongType(zone)), "{name:?}");
    }
}

#[test]
fn a_setting_is_taken_only_at_a_place_of_its_scopes() {
    let of_the_box = [Place::Node, Place::Part("api")].as_slice();
    for declared in ALL {
        let allowed = match declared.key {
            "runtime.warming_limit" => &[Place::Deployment],
            "site.time_zone" => &[Place::Site],
            _ => of_the_box,
        };
        let value = shipped(declared);
        for place in [
            Place::Node,
            Place::Part("api"),
            Place::Site,
            Place::Deployment,
        ] {
            let refused = Err(Refused::ScopeNotAllowed(declared));
            let expected = if allowed.contains(&place) {
                Ok(value)
            } else {
                refused
            };
            assert_eq!(
                declared.check(place, value),
                expected,
                "{} {place:?}",
                declared.key
            );
        }
    }
}

/// No setting has a fixed floor yet, so these are made up.
#[test]
fn a_value_past_the_fixed_floor_is_refused_for_everybody_and_with_a_reason_of_its_own() {
    const fn with(fixed_floor: FixedFloor<Count>) -> Declaration {
        let narrower = &[TIGHTER];
        let figure = Figure {
            fixed_floor: Some(fixed_floor),
            narrower,
            ..COUNT
        };
        Declaration {
            value: ValueType::Count(figure),
            unit: Some("DEG_C"),
            ..DOORS
        }
    }
    const NEVER_BELOW_2: Declaration = with(FixedFloor::Lowest(2));
    const NEVER_ABOVE_11: Declaration = with(FixedFloor::Highest(11));
    let codes = |setting: &'static Declaration, place| {
        let code = |count| {
            setting
                .check(place, Value::Count(count))
                .map_err(|it| it.code())
        };
        [1, 2, 3, 9, 10, 11, 12].map(|count| code(count).err().unwrap_or("taken"))
    };
    let (floor, bounds) = ("setting_fixed_floor", "setting_out_of_bounds");
    for (place, at_a_bound) in [(Place::Node, "taken"), (Place::Part("loader"), bounds)] {
        let below = [
            floor, bounds, at_a_bound, at_a_bound, bounds, bounds, bounds,
        ];
        assert_eq!(codes(&NEVER_BELOW_2, place), below);
        let above = [
            bounds, bounds, at_a_bound, at_a_bound, bounds, bounds, floor,
        ];
        assert_eq!(codes(&NEVER_ABOVE_11, place), above);
    }
    let says = |setting: &'static Declaration, count| {
        let refused = setting.check(Place::Part("loader"), Value::Count(count));
        refused.unwrap_err().to_string()
    };
    assert_eq!(
        says(&NEVER_BELOW_2, 1),
        "example.doors can never be below 2 DEG_C, and nobody can change that"
    );
    assert_eq!(
        says(&NEVER_ABOVE_11, 12),
        "example.doors can never be above 11 DEG_C, and nobody can change that"
    );
    assert_eq!(
        says(&NEVER_ABOVE_11, 9),
        "example.doors has to be from 4 DEG_C to 7 DEG_C for the part loader"
    );
}

#[test]
fn a_refusal_names_the_setting_and_what_it_takes_and_never_the_value() {
    let refused = |key: &str, place, value| by_key(key).and_then(|it| it.check(place, value));
    let (node, site) = (Place::Node, Place::Site);
    let zone = Value::Text("\u{1b}[2J");
    for (result, code, says) in [
        (
            refused("nobody.knows.\u{1b}[2J", node, zone),
            "setting_unknown",
            "there is no setting with this key",
        ),
        (
            refused("site.time_zone", site, zone),
            "setting_wrong_type",
            "site.time_zone is a text of at most 64 characters: the letters a to z, large and small, \
             digits and + - . _ /",
        ),
        (
            refused("runtime.warming_limit", Place::Deployment, zone),
            "setting_wrong_type",
            "runtime.warming_limit is a duration in whole milliseconds",
        ),
        (
            refused(COUNT_KEY, node, zone),
            "setting_wrong_type",
            "supervision.service.restart_count is a whole number",
        ),
        (
            refused(COUNT_KEY, site, Value::Count(3)),
            "setting_scope_not_allowed",
            "supervision.service.restart_count can only be set for the node or a part of the node",
        ),
        (
            refused("site.time_zone", Place::Deployment, zone),
            "setting_scope_not_allowed",
            "site.time_zone can only be set for the site",
        ),
        (
            refused("runtime.warming_limit", node, ms(60_000)),
            "setting_scope_not_allowed",
            "runtime.warming_limit can only be set for a deployment",
        ),
        (
            refused("supervision.service.back_off_first", node, ms(30_001)),
            "setting_out_of_bounds",
            "supervision.service.back_off_first has to be from 100 ms to 30 s",
        ),
        (
            refused(COUNT_KEY, Place::Part("api"), Value::Count(21)),
            "setting_out_of_bounds",
            "supervision.service.restart_count has to be from 1 to 20",
        ),
        (
            refused(STALL_LIMIT, Place::Part("event_recorder"), ms(17_999)),
            "setting_out_of_bounds",
            "supervision.service.stall_limit has to be from 18 s to 600 s for the part event_recorder",
        ),
    ] {
        let refused = result.unwrap_err();
        assert_eq!((refused.code(), &*refused.to_string()), (code, says));
    }
}

/// A duration has whole seconds or milliseconds, and nothing of a text can change the line that it stands in.
#[test]
fn a_value_is_shown_with_its_unit_and_a_text_with_its_marks_spelled_out() {
    let shown = [
        ms(0),
        ms(90_000),
        ms(1_500),
        Value::Count(20),
        Value::Text("a\n\u{202e}b"),
    ];
    let shown = shown.map(|it| it.to_string());
    assert_eq!(shown, ["0 s", "90 s", "1500 ms", "20", r#""a\n\u{202e}b""#]);
}
