//! What makes two instances out of two that are nearly the same.

use std::ops::RangeInclusive;
use std::sync::Arc;

use kelva_base::digest::Digest;
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;

use super::*;
use crate::author::Author;
use crate::binding::{BoundRule, DeviceFault, InputBinding, OutOfService};
use crate::offset::Offset;
use crate::rule::FaultRule;
use crate::tests::made_up_rule::{self as made_up, TEMPERATURE, binding, other_point, point};

const DIFFERENCE: PointUnit = PointUnit {
    unit: Unit::DegreesCelsius,
    scale: Scale::Difference,
};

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
    InstanceName::of(&bound, equipment(1))
}

fn number(unit: Option<PointUnit>, range: Option<RangeInclusive<f64>>) -> Accepts {
    Accepts::Number { unit, range }
}

/// The input passes a fault of its device, for this reason and because of whoever has that for a node file.
fn passes_a_fault(it: &mut InputBinding, reason: &str) {
    it.device_fault = DeviceFault::Pass {
        reason: FieldText::new(reason),
        approved_by: Author::NodeFile(Digest::of(reason.as_bytes())),
    };
}

const DIFFERENCES: [(&str, Changes); 12] = [
    ("nothing", |_, _| {}),
    ("the point", |it, _| it.point = other_point()),
    ("the unit", |it, point| {
        (it.unit, point.accepts) = (None, number(None, Some(0.0..=100.0)));
    }),
    ("the scale", |it, point| {
        it.unit = Some(DIFFERENCE);
        point.accepts = number(it.unit, Some(0.0..=100.0));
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
];

#[test]
fn a_difference_in_one_thing_that_is_bound_or_in_the_program_is_another_instance() {
    assert_eq!(Unit::ALL.len(), 1, "a second unit belongs into the list");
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

/// They change nothing about the state.
#[test]
fn another_reason_and_approver_or_the_limits_of_the_point_written_out_is_the_same_instance() {
    let own = made_up::rule();
    let another_reason = named(&own, |it, _| passes_a_fault(it, "another reason"));
    assert_eq!(another_reason, named(&own, DIFFERENCES[10].1));
    let written_out = named(&own, |it, _| {
        (it.max_age, it.range) = (Some(Duration::from_secs(15)), Some(0.0..=100.0));
    });
    assert_eq!(written_out, named(&own, |_, _| {}));
}
