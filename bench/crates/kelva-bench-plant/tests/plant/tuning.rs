//! What the loops refuse when they are made, each cause by itself.

use kelva_bench_plant::{DAY_MS, Hours, Loops, Plant, ResetEnd, Setpoints, Tuning, TuningError};

use crate::made_up::{self, HOUR_MS, params, start, steady_day};
use crate::refusals::{ABOVE_ZERO, FROM_ZERO, Number, PART, TEMPERATURE, each_number, of_water};

fn refused(tuning: Tuning) -> Option<TuningError> {
    let plant = Plant::new(params(), steady_day(0.0, 1.0), start()).unwrap();
    Loops::new(tuning, 0, &plant).err()
}

/// Every number of a tuning but the hours and the idle band, which have tests of their own. It is taken apart without
/// a rest, so a number that comes later cannot be forgotten here.
fn of_tuning(tuning: &mut Tuning) -> Vec<Number<'_>> {
    let Tuning {
        hours: _,
        occupied,
        night,
        supply_air_reset,
        supply_air,
        zone_heating,
        zone_cooling,
        flow,
        idle_band: _,
        economizer_hysteresis,
        least_outdoor_air,
        least_airflow,
        heating_airflow,
        noise,
        water,
    } = tuning;
    let mut all = of_water(water);
    for (heating, cooling, pair) in [
        (
            "heating setpoint of the occupancy",
            "cooling setpoint of the occupancy",
            occupied,
        ),
        (
            "heating setpoint of the night",
            "cooling setpoint of the night",
            night,
        ),
    ] {
        all.push((heating, None, &mut pair.heating, TEMPERATURE));
        all.push((cooling, None, &mut pair.cooling, TEMPERATURE));
    }
    for (i, end) in supply_air_reset.iter_mut().enumerate() {
        all.push((
            "outdoor air of reset end",
            Some(i),
            &mut end.outdoor_air,
            TEMPERATURE,
        ));
        all.push((
            "supply air of reset end",
            Some(i),
            &mut end.supply_air,
            TEMPERATURE,
        ));
    }
    for (gain, integral, pi) in [
        (
            "gain of the supply air loop",
            "integral time of the supply air loop",
            supply_air,
        ),
        (
            "gain of the heating loops",
            "integral time of the heating loops",
            zone_heating,
        ),
        (
            "gain of the cooling loops",
            "integral time of the cooling loops",
            zone_cooling,
        ),
        (
            "gain of the flow loops",
            "integral time of the flow loops",
            flow,
        ),
    ] {
        all.push((gain, None, &mut pi.gain, ABOVE_ZERO));
        all.push((integral, None, &mut pi.integral_s, ABOVE_ZERO));
    }
    all.extend([
        (
            "least opening for outdoor air",
            None,
            least_outdoor_air,
            PART,
        ),
        ("least airflow", None, least_airflow, PART),
        ("airflow for heating", None, heating_airflow, PART),
        (
            "hysteresis of the economizer",
            None,
            economizer_hysteresis,
            FROM_ZERO,
        ),
        (
            "noise of the air temperatures",
            None,
            &mut noise.air,
            FROM_ZERO,
        ),
        (
            "noise of the zone temperatures",
            None,
            &mut noise.zone,
            FROM_ZERO,
        ),
        ("noise of the airflows", None, &mut noise.airflow, FROM_ZERO),
    ]);
    all
}

#[test]
fn a_number_that_no_loop_can_run_with_is_refused_by_name() {
    each_number(made_up::tuning(), of_tuning, |tuning| {
        match refused(tuning) {
            Some(TuningError::Number(of)) => Some(of),
            // Two numbers that are good by themselves may still not go together.
            _ => None,
        }
    });
}

#[test]
fn an_idle_band_is_refused_below_0_and_from_the_length_of_a_part_on() {
    let with = |idle_band| {
        refused(Tuning {
            idle_band,
            ..made_up::tuning()
        })
    };
    assert_eq!(with(0.0), None);
    assert_eq!(with(0.999), None);
    for idle_band in [1.0, 7.0, f64::INFINITY] {
        assert_eq!(
            with(idle_band),
            Some(TuningError::NoRoomBetweenIdleBands(idle_band))
        );
    }
    for idle_band in [-0.001, f64::NAN] {
        assert!(matches!(with(idle_band), Some(TuningError::Number(of)) if of.what == "idle band"));
    }
}

/// Each pair of numbers on both sides of where it begins to be refused, and what the refusal says.
#[test]
fn numbers_that_do_not_go_together_are_refused_with_the_reason() {
    type Case<'a> = (&'a dyn Fn(&mut Tuning), Option<&'a str>);
    let hours = |morning, from, until| {
        move |tuning: &mut Tuning| {
            tuning.hours = Hours {
                morning_start_ms: morning,
                occupied_from_ms: from,
                occupied_until_ms: until,
            };
        }
    };
    let pairs = |occupied: [f64; 2], night: [f64; 2]| {
        let pair = |[heating, cooling]: [f64; 2]| Setpoints { heating, cooling };
        move |tuning: &mut Tuning| (tuning.occupied, tuning.night) = (pair(occupied), pair(night))
    };
    let airflows = |least, heating| {
        move |tuning: &mut Tuning| (tuning.least_airflow, tuning.heating_airflow) = (least, heating)
    };
    let reset = |from, to| {
        move |tuning: &mut Tuning| {
            tuning.supply_air_reset = [from, to].map(|outdoor_air| ResetEnd {
                outdoor_air,
                supply_air: 15.0,
            });
        }
    };
    let cases: [Case<'_>; 18] = [
        (&hours(HOUR_MS, HOUR_MS, HOUR_MS), None),
        (&hours(0, 0, DAY_MS), None),
        (
            &hours(HOUR_MS + 1, HOUR_MS, DAY_MS),
            Some(
                "the morning start is 3600001 ms after midnight, and the occupancy begins earlier, at 3600000 ms",
            ),
        ),
        (
            &hours(0, HOUR_MS, HOUR_MS - 1),
            Some(
                "the occupancy ends 3599999 ms after midnight, and may end from its beginning at 3600000 ms to the end of the day at 86400000 ms",
            ),
        ),
        (
            &hours(0, HOUR_MS, DAY_MS + 1),
            Some(
                "the occupancy ends 86400001 ms after midnight, and may end from its beginning at 3600000 ms to the end of the day at 86400000 ms",
            ),
        ),
        (&pairs([20.0, 20.001], [19.999, 20.002]), None),
        (
            &pairs([20.0, 20.0], [15.0, 30.0]),
            Some("the heating setpoint of 20 °C is not below the cooling setpoint of 20 °C"),
        ),
        (
            &pairs([20.0, 25.0], [30.0, 15.0]),
            Some("the heating setpoint of 30 °C is not below the cooling setpoint of 15 °C"),
        ),
        (
            &pairs([20.0, 25.0], [20.0, 30.0]),
            Some(
                "the setpoints of the night, 20 and 30 °C, are not outside those of the occupancy, 20 and 25 °C",
            ),
        ),
        (
            &pairs([20.0, 25.0], [15.0, 25.0]),
            Some(
                "the setpoints of the night, 15 and 25 °C, are not outside those of the occupancy, 20 and 25 °C",
            ),
        ),
        (
            &pairs([20.0, 25.0], [21.0, 24.0]),
            Some(
                "the setpoints of the night, 21 and 24 °C, are not outside those of the occupancy, 20 and 25 °C",
            ),
        ),
        (&airflows(0.4, 0.4), None),
        (
            &airflows(0.5, 0.4),
            Some("the least airflow is 0.5 of the design airflow, above the 0.4 for heating"),
        ),
        (&reset(20.0, 0.0), None),
        (
            &reset(5.0, 5.0),
            Some("both ends of the supply air reset are at an outdoor air of 5 °C"),
        ),
        (
            &reset(-0.0, 0.0),
            Some("both ends of the supply air reset are at an outdoor air of -0 °C"),
        ),
        (
            &|tuning| tuning.idle_band = 1.0,
            Some("idle bands of 1 leave no room for a part of 1 between two of them"),
        ),
        (
            &|tuning| tuning.flow.gain = -1.0,
            Some(
                "the loops cannot run with this number: gain of the flow loops is -1, and may be from 0.000000001 to 1000000000",
            ),
        ),
    ];
    for (set, expected) in cases {
        let mut tuning = made_up::tuning();
        set(&mut tuning);
        let says = refused(tuning).map(|refused| refused.to_string());
        assert_eq!(says.as_deref(), expected);
    }
    assert_eq!(refused(Tuning::default()), None);
}
