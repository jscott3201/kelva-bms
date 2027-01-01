//! Simulated time: when the inner steps are done, how calls are spaced, and the tables of the day.

use kelva_bench_plant::{
    AdvanceError, DAY_MS, Day, Moment, Openings, Params, Plant, STEP_MS, STEP_S, Start, StepInput,
};

use crate::made_up::{WATER, assert_near, params, start, steady_day};
use crate::readable::Fold;

/// Commands that change from step to step and go by the state, as those of a loop do.
fn changing(moment: &Moment<'_>, integral: &mut f64) -> StepInput {
    *integral = 0.9 * *integral + 0.01 * (moment.state.supply_air - 15.0);
    let part = |of: u64| (moment.step % of) as f64 / of as f64;
    let commands = Openings {
        outdoor_damper: part(7),
        heating_valve: part(13),
        cooling_valve: 0.5 + *integral / (1.0 + 2.0 * integral.abs()),
        box_dampers: [part(3), part(5), 0.5, part(11), 1.0],
        reheat_valves: [part(17); 5],
    };
    StepInput::new(moment.step % 1_000 < 900, commands, WATER)
}

/// Runs for a day in calls that lie `every_ms` apart, and folds the state after each step.
fn in_calls_of(every_ms: u64) -> (Fold, u64) {
    let mut day = steady_day(0.0, 1.0);
    for (hour, air) in day.outdoor_air.iter_mut().enumerate() {
        *air = hour as f64;
    }
    let mut plant = Plant::new(Params::default(), day, start()).unwrap();
    let (mut integral, mut fold, mut asked, mut until_ms) = (0.0, Fold::START, 0, 0);
    while until_ms < DAY_MS {
        until_ms += every_ms;
        let until_ms = if until_ms > DAY_MS { DAY_MS } else { until_ms };
        let moved = plant.advance_to(until_ms, |moment| {
            assert_eq!(
                moment.step, asked,
                "each number is asked for once, in order"
            );
            asked += 1;
            fold.take(moment.state);
            changing(&moment, &mut integral)
        });
        assert_eq!(moved, Ok(()));
    }
    fold.take(plant.state());
    (fold, asked)
}

#[test]
fn a_day_gives_the_same_bytes_however_the_calls_are_spaced() {
    let in_one_call = in_calls_of(DAY_MS);
    assert_eq!(in_one_call.1, 8_640);
    for every_ms in [1_000, 7_300, 60_000] {
        assert_eq!(in_calls_of(every_ms), in_one_call, "calls of {every_ms} ms");
    }
}

#[test]
fn a_step_is_done_when_it_has_ended_and_not_before() {
    let mut plant = Plant::new(params(), steady_day(0.0, 0.0), start()).unwrap();
    let input = StepInput::new(true, Openings::CLOSED, WATER);
    let mut steps_at = |until_ms| {
        let mut asked = 0;
        let moved = plant.advance_to(until_ms, |_| {
            asked += 1;
            input
        });
        (moved, asked, plant.moment().step)
    };
    assert_eq!(STEP_MS as f64, STEP_S * 1_000.0);
    assert_eq!(steps_at(0), (Ok(()), 0, 0));
    assert_eq!(steps_at(9_999), (Ok(()), 0, 0));
    assert_eq!(steps_at(10_000), (Ok(()), 1, 1));
    assert_eq!(steps_at(39_999), (Ok(()), 2, 3));
    // The same time again.
    assert_eq!(steps_at(39_999), (Ok(()), 0, 3));
    // Earlier, though no step lies between the two.
    let earlier = |until_ms| {
        Err(AdvanceError::Earlier {
            stands_at_ms: 39_999,
            until_ms,
        })
    };
    assert_eq!(steps_at(39_998), (earlier(39_998), 0, 3));
    assert_eq!(steps_at(0), (earlier(0), 0, 3));
    assert_eq!(steps_at(40_000), (Ok(()), 1, 4));
}

/// 0 °C and no gains until 01:00, 12 °C and 6 kW at 02:00, and 24 °C and 3 kW at 23:00 and nowhere else.
fn a_day_with_corners() -> Day {
    let mut day = steady_day(0.0, 0.0);
    (day.outdoor_air[2], day.gains[2]) = (12.0, 6.0);
    (day.outdoor_air[23], day.gains[23]) = (24.0, 3.0);
    day
}

#[test]
fn the_day_goes_in_straight_lines_from_hour_to_hour_and_over_midnight() {
    let at = |time_of_day_ms| {
        let start = Start {
            time_of_day_ms,
            ..start()
        };
        let plant = Plant::new(params(), a_day_with_corners(), start).unwrap();
        (plant.state().outdoor_air, plant.state().zones[0].gains)
    };
    let minute = 60_000;
    assert_eq!(at(0), (0.0, 0.0));
    assert_eq!(at(60 * minute), (0.0, 0.0));
    assert_eq!(at(75 * minute), (3.0, 1.5));
    assert_eq!(at(120 * minute), (12.0, 6.0));
    assert_eq!(at(150 * minute), (6.0, 3.0));
    assert_eq!(at(23 * 60 * minute), (24.0, 3.0));
    // From 23:00 to the value of midnight.
    assert_eq!(at((23 * 60 + 45) * minute), (6.0, 0.75));
    assert_near(at(DAY_MS - 1).0, 0.0);
}

/// From 23:30 on for two days: the time of day begins again at midnight, and with it both tables.
#[test]
fn a_run_goes_over_midnight_into_the_same_day_again() {
    let begins_at = DAY_MS - 1_800_000;
    let start = Start {
        time_of_day_ms: begins_at,
        ..start()
    };
    let mut plant = Plant::new(params(), a_day_with_corners(), start).unwrap();
    let mut seen = Vec::new();
    let moved = plant.advance_to(2 * DAY_MS, |moment| {
        assert_eq!(
            moment.time_of_day_ms,
            (begins_at + moment.step * 10_000) % 86_400_000
        );
        seen.push((moment.time_of_day_ms, moment.state.outdoor_air));
        StepInput::new(false, Openings::CLOSED, WATER)
    });
    assert_eq!(moved, Ok(()));
    assert_eq!(seen.len(), 2 * 8_640);
    assert_eq!(seen[0], (begins_at, 12.0));
    // Three minutes before midnight, and midnight.
    assert_near(seen[162].1, 1.2);
    assert_eq!(seen[180], (0, 0.0));
    // 02:00 of both days.
    assert_eq!(seen[180 + 720], (7_200_000, 12.0));
    assert_eq!(seen[180 + 720 + 8_640], (7_200_000, 12.0));
    assert_eq!(plant.state().outdoor_air, 12.0);
}

/// The commands come from the state at the beginning of their step, which is the one that could be read after the
/// step before.
#[test]
fn a_step_is_asked_for_with_what_can_be_read_then() {
    let mut plant = Plant::new(params(), steady_day(0.0, 1.0), start()).unwrap();
    for step in 0..50 {
        let (before, mut asked) = (*plant.state(), 0);
        let moved = plant.advance_to((step + 1) * STEP_MS, |moment| {
            asked += 1;
            assert_eq!((moment.step, *moment.state), (step, before));
            changing(&moment, &mut 0.0)
        });
        assert_eq!((moved, asked), (Ok(()), 1));
        assert_ne!(*plant.state(), before);
    }
}

/// A clone and its original go on alike and apart.
#[test]
fn a_clone_goes_on_from_where_its_original_stood() {
    let mut plant = Plant::new(Params::default(), steady_day(0.0, 1.0), start()).unwrap();
    plant
        .advance_to(600_000, |moment| changing(&moment, &mut 0.0))
        .unwrap();
    let mut clone = plant.clone();
    plant
        .advance_to(1_200_000, |moment| changing(&moment, &mut 0.0))
        .unwrap();
    assert_eq!(clone.moment().step, 60);
    assert_ne!(clone.state(), plant.state());
    clone
        .advance_to(1_200_000, |moment| changing(&moment, &mut 0.0))
        .unwrap();
    assert_eq!(clone.state(), plant.state());
}
