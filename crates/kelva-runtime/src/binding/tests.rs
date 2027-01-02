//! What a binding must be for a rule to take it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod units;

use std::time::UNIX_EPOCH;

use kelva_base::digest::Digest;
use kelva_points::point::Unit;

use super::*;
use crate::tests::made_up_rule::{
    TEMPERATURE, Table, binding, difference, in_units, point, reading, rule,
};

/// What `bind` says of these bindings of the made-up rule.
fn refusal(bindings: impl IntoIterator<Item = InputBinding>) -> BindingCause {
    let refused = rule().bind(bindings, &Table::new().latest).unwrap_err();
    assert!(refused.to_string().contains(&refused.input));
    refused.cause
}

#[test]
fn every_input_is_bound_once_to_a_point_that_is_there() {
    assert_eq!(refusal([]), BindingCause::NotBound);
    assert_eq!(refusal([binding(), binding()]), BindingCause::BoundTwice);

    let other_name = InputBinding {
        input: "X".to_owned(),
        ..binding()
    };
    assert_eq!(refusal([binding(), other_name]), BindingCause::NoSuchInput);

    let nowhere = PointId::mint(UNIX_EPOCH, [2; 10]).unwrap();
    let to_nowhere = InputBinding {
        point: nowhere,
        ..binding()
    };
    assert_eq!(refusal([to_nowhere]), BindingCause::NoSuchPoint(nowhere));
}

#[test]
fn a_difference_does_not_fit_an_absolute_temperature_nor_a_number_without_a_unit() {
    let difference = difference(Unit::DegreesCelsius);
    let fahrenheit = reading(Unit::DegreesFahrenheit);
    let wrong = |unit| BindingCause::WrongUnit {
        bound: unit,
        input: unit,
        point: Some(TEMPERATURE),
    };
    for unit in [difference, fahrenheit] {
        let cause = refusal([in_units(unit, unit, binding())]);
        assert_eq!(cause, wrong(Some(unit)));
        let cause = refusal([in_units(TEMPERATURE, unit, binding())]);
        let why = Conversion::between(TEMPERATURE, unit).unwrap_err();
        let expected = BindingCause::Units(NotConvertible::NoConversion(why));
        assert_eq!(cause, expected);
    }
    assert_eq!(refusal([InputBinding::new("x", point())]), wrong(None));
}

#[test]
fn a_point_of_another_kind_is_refused() {
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    let rule = FaultRule::load(bundle).unwrap();
    let to_a_temperature = rule.inputs().map(|input| InputBinding::new(input, point()));
    let refused = rule
        .bind(to_a_temperature, &Table::new().latest)
        .unwrap_err();
    let wrong_kind = BindingCause::WrongKind {
        input: Kind::Boolean,
        point: Kind::Number,
    };
    assert_eq!(refused.cause, wrong_kind);
}

#[test]
fn an_age_limit_can_shorten_the_points_own_and_never_lengthen_it() {
    let table = Table::new();
    let bind = |max_age| {
        let max_age = Some(max_age);
        rule().bind(
            [InputBinding {
                max_age,
                ..binding()
            }],
            &table.latest,
        )
    };
    let stale_after = Duration::from_secs(15);
    for fits in [Duration::from_nanos(1), stale_after] {
        assert!(bind(fits).is_ok(), "{fits:?}");
    }
    for refused in [Duration::ZERO, stale_after + Duration::from_nanos(1)] {
        assert_eq!(bind(refused).unwrap_err().cause, BindingCause::AgeLimit);
    }
}

#[test]
fn a_range_can_narrow_the_points_own_and_never_widen_it() {
    let table = Table::new();
    let bind = |range: RangeInclusive<f64>| {
        let range = Some(range);
        rule().bind([InputBinding { range, ..binding() }], &table.latest)
    };
    for fits in [0.0..=100.0, 10.0..=40.0, 7.0..=7.0] {
        assert!(bind(fits.clone()).is_ok(), "{fits:?}");
    }
    for refused in [
        -0.1..=50.0,
        50.0..=100.1,
        40.0..=10.0,
        f64::NAN..=50.0,
        0.0..=f64::NAN,
        f64::NEG_INFINITY..=f64::INFINITY,
    ] {
        let cause = bind(refused.clone()).unwrap_err().cause;
        assert_eq!(cause, BindingCause::Range, "{refused:?}");
    }
}

#[test]
fn a_device_fault_passes_only_with_a_reason() {
    for blank in ["", "  ", "\n", "\u{202e}", "-"] {
        let device_fault = DeviceFault::Pass {
            reason: FieldText::new(blank),
            approved_by: Author::NodeFile(Digest::of(b"a node file")),
        };
        let cause = refusal([InputBinding {
            device_fault,
            ..binding()
        }]);
        assert_eq!(cause, BindingCause::NoReason, "{blank:?}");
    }
}

#[test]
fn a_bound_rule_gives_its_bindings_in_the_order_of_the_program() {
    let bound = Table::new().bound();
    assert_eq!(bound.inputs().collect::<Vec<_>>(), [&binding()]);
}
