//! The two units of a binding, and its range in that of the program.

use kelva_base::clock::SimulatedClock;
use kelva_base::id::Id;

use super::*;
use crate::tests::made_up_rule::{CONVERTED, other_point, start};

const FAHRENHEIT: PointUnit = reading(Unit::DegreesFahrenheit);
const PERCENT: PointUnit = reading(Unit::Percent);
const FRACTION: PointUnit = reading(Unit::Unitless);
const PSI: PointUnit = reading(Unit::PoundsPerSquareInch);
const PASCALS: PointUnit = reading(Unit::Pascals);

/// The rule on a point with numbers in this unit and of this range.
fn bind(
    unit: Option<PointUnit>,
    range: Option<RangeInclusive<f64>>,
    binding: InputBinding,
) -> Result<BoundRule, BindingError> {
    let table = Table::declaring(unit, range, SimulatedClock::starting_at(start()));
    rule().bind([binding], &table.latest)
}

/// Whether the words of a refusal name this unit, or that there is none.
fn names(words: &str, unit: Option<PointUnit>) -> bool {
    let named = unit.map(|unit| format!("{} ({})", unit.unit.code(), unit.scale.code()));
    words.contains(&named.unwrap_or_else(|| "no unit".to_owned()))
}

#[test]
fn a_binding_has_the_unit_of_its_point_and_another_one_only_when_the_register_has_the_pair() {
    let [fahrenheits, celsius] =
        [Unit::DegreesFahrenheit, Unit::DegreesCelsius].map(|unit| Some(difference(unit)));
    let [fahrenheit, percent, fraction] = [FAHRENHEIT, PERCENT, FRACTION].map(Some);
    let temperature = Some(TEMPERATURE);
    // What the point has, what the binding says of it, and what the program takes.
    for (point, bound, input) in [
        (None, None, None),
        (temperature, temperature, temperature),
        (fahrenheit, fahrenheit, temperature),
        (fahrenheits, fahrenheits, celsius),
        (percent, percent, fraction),
    ] {
        let binding = InputBinding {
            point_unit: bound,
            unit: input,
            ..binding()
        };
        assert!(bind(point, None, binding).is_ok(), "{point:?} {input:?}");
    }

    let one_alone = |point, input| BindingCause::Units(NotConvertible::OneUnit { point, input });
    let no_pair = |from: Option<PointUnit>, to: Option<PointUnit>| {
        let why = Conversion::between(from.unwrap(), to.unwrap()).unwrap_err();
        BindingCause::Units(NotConvertible::NoConversion(why))
    };
    for (point, bound, input) in [
        // Another unit than the binding says, also where the program takes that of the point.
        (fahrenheit, temperature, temperature),
        (temperature, fahrenheit, temperature),
        (percent, fraction, fraction),
        (fahrenheits, fahrenheit, temperature),
        (temperature, None, None),
        (None, temperature, temperature),
        // The same, and there is no such pair either.
        (temperature, percent, temperature),
        // One alone. Where it is not that of the point, the refusal is about the point.
        (temperature, None, temperature),
        (temperature, temperature, None),
        (percent, None, fraction),
        (None, None, fraction),
        // 2 °F into an input that takes a difference, a reading beside a difference with the same unit twice, and two
        // that are not listed.
        (fahrenheit, fahrenheit, celsius),
        (fahrenheit, fahrenheit, fahrenheits),
        (temperature, temperature, fahrenheit),
        (percent, percent, temperature),
    ] {
        let binding = InputBinding {
            point_unit: bound,
            unit: input,
            ..binding()
        };
        let refused = bind(point, None, binding).unwrap_err();
        let expected = if point != bound {
            BindingCause::WrongUnit {
                bound,
                input,
                point,
            }
        } else if bound.is_some() != input.is_some() {
            one_alone(bound, input)
        } else {
            no_pair(bound, input)
        };
        assert_eq!(refused.cause, expected);
        let words = refused.to_string();
        assert!(words.contains("\"x\""), "{words}");
        for unit in [bound, input] {
            assert!(names(&words, unit), "{words}");
        }
        let is_about_the_point = matches!(refused.cause, BindingCause::WrongUnit { .. });
        assert!(!is_about_the_point || names(&words, point), "{words}");
    }
}

#[test]
fn a_refusal_says_which_unit_is_whose() {
    for (bound, input, says) in [
        (
            Some(TEMPERATURE),
            Some(reading(Unit::Kelvins)),
            "it takes K (absolute) from a point in DEG_C (absolute), and the point gives DEG_F (absolute)",
        ),
        (
            Some(FAHRENHEIT),
            None,
            "it takes no unit from a point in DEG_F (absolute), and needs both units or none",
        ),
    ] {
        let binding = InputBinding {
            point_unit: bound,
            unit: input,
            ..binding()
        };
        let refused = bind(Some(FAHRENHEIT), None, binding).unwrap_err();
        let expected = format!("the input \"x\" cannot be bound: {says}");
        assert_eq!(refused.to_string(), expected);
    }
}

/// 32 to 212 °F are 0 to 100 °C.
#[test]
fn a_range_that_would_fit_in_the_unit_of_the_point_is_refused_with_words_that_name_the_programs() {
    let binding = in_units(FAHRENHEIT, TEMPERATURE, binding());
    let refused = bind(
        Some(FAHRENHEIT),
        Some(32.0..=212.0),
        within(50.0..=150.0, binding),
    );
    let expected = "the input \"x\" cannot be bound: its range is not one of finite numbers inside the point's \
                    declared range, in the unit of the program";
    assert_eq!(refused.unwrap_err().to_string(), expected);
}

#[test]
fn a_range_is_in_the_unit_of_the_program_and_fits_up_to_the_converted_ends_of_the_points_own() {
    for (from, to, [low, high], [converted_low, converted_high]) in CONVERTED {
        let bind = |range: Option<RangeInclusive<f64>>| {
            let binding = in_units(reading(from), reading(to), binding());
            bind(
                Some(reading(from)),
                Some(low..=high),
                InputBinding { range, ..binding },
            )
        };
        for range in [None, Some(converted_low..=converted_high)] {
            let bound = bind(range).unwrap();
            let in_force = bound.inputs[0].range.clone().unwrap();
            let ends = [*in_force.start(), *in_force.end()].map(f64::to_bits);
            let expected = [converted_low, converted_high].map(f64::to_bits);
            assert_eq!(ends, expected, "{from:?}");
        }
        for outside in [
            converted_low.next_down()..=converted_high,
            converted_low..=converted_high.next_up(),
            // That of the point, as it stands there.
            low..=high,
        ] {
            let refused = bind(Some(outside.clone())).unwrap_err();
            assert_eq!(refused.cause, BindingCause::Range, "{from:?}: {outside:?}");
        }
    }
}

#[test]
fn a_point_whose_range_is_too_large_in_the_unit_of_the_program_is_refused_whatever_the_binding_has()
{
    let pressure = || in_units(PSI, PASCALS, binding());
    for (declared, number) in [(-1.0..=1e307, 1e307), (-1e307..=1.0, -1e307)] {
        for binding in [pressure(), within(0.0..=1.0, pressure())] {
            let refused = bind(Some(PSI), Some(declared.clone()), binding).unwrap_err();
            let too_large = TooLarge {
                number,
                from: PSI,
                to: PASCALS,
            };
            assert_eq!(refused.cause, BindingCause::PointRange(too_large));
            let words = refused.to_string();
            assert!(words.contains("\"x\""), "{words}");
            assert!(
                names(&words, Some(PSI)) && names(&words, Some(PASCALS)),
                "{words}"
            );
        }
    }
    assert!(bind(Some(PSI), Some(-1.0..=1e303), pressure()).is_ok());
}

/// The same binding with a range of its own.
fn within(range: RangeInclusive<f64>, binding: InputBinding) -> InputBinding {
    InputBinding {
        range: Some(range),
        ..binding
    }
}

#[test]
fn an_input_that_is_on_or_off_has_no_unit_in_either_place_and_no_range() {
    let rule = FaultRule::load(open_control_library::bundle("AHU-0039").unwrap()).unwrap();
    let ids: [PointId; 2] = [point(), other_point()];
    let points = ids.map(|id: Id<_>| Point {
        id,
        name: FieldText::new("Supply fan"),
        accepts: Accepts::Boolean,
        stale_after: Duration::from_secs(15),
        enabled: true,
    });
    let table = Table::of(points, SimulatedClock::starting_at(start()));
    let bind = |changes: &dyn Fn(&mut InputBinding)| {
        let names = rule.inputs().zip(ids);
        let mut inputs: Vec<_> = names
            .map(|(name, id)| InputBinding::new(name, id))
            .collect();
        changes(&mut inputs[0]);
        rule.bind(inputs, &table.latest)
    };
    assert!(bind(&|_| {}).is_ok());
    let unit = Some(TEMPERATURE);
    for (point, input) in [(unit, None), (None, unit), (unit, unit)] {
        let refused = bind(&|it| (it.point_unit, it.unit) = (point, input)).unwrap_err();
        let expected = BindingCause::UnitWithoutNumber { point, input };
        assert_eq!(refused.cause, expected);
        let words = refused.to_string();
        assert!(words.contains(&refused.input), "{words}");
        assert!(names(&words, point) && names(&words, input), "{words}");
    }
    let refused = bind(&|it| it.range = Some(0.0..=1.0)).unwrap_err();
    assert_eq!(refused.cause, BindingCause::Range);
}
