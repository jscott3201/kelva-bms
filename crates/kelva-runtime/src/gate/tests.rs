//! The checks of the gate on a number. Those on the state of a point and its flags are tested with the
//! whole runtime, in `tests/fault_rule`.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::id::PointId;
use kelva_points::point::Scale;
use kelva_points::table::Quality;

use super::*;
use crate::binding::InputBinding;
use crate::tests::made_up_rule::{TEMPERATURE, Table, binding, rule};

/// The input `x` of the made-up rule.
fn input(table: &Table, binding: InputBinding) -> BoundInput {
    let bound = rule().bind([binding], &table.latest).unwrap();
    bound.inputs.into_iter().next().unwrap()
}

/// The number that went through. The engine's own values cannot be compared.
fn number(passed: Result<oce_api::Value, HoldCause>) -> Result<f64, HoldCause> {
    passed.map(|value| value.as_real().unwrap())
}

#[test]
fn only_a_finite_number_inside_the_inputs_range_passes() {
    let input = input(
        &Table::new(),
        InputBinding {
            range: Some(10.0..=40.0),
            ..binding()
        },
    );
    let admit = |x| number(input.admit(&Value::Number(x), Some(TEMPERATURE)));
    for fits in [10.0, 25.0, 40.0] {
        assert_eq!(admit(fits), Ok(fits));
    }
    for outside in [9.999, 40.001, -1e300] {
        assert_eq!(admit(outside), Err(HoldCause::OutOfRange), "{outside}");
    }
    for not_finite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(admit(not_finite), Err(HoldCause::NotFinite), "{not_finite}");
    }
}

#[test]
fn a_value_of_another_kind_or_unit_than_was_bound_does_not_pass() {
    let input = input(&Table::new(), binding());
    let wrong_kind = number(input.admit(&Value::Boolean(true), Some(TEMPERATURE)));
    assert_eq!(wrong_kind, Err(HoldCause::WrongKind));
    let difference = PointUnit {
        scale: Scale::Difference,
        ..TEMPERATURE
    };
    for unit in [None, Some(difference)] {
        let wrong_unit = number(input.admit(&Value::Number(20.0), unit));
        assert_eq!(wrong_unit, Err(HoldCause::WrongUnit));
    }
}

#[test]
fn an_input_with_a_shorter_age_limit_holds_before_its_point_is_stale() {
    let table = Table::new();
    let limit = Duration::from_secs(6);
    let input = input(
        &table,
        InputBinding {
            max_age: Some(limit),
            ..binding()
        },
    );
    table.take(20.0, None);
    table.clock.advance(limit - Duration::from_nanos(1));
    let reading = table.latest.read(input.binding.point);
    assert_eq!(number(input.check(&reading, None)), Ok(20.0));

    table.clock.advance(Duration::from_nanos(1));
    let reading = table.latest.read(input.binding.point);
    assert_eq!(reading.as_ref().unwrap().quality(), Quality::Ok);
    assert_eq!(number(input.check(&reading, None)), Err(HoldCause::TooOld));
}

#[test]
fn a_point_that_the_table_does_not_have_does_not_pass() {
    let table = Table::new();
    let mut input = input(&table, binding());
    input.binding.point = PointId::mint(UNIX_EPOCH, [2; 10]).unwrap();
    let reading = table.latest.read(input.binding.point);
    assert_eq!(
        number(input.check(&reading, None)),
        Err(HoldCause::NoSuchPoint)
    );
    let record = input.record(&reading);
    assert_eq!(
        (record.value, record.quality, record.flags),
        (None, None, None)
    );
}
