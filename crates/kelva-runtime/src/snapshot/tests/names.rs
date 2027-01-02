//! What makes two instances out of two that are nearly the same.

use std::ops::RangeInclusive;
use std::sync::Arc;

use kelva_points::point::{Accepts, Point, PointUnit, Unit};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;

use super::*;
use crate::author::Author;
use crate::binding::{BoundRule, DeviceFault, InputBinding, OutOfService};
use crate::offset::Offset;
use crate::rule::FaultRule;
use crate::tests::made_up_rule::{
    self as made_up, TEMPERATURE, binding, difference, other_point, point, reading,
};

const DIFFERENCE: PointUnit = difference(Unit::DegreesCelsius);

const FAHRENHEIT: PointUnit = reading(Unit::DegreesFahrenheit);

/// Does something to the binding of `x` and to what its point declares.
type Changes = fn(&mut InputBinding, &mut Point);

/// The name of the rule on such a point.
fn named(rule: &FaultRule, changes: Changes) -> InstanceName {
    let mut binding = binding();
    let points = [point(), other_point()].map(|id| {
        let mut point = Point {
            id,
            name: FieldText::new("Supply air temperature"),
            accepts: number(Some(TEMPERATURE), Some(0.0..=100.0)),
            stale_after: Duration::from_secs(15),
            enabled: true,
        };
        changes(&mut binding, &mut point);
        point
    });
    let points = Intake::new(points, Table::new().clock.clock(), 1).unwrap();
    let bound = rule.bind([binding], &points.latest_values()).unwrap();
    InstanceName::of(&made_up::with_a_basis(bound), equipment(1))
}

fn number(unit: Option<PointUnit>, range: Option<RangeInclusive<f64>>) -> Accepts {
    Accepts::Number {
        unit,
        unit_is_stated: false,
        range,
    }
}

/// The point has its numbers in `from`, between 0 and `highest`, and the program takes them in `to`.
fn converts(
    (it, point): (&mut InputBinding, &mut Point),
    (from, to): (PointUnit, PointUnit),
    highest: f64,
) {
    (it.point_unit, it.unit) = (Some(from), Some(to));
    point.accepts = number(it.point_unit, Some(0.0..=highest));
}

/// The input passes a fault of its device, for this reason and because of whoever has that for a node file.
fn passes_a_fault(it: &mut InputBinding, reason: &str) {
    it.device_fault = DeviceFault::Pass {
        reason: FieldText::new(reason),
        approved_by: Author::NodeFile(Digest::of(reason.as_bytes())),
    };
}

const DIFFERENCES: [(&str, Changes); 17] = [
    ("nothing", |_, _| {}),
    ("the point", |it, _| it.point = other_point()),
    ("the unit", |it, point| {
        (it.point_unit, it.unit) = (None, None);
        point.accepts = number(None, Some(0.0..=100.0));
    }),
    ("the scale", |it, point| {
        converts((it, point), (DIFFERENCE, DIFFERENCE), 100.0);
    }),
    ("another unit", |it, point| {
        converts((it, point), (FAHRENHEIT, FAHRENHEIT), 100.0);
    }),
    ("a shorter age limit", |it, _| {
        it.max_age = Some(Duration::from_secs(14));
    }),
    ("the age limit of the point", |_, point| {
        point.stale_after = Duration::from_secs(16);
    }),
    ("the low end", |it, _| it.range = Some(1.0..=100.0)),
    ("the high end", |it, _| it.range = Some(0.0..=99.0)),
    ("the range of the point", |it, point| {
        point.accepts = number(it.unit, Some(0.0..=101.0));
    }),
    ("no range at all", |it, point| {
        point.accepts = number(it.unit, None);
    }),
    ("a device fault", |it, _| passes_a_fault(it, "a reason")),
    ("out of service", |it, _| {
        it.out_of_service = OutOfService::Hold;
    }),
    // It differs from "the scale" in nothing else: a difference of 1 K is one of 1 °C, so the range is the same.
    ("the unit of the point", |it, point| {
        let kelvins = difference(Unit::Kelvins);
        converts((it, point), (kelvins, DIFFERENCE), 100.0);
    }),
    ("a converted unit", |it, point| {
        converts((it, point), (FAHRENHEIT, TEMPERATURE), 212.0);
    }),
    ("the range of a point that is converted", |it, point| {
        converts((it, point), (FAHRENHEIT, TEMPERATURE), 213.0);
    }),
    // Like "the unit of the point": nothing else differs from "the scale".
    ("the unit of the program", |it, point| {
        let kelvins = difference(Unit::Kelvins);
        converts((it, point), (DIFFERENCE, kelvins), 100.0);
    }),
];

#[test]
fn a_difference_in_one_thing_that_is_bound_or_in_the_program_is_another_instance() {
    let own = made_up::rule();
    let mut names: Vec<_> = DIFFERENCES.map(|(what, it)| (what, named(&own, it))).into();
    let other = made_up::another_revision();
    names.push(("the program", named(&other, |_, _| {})));
    let (table, rule) = (Table::new(), Table::new().bound());
    // Each of these would have another offset too, and that alone would be enough.
    let own = Offset::of(&rule.id, equipment(1), rule.grid.period());
    let bound = |rule: &BoundRule, number| InstanceName::with(rule, equipment(number), own);
    names.push(("the period", bound(&table.bound_at(10), 1)));
    names.push(("the equipment", bound(&rule, 2)));
    let mut other = [rule.clone(), rule.clone()];
    other[0].id = "MADE-UP-2".to_owned();
    other[1].inputs[0].name = Arc::from("y");
    names.push(("the rule", bound(&other[0], 1)));
    let on_another = rule.clone().with_basis(|_| Some(Digest::of(b"another")));
    names.push(("what the point is bound to", bound(&on_another, 1)));
    let mut on_two = [rule.clone(), rule.clone()];
    for (rule, order) in on_two.iter_mut().zip([[0, 1], [1, 0]]) {
        rule.inputs.push(rule.inputs[0].clone());
        rule.inputs[1].name = Arc::from("y");
        for (input, basis) in rule.inputs.iter_mut().zip(order) {
            input.basis = Some(Digest::of(&[basis]));
        }
    }
    names.push(("a second input", bound(&on_two[0], 1)));
    names.push(("the other way round", bound(&on_two[1], 1)));
    names.push(("the name of the input", bound(&other[1], 1)));
    let other = Offset::due_at(table.now().monotonic(), rule.grid.period());
    names.push(("the offset", InstanceName::with(&rule, equipment(1), other)));

    for (at, (what, name)) in names.iter().enumerate() {
        for (other_at, (other, other_name)) in names.iter().enumerate() {
            let found = snapshot(name, b"a state").passes(other_name, &next_start());
            let expected = (at != other_at).then_some(Refusal::OtherInstance);
            assert_eq!(found.err(), expected, "{what} and {other}");
        }
    }
}

/// Nobody can say then that it reads the same as before. One input of the two is enough for that.
#[test]
fn a_rule_that_is_not_told_what_every_point_is_bound_to_goes_on_from_no_state_not_even_its_own() {
    let mut told = Table::new().bound();
    told.inputs.push(told.inputs[0].clone());
    let mut half = told.clone();
    half.inputs[1].basis = None;
    let untold = told.clone().with_basis(|_| None);
    let names = [told, half, untold].map(|it| InstanceName::of(&it, equipment(1)));
    for (at, before) in names.iter().enumerate() {
        for (other_at, now) in names.iter().enumerate() {
            let found = snapshot(before, b"a state").passes(now, &next_start());
            let expected = ((at, other_at) != (0, 0)).then_some(Refusal::OtherInstance);
            assert_eq!(found.err(), expected, "{at} and {other_at}");
        }
    }
}

/// Two inputs on two points, of which only the second is bound to another thing.
#[test]
fn each_input_has_the_basis_of_its_own_point_and_another_one_of_the_second_is_another_instance() {
    let mut on_two = Table::new().bound();
    on_two.inputs.push(on_two.inputs[0].clone());
    on_two.inputs[1].binding.point = other_point();
    let with = |second: &str| {
        let of = |it| if it == other_point() { second } else { "first" };
        let on_two = on_two.clone();
        on_two.with_basis(|it| Some(Digest::of(of(it).as_bytes())))
    };
    let before = with("second");
    let own = ["first", "second"].map(|it| Some(Digest::of(it.as_bytes())));
    assert!(before.inputs.iter().map(|it| it.basis).eq(own));
    let before = InstanceName::of(&before, equipment(1));
    for (second, refusal) in [("second", None), ("another", Some(Refusal::OtherInstance))] {
        let now = InstanceName::of(&with(second), equipment(1));
        let found = snapshot(&before, b"a state").passes(&now, &next_start());
        assert_eq!(found.err(), refusal, "{second}");
    }
}

/// They change nothing about the state.
#[test]
fn another_reason_and_approver_or_the_limits_of_the_point_written_out_is_the_same_instance() {
    let own = made_up::rule();
    let another_reason = named(&own, |it, _| passes_a_fault(it, "another reason"));
    assert_eq!(another_reason, named(&own, DIFFERENCES[11].1));
    let written_out = named(&own, |it, _| {
        (it.max_age, it.range) = (Some(Duration::from_secs(15)), Some(0.0..=100.0));
    });
    assert_eq!(written_out, named(&own, |_, _| {}));
    let converted = named(&own, |it, point| {
        DIFFERENCES[14].1(it, point);
        it.range = Some(-17.77777777777778..=100.0);
    });
    assert_eq!(converted, named(&own, DIFFERENCES[14].1));
}
