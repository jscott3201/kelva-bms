//! Which points a table has, which it refuses, and that a point it lacks is an answer.

use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
use kelva_points::table::{Intake, InvalidPoint, NotTaken, Quality, UnknownPoint};
use kelva_points::text::FieldText;

use crate::support::{START, TEMPERATURE, Table, id, point};

#[test]
fn a_point_the_table_does_not_have_is_a_typed_answer() {
    let table = Table::with_temperature();
    let stranger = id(9);
    assert_eq!(
        table.latest.read(stranger).unwrap_err(),
        UnknownPoint(stranger)
    );
    let refused = Err(NotTaken::UnknownPoint(stranger));
    assert_eq!(table.intake.take(stranger, table.number(13.0)), refused);
    assert_eq!(
        table
            .intake
            .mark_down(stranger, FieldText::new("x"), table.now()),
        refused
    );
    assert_eq!(
        table.intake.set_enabled(stranger, true),
        Err(UnknownPoint(stranger))
    );
    assert!(table.latest.points().all(|point| point != stranger));
}

#[test]
fn many_points_are_answered_in_the_order_asked_and_an_unknown_one_spoils_no_other() {
    let table = Table::new((1..=3).map(|number| point(number, TEMPERATURE)));
    table.intake.take(id(3), table.number(3.0)).unwrap();
    table.clock.advance(Duration::from_secs(2));
    table.intake.take(id(1), table.number(1.0)).unwrap();

    let readings = table.latest.read_many([id(3), id(9), id(1), id(2), id(3)]);
    let answers: Vec<_> = readings
        .iter()
        .map(|reading| {
            reading
                .as_ref()
                .map(|reading| (reading.point().id, reading.quality(), reading.sample_age()))
                .map_err(|unknown| *unknown)
        })
        .collect();
    let third = Ok((id(3), Quality::Ok, Some(Duration::from_secs(2))));
    assert_eq!(
        answers,
        [
            third,
            Err(UnknownPoint(id(9))),
            Ok((id(1), Quality::Ok, Some(Duration::ZERO))),
            Ok((id(2), Quality::NeverRead, None)),
            third,
        ]
    );
    assert!(table.latest.read_many([]).is_empty());
}

#[test]
fn the_points_are_listed_in_the_order_of_their_ids_whether_enabled_or_not() {
    let mut disabled = point(2, TEMPERATURE);
    disabled.enabled = false;
    let table = Table::new([point(3, TEMPERATURE), disabled, point(1, TEMPERATURE)]);
    assert_eq!(
        table.latest.points().collect::<Vec<_>>(),
        [id(1), id(2), id(3)]
    );
}

#[test]
fn a_reading_carries_the_record_of_its_point() {
    let table = Table::with_temperature();
    table.take_number(13.0);
    let reading = table.read();
    assert_eq!(reading.point(), &point(1, TEMPERATURE));
    let unit = reading.point().unit().unwrap();
    assert_eq!(unit.unit.code(), "DEG_C");
    assert_eq!(unit.scale, Scale::Absolute);
}

#[test]
fn a_temperature_and_a_difference_of_temperatures_are_not_in_one_unit() {
    let in_celsius = |scale| PointUnit {
        unit: Unit::DegreesCelsius,
        scale,
    };
    assert_ne!(in_celsius(Scale::Absolute), in_celsius(Scale::Difference));
}

#[test]
fn a_restarted_node_starts_every_point_as_never_read_under_its_new_start() {
    let before = Table::with_temperature();
    before.take_number(13.0);
    let intake = Intake::new(
        [point(1, TEMPERATURE)],
        before.clock.clock(),
        START.checked_add(1).unwrap(),
    )
    .unwrap();
    let latest = intake.latest_values();
    assert_eq!(latest.read(id(1)).unwrap().quality(), Quality::NeverRead);

    intake.take(id(1), before.number(14.0)).unwrap();
    let stamp = latest.read(id(1)).unwrap().arrival().unwrap().stamp;
    assert_eq!((stamp.start, stamp.sequence), (START + 1, 1));
}

#[test]
fn a_record_that_could_never_give_a_usable_value_is_refused_by_name() {
    let number = |range| Accepts::Number {
        unit: None,
        unit_is_stated: false,
        range: Some(range),
    };
    let stated_without_a_unit = Accepts::Number {
        unit: None,
        unit_is_stated: true,
        range: None,
    };
    let unusable = InvalidPoint::UnusableRange(id(2));
    let mut never_fresh = point(2, TEMPERATURE);
    never_fresh.stale_after = Duration::ZERO;
    #[expect(
        clippy::reversed_empty_ranges,
        reason = "ranges with their ends swapped are what is refused"
    )]
    let cases: [(Point, InvalidPoint); 9] = [
        (point(1, TEMPERATURE), InvalidPoint::DuplicateId(id(1))),
        // It would take every number, and say of none in which unit it is.
        (
            point(2, stated_without_a_unit),
            InvalidPoint::NoUnitToState(id(2)),
        ),
        (never_fresh, InvalidPoint::NeverUsable(id(2))),
        (point(2, number(80.0..=-40.0)), unusable),
        (point(2, number(f64::NAN..=80.0)), unusable),
        (point(2, number(-40.0..=f64::NAN)), unusable),
        (point(2, number(f64::NEG_INFINITY..=80.0)), unusable),
        (point(2, number(-40.0..=f64::INFINITY)), unusable),
        (
            point(2, Accepts::Multistate { range: Some(4..=1) }),
            unusable,
        ),
    ];
    for (second, expected) in cases {
        let text = format!("{second:?}");
        let refused =
            Intake::new([point(1, TEMPERATURE), second], Clock::system(), START).unwrap_err();
        assert_eq!(refused, expected, "{text}");
        let (InvalidPoint::DuplicateId(named)
        | InvalidPoint::UnusableRange(named)
        | InvalidPoint::NeverUsable(named)
        | InvalidPoint::NoUnitToState(named)
        | InvalidPoint::AgeOutOfBounds(named)) = refused;
        assert!(refused.to_string().contains(&named.to_string()));
    }
}

#[test]
fn a_range_of_one_value_is_a_range() {
    let table = Table::new([
        point(
            1,
            Accepts::Number {
                unit: None,
                unit_is_stated: false,
                range: Some(1.0..=1.0),
            },
        ),
        point(2, Accepts::Multistate { range: Some(1..=1) }),
    ]);
    table.take_number(1.0);
    assert_eq!(table.quality(), Quality::Ok);
}
