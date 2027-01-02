//! That a program gets each number in the unit that its binding says it takes, and none in another one.

use std::ops::RangeInclusive;

use kelva_base::clock::SimulatedClock;
use kelva_points::point::Conversion;

use super::*;
use crate::frame::Frame;
use crate::tests::made_up_rule::{CONVERTED, in_units, reading, start, with_a_basis};

const PSI: PointUnit = reading(Unit::PoundsPerSquareInch);
const PASCALS: PointUnit = reading(Unit::Pascals);

/// A table whose point has numbers in this unit and of this range.
fn table_in(unit: PointUnit, range: Option<RangeInclusive<f64>>) -> Table {
    Table::declaring(Some(unit), range, SimulatedClock::starting_at(start()))
}

/// The rule with this binding on the table.
fn start_on(table: &Table, binding: InputBinding) -> Instance {
    let bound = rule().bind([binding], &table.latest).unwrap();
    Instance::start_due(with_a_basis(bound), table.now())
}

/// The frame that is due with this number of the point, and the clock a period later.
fn frame(instance: &mut Instance, table: &Table, x: f64) -> Frame {
    table.take(x, None);
    let frame = { instance.step(|| table.reads(), &table.latest) }.unwrap();
    table.clock.advance(Duration::from_secs(5));
    frame
}

/// The cause that holds `x`. `None` when the program ran.
fn held(frame: &Frame) -> Option<HoldCause> {
    match &frame.answer {
        Answer::NotEvaluated(NotEvaluated::InputHeld(held)) => Some(held.cause),
        Answer::NotEvaluated(NotEvaluated::NotRunning(NotRunning::Warming {
            waiting_for, ..
        })) => Some(waiting_for.cause),
        _ => None,
    }
}

#[test]
fn a_program_gets_each_number_converted_to_the_last_bit_and_the_record_shows_that_of_the_point() {
    for (from, to, numbers, converted) in CONVERTED {
        let [from, to] = [from, to].map(reading);
        let table = table_in(from, None);
        let binding = in_units(from, to, binding());
        let input = input(&table, binding.clone());
        let mut instance = start_on(&table, binding);
        for (x, expected) in numbers.into_iter().zip(converted) {
            let register = Conversion::between(from, to).unwrap().apply(x).unwrap();
            assert_eq!(register.to_bits(), expected.to_bits());
            let frame = frame(&mut instance, &table, x);
            // The program gives one divided by what it got.
            assert_eq!(frame.output("yRatio"), Some(&Value::Number(1.0 / expected)));
            assert_eq!(frame.inputs[0].value, Some(Value::Number(x)));
            let passed = number(input.check(&table.latest.read(point()), None));
            assert_eq!(passed.map(f64::to_bits), Ok(expected.to_bits()));
        }
    }
}

#[test]
fn a_value_at_an_end_of_the_points_range_passes_and_one_outside_the_converted_ends_does_not() {
    for (from, to, [low, high], _) in CONVERTED {
        let [from, to] = [from, to].map(reading);
        let table = table_in(from, Some(low..=high));
        let input = input(&table, in_units(from, to, binding()));
        let admit = |x| number(input.admit(&Value::Number(x), Some(from)));
        for end in [low, high] {
            assert!(admit(end).is_ok(), "{end} {from:?}");
        }
        // The point has a wider range by now.
        for outside in [low - 0.01, high + 0.01] {
            assert_eq!(admit(outside), Err(HoldCause::OutOfRange), "{outside}");
        }
    }
}

#[test]
fn the_range_of_a_binding_is_compared_with_the_converted_number() {
    let [feet, litres] = [Unit::CubicFeetPerMinute, Unit::LitresPerSecond].map(reading);
    let table = table_in(feet, Some(0.0..=3000.0));
    let binding = InputBinding {
        range: Some(520.0..=1000.0),
        ..in_units(feet, litres, binding())
    };
    let input = input(&table, binding);
    let admit = |x| number(input.admit(&Value::Number(x), Some(feet)));
    // They are 283.2, 471.9 and 519.1 L/s, and 542.7. Compared as they are, the first two would pass and the last would not.
    for outside in [600.0, 1000.0, 1100.0] {
        assert_eq!(admit(outside), Err(HoldCause::OutOfRange), "{outside}");
    }
    assert_eq!(admit(1150.0), Ok(542.73955968));
}

#[test]
fn a_number_that_is_not_finite_in_the_unit_of_the_program_holds_the_input_and_no_frame_runs() {
    let table = table_in(PSI, None);
    let binding = in_units(PSI, PASCALS, binding());
    let input = input(&table, binding.clone());
    let admit = |x| number(input.admit(&Value::Number(x), Some(PSI)));
    // The largest one that fits in pascals.
    let largest = 2.6073334541355814e304;
    assert!(admit(largest).is_ok() && admit(-largest).is_ok());
    for x in [largest.next_up(), f64::MAX, f64::MIN] {
        assert_eq!(admit(x), Err(HoldCause::NotFinite), "{x:e}");
        // The unit is looked at first: nobody knows what such a number of a point in another one is.
        let in_another = number(input.admit(&Value::Number(x), Some(TEMPERATURE)));
        assert_eq!(in_another, Err(HoldCause::WrongUnit), "{x:e}");
    }
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(admit(x), Err(HoldCause::NotFinite), "{x}");
    }

    let mut instance = start_on(&table, binding);
    for (x, cause) in [
        (1.0, None),
        (f64::MAX, Some(HoldCause::NotFinite)),
        (1.0, None),
    ] {
        let frame = frame(&mut instance, &table, x);
        assert_eq!(held(&frame), cause);
        assert_eq!(frame.outputs.is_empty(), cause.is_some());
        assert_eq!(frame.inputs[0].value, Some(Value::Number(x)));
    }
}

/// The instance reads another table in between, whose point has the same id and another unit.
#[test]
fn a_point_that_gets_another_unit_after_it_was_bound_holds_the_input_until_it_has_the_old_one_again()
 {
    let [fahrenheit, kelvins] = [Unit::DegreesFahrenheit, Unit::Kelvins].map(reading);
    for program in [fahrenheit, TEMPERATURE] {
        let bound = table_in(fahrenheit, None);
        let mut instance = start_on(&bound, in_units(fahrenheit, program, binding()));
        let with = |unit| Table::declaring(unit, None, bound.clock.clone());
        // The second has what the program takes, where that is another unit.
        let others = [Some(kelvins), Some(TEMPERATURE), None].map(with);
        assert_eq!(held(&frame(&mut instance, &bound, 70.1)), None);
        for other in &others {
            let frame = frame(&mut instance, other, 70.1);
            assert_eq!(held(&frame), Some(HoldCause::WrongUnit));
            assert!(frame.outputs.is_empty());
            assert_eq!(frame.inputs[0].value, Some(Value::Number(70.1)));
        }
        let again = frame(&mut instance, &bound, 70.1);
        assert_eq!(held(&again), None);
        let expected = if program == fahrenheit {
            70.1
        } else {
            21.166666666666664
        };
        let ratio = Value::Number(1.0 / expected);
        assert_eq!(again.output("yRatio"), Some(&ratio));
    }
}
