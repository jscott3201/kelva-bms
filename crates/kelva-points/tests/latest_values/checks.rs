//! What the intake refuses, and that nothing refused reaches a reader as a value.

use kelva_points::point::{Accepts, Kind};
use kelva_points::sample::{BadCause, Observation, Value};
use kelva_points::table::{PointState, Quality};
use kelva_points::text::FieldText;
use proptest::prelude::*;

use crate::support::{TEMPERATURE, Table, point};

const SUPPLY_AIR: Accepts = Accepts::Number {
    unit: None,
    unit_is_stated: false,
    range: Some(-40.0..=80.0),
};

/// Takes `refused` into a point that had the value `good`, and says why the point is bad.
fn cause(accepts: Accepts, good: &Value, refused: Result<Value, FieldText>) -> BadCause {
    let table = Table::new([point(1, accepts)]);
    table.take_value(good.clone());
    assert_eq!(table.quality(), Quality::Ok);
    table.take(Observation {
        value: refused,
        ..table.number(0.0)
    });
    // The refused value is nowhere in the state: what stands beside the cause is the good one.
    match table.read().state() {
        PointState::Bad { cause, last } => {
            assert_eq!(last.unwrap().value, good);
            cause.clone()
        }
        state => panic!("{state:?}"),
    }
}

#[test]
fn a_number_that_is_not_finite_is_bad() {
    for value in [
        f64::NAN,
        -f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX * 2.0,
    ] {
        // With and without a declared range.
        for accepts in [SUPPLY_AIR, TEMPERATURE] {
            let cause = cause(accepts, &Value::Number(13.0), Ok(Value::Number(value)));
            assert_eq!(cause, BadCause::NotFinite, "{value}");
        }
    }
}

#[test]
fn the_first_number_past_either_end_of_the_range_is_bad_and_the_ends_are_ok() {
    let table = Table::new([point(1, SUPPLY_AIR)]);
    for (value, quality) in [
        (-40.0, Quality::Ok),
        (80.0, Quality::Ok),
        ((-40.0_f64).next_down(), Quality::Bad),
        (80.0_f64.next_up(), Quality::Bad),
        (f64::MAX, Quality::Bad),
        (f64::MIN, Quality::Bad),
    ] {
        table.take_number(value);
        assert_eq!(table.quality(), quality, "{value}");
    }
    let cause = cause(SUPPLY_AIR, &Value::Number(13.0), Ok(Value::Number(6.5e12)));
    assert_eq!(cause, BadCause::OutOfRange);
}

#[test]
fn a_state_the_point_does_not_have_is_bad() {
    let modes = Accepts::Multistate { range: Some(1..=4) };
    for state in [0, 5, u64::from(u32::MAX) + 2, u64::MAX] {
        let cause = cause(
            modes.clone(),
            &Value::Multistate(1),
            Ok(Value::Multistate(state)),
        );
        assert_eq!(cause, BadCause::OutOfRange, "{state}");
    }
    let table = Table::new([point(1, modes)]);
    for state in 1..=4 {
        table.take_value(Value::Multistate(state));
        assert_eq!(table.quality(), Quality::Ok, "{state}");
    }
}

#[test]
fn a_value_of_any_other_kind_is_bad_even_when_it_could_be_converted() {
    let kinds = [
        (TEMPERATURE, Value::Number(1.0)),
        (Accepts::Boolean, Value::Boolean(true)),
        (Accepts::Multistate { range: None }, Value::Multistate(1)),
        (Accepts::Text, Value::Text(FieldText::new("1"))),
    ];
    for (accepts, good) in &kinds {
        for (_, value) in &kinds {
            if value.kind() == good.kind() {
                let table = Table::new([point(1, accepts.clone())]);
                table.take_value(value.clone());
                assert_eq!(table.quality(), Quality::Ok, "{value:?}");
                assert_eq!(table.read().point().kind(), value.kind());
                continue;
            }
            let cause = cause(accepts.clone(), good, Ok(value.clone()));
            let found: Kind = value.kind();
            assert_eq!(
                cause,
                BadCause::WrongKind { found },
                "{accepts:?}, {value:?}"
            );
        }
    }
}

#[test]
fn a_text_past_the_limit_is_bad_and_not_shortened_into_another_text() {
    let good = Value::Text(FieldText::new("Occupied"));
    let longest = FieldText::new(&"x".repeat(FieldText::MAX_LEN));
    let table = Table::new([point(1, Accepts::Text)]);
    table.take_value(Value::Text(longest.clone()));
    assert_eq!(
        table.read().state(),
        PointState::Ok {
            value: &Value::Text(longest),
            age: std::time::Duration::ZERO,
        }
    );

    let longer = FieldText::new(&"x".repeat(FieldText::MAX_LEN + 1));
    let cause = cause(Accepts::Text, &good, Ok(Value::Text(longer)));
    assert_eq!(cause, BadCause::TextTooLong);
}

#[test]
fn an_answer_without_a_value_is_bad_with_the_cleaned_words_of_the_driver() {
    let hostile = format!("unknown-property\u{1b}[2J\r\n{}", "A".repeat(10_000));
    let cause = cause(
        TEMPERATURE,
        &Value::Number(13.0),
        Err(FieldText::new(&hostile)),
    );
    let BadCause::Unreadable(words) = cause else {
        panic!("{cause:?}");
    };
    assert!(
        words
            .as_str()
            .starts_with("unknown-property\u{FFFD}[2J\u{FFFD}\u{FFFD}AAA")
    );
    assert!(words.as_str().len() <= FieldText::MAX_LEN);
    assert!(words.is_cut());
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Every bit pattern a device can send as a number, against every declared range.
    #[test]
    fn a_number_reaches_a_reader_exactly_when_it_is_finite_and_in_range(
        bits in any::<u64>(),
        near in -200.0..200.0,
        use_near in any::<bool>(),
        (low, high) in (-100.0..100.0, 0.0..100.0).prop_map(|(low, width)| (low, low + width)),
    ) {
        let value = if use_near { near } else { f64::from_bits(bits) };
        let table = Table::new([point(1, Accepts::Number { unit: None, unit_is_stated: false, range: Some(low..=high) })]);
        table.take_number(value);
        let may_pass = value.is_finite() && low <= value && value <= high;
        match table.read().state() {
            PointState::Ok { value: read, .. } => {
                prop_assert!(may_pass, "{value} passed {low}..={high}");
                prop_assert_eq!(read, &Value::Number(value));
            }
            PointState::Bad { .. } => prop_assert!(!may_pass, "{value} refused by {low}..={high}"),
            state => prop_assert!(false, "{:?}", state),
        }
    }
}
