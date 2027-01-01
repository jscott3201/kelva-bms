//! The loop of the supply air: what its one output opens, and how it goes on when the economizer changes over.

use kelva_bench_plant::{
    Control, DAY_MS, Day, DayType, Loops, Moment, Params, Pi, Plant, ResetEnd, STEP_MS, State,
    Tuning,
};

use crate::made_up::{self, ByHand, HOUR_MS, assert_near, tuning};

/// A loop that opens 0.1 for each kelvin and adds nothing up, to a setpoint of 15 °C at every outdoor air. So the
/// output is a tenth of the error.
fn by_error_alone() -> Tuning {
    let end = |outdoor_air| ResetEnd {
        outdoor_air,
        supply_air: 15.0,
    };
    Tuning {
        supply_air: Pi {
            gain: 0.1,
            integral_s: 1e9,
        },
        supply_air_reset: [end(0.0), end(20.0)],
        ..tuning()
    }
}

/// The output, and the commands of the heating valve, the outdoor air damper and the cooling valve.
#[track_caller]
fn assert_opened(control: &Control, expected: [f64; 4]) {
    let it = control.commands;
    let is = [
        control.supply_air.output,
        it.heating_valve,
        it.outdoor_damper,
        it.cooling_valve,
    ];
    for (is, expected) in is.into_iter().zip(expected) {
        assert_near(is, expected);
    }
}

const COLD: f64 = 10.0;
const WARM: f64 = 30.0;

/// With idle bands of 0.2, a part begins or ends 0.1 beside 0 and 1. The damper has 0.25 at least, and 0.75 more.
#[test]
fn one_output_opens_heating_then_outdoor_air_then_cooling_and_nothing_in_the_idle_bands() {
    for (outdoor_air, error, expected) in [
        (COLD, -50.0, [-1.0, 1.0, 0.25, 0.0]),
        (COLD, -10.0, [-1.0, 1.0, 0.25, 0.0]),
        // (0.55 - 0.1) / 0.9
        (COLD, -5.5, [-0.55, 0.5, 0.25, 0.0]),
        (COLD, -1.0, [-0.1, 0.0, 0.25, 0.0]),
        (COLD, 0.0, [0.0, 0.0, 0.25, 0.0]),
        (COLD, 1.0, [0.1, 0.0, 0.25, 0.0]),
        // (0.3 - 0.1) / 0.8 = 0.25 of the way: 0.25 + 0.25 x 0.75
        (COLD, 3.0, [0.3, 0.0, 0.4375, 0.0]),
        (COLD, 9.0, [0.9, 0.0, 1.0, 0.0]),
        (COLD, 11.0, [1.1, 0.0, 1.0, 0.0]),
        // (1.55 - 1.1) / 0.9
        (COLD, 15.5, [1.55, 0.0, 1.0, 0.5]),
        (COLD, 20.0, [2.0, 0.0, 1.0, 1.0]),
        (COLD, 50.0, [2.0, 0.0, 1.0, 1.0]),
        // Without the outdoor air cooling begins where that began, and the output ends at 1.
        (WARM, -5.5, [-0.55, 0.5, 0.25, 0.0]),
        (WARM, 1.0, [0.1, 0.0, 0.25, 0.0]),
        (WARM, 5.5, [0.55, 0.0, 0.25, 0.5]),
        (WARM, 10.0, [1.0, 0.0, 0.25, 1.0]),
        (WARM, 50.0, [1.0, 0.0, 0.25, 1.0]),
    ] {
        let mut by_hand = ByHand::new(by_error_alone());
        by_hand.state.outdoor_air = outdoor_air;
        by_hand.state.supply_air = 15.0 + error;
        let control = by_hand.step();
        assert_eq!(control.economizer, outdoor_air == COLD);
        assert_opened(&control, expected);
    }
}

#[test]
fn the_loop_goes_with_the_error_and_adds_it_up() {
    let mut by_hand = ByHand::new(tuning());
    by_hand.state.supply_air = 17.0;
    // 0.1 x 2 K at once, and a tenth of that more in each step of 10 s, of 100 s.
    for expected in [0.22, 0.24, 0.26] {
        assert_near(by_hand.step().supply_air.output, expected);
    }
    // 1 K too cold: 0.06 - 0.01 are left of the sum, and 0.1 goes off at once.
    by_hand.state.supply_air = 14.0;
    assert_near(by_hand.step().supply_air.output, -0.05);
}

#[test]
fn the_setpoint_follows_the_outdoor_air_between_two_ends_and_with_the_fan_off_too() {
    for (outdoor_air, setpoint) in [
        (-10.0, 20.0),
        (0.0, 20.0),
        (5.0, 17.5),
        (20.0, 10.0),
        (35.0, 10.0),
    ] {
        let mut by_hand = ByHand::new(tuning());
        by_hand.state.outdoor_air = outdoor_air;
        for time_of_day_ms in [2 * HOUR_MS, 6 * HOUR_MS, 12 * HOUR_MS] {
            by_hand.time_of_day_ms = time_of_day_ms;
            assert_near(by_hand.step().supply_air_setpoint, setpoint);
        }
    }
}

#[test]
fn outdoor_air_cools_until_it_reads_warmer_than_the_return_air_and_again_below_the_hysteresis() {
    let mut by_hand = ByHand::new(tuning());
    // The return air has 22 °C and the hysteresis is 2 K. Where both read the same, it stays as it was.
    for (outdoor_air, may_cool) in [
        (21.9, true),
        (22.0, true),
        (22.1, false),
        (22.0, false),
        (20.0, false),
        (19.9, true),
        (22.0, true),
    ] {
        by_hand.state.outdoor_air = outdoor_air;
        assert_eq!(by_hand.step().economizer, may_cool, "{outdoor_air}");
    }
}

/// The return air has 22 °C and the hysteresis is 2 K.
#[test]
fn a_reading_that_is_no_number_leaves_the_setpoint_and_the_economizer_as_they_stood() {
    for (outdoor_air, setpoint, may_cool) in [(5.0, 17.5, true), (25.0, 10.0, false)] {
        let mut by_hand = ByHand::new(tuning());
        let numbers = (outdoor_air, by_hand.state.return_air);
        // First one with a number, then the outdoor air without, then the return air, and a number again.
        for (outdoor_air, return_air) in [
            numbers,
            (f64::NAN, numbers.1),
            (numbers.0, f64::NAN),
            (f64::NAN, f64::NAN),
            numbers,
        ] {
            (by_hand.state.outdoor_air, by_hand.state.return_air) = (outdoor_air, return_air);
            // With the fan off, in the morning start, and occupied.
            for time_of_day_ms in [2 * HOUR_MS, 6 * HOUR_MS, 12 * HOUR_MS] {
                by_hand.time_of_day_ms = time_of_day_ms;
                let control = by_hand.step();
                assert_near(control.supply_air_setpoint, setpoint);
                assert_eq!(control.economizer, may_cool, "{outdoor_air} {return_air}");
            }
        }
    }
    // Before any step the one that stands is that of the plant's start, 15 °C at 10 °C outdoors.
    let mut by_hand = ByHand::new(tuning());
    by_hand.state.outdoor_air = f64::NAN;
    let control = by_hand.step();
    assert_near(control.supply_air_setpoint, 15.0);
    assert!(control.economizer);
}

/// Unlike one that is no number, such a reading can be compared: it is past each end of the reset, and warmer or colder
/// than any return air.
#[test]
fn a_reading_of_the_outdoor_air_without_an_end_counts_as_very_hot_or_very_cold() {
    let mut by_hand = ByHand::new(tuning());
    for (outdoor_air, setpoint, may_cool) in [
        (f64::INFINITY, 10.0, false),
        (f64::NEG_INFINITY, 20.0, true),
        (f64::INFINITY, 10.0, false),
    ] {
        by_hand.state.outdoor_air = outdoor_air;
        let control = by_hand.step();
        assert_near(control.supply_air_setpoint, setpoint);
        assert_eq!(control.economizer, may_cool, "{outdoor_air}");
    }
}

/// Without a step before, outdoor air may cool as soon as it does not read warmer, however little colder it is.
#[test]
fn outdoor_air_that_reads_a_little_colder_may_cool_from_the_start() {
    let return_air = made_up::start().zone_temperatures.iter().sum::<f64>() / 5.0;
    for (colder, may_cool) in [(0.5, true), (-0.5, false)] {
        let day = made_up::steady_day(return_air - colder, 0.0);
        let plant = Plant::new(made_up::params(), day, made_up::start()).unwrap();
        let loops = Loops::new(tuning(), 0, &plant).unwrap();
        assert_eq!(loops.control().economizer, may_cool, "{colder}");
    }
}

/// The error stays as it is, so what moves is moved by the changeover alone. It is the same in the middle of the
/// occupancy and in the step in which that begins, and with it a least opening of the damper.
#[test]
fn a_changeover_lands_where_the_cooling_command_is_the_same() {
    for (from, to, error, expected) in [
        // The cooling valve half open, and fully.
        (COLD, WARM, 15.5, [0.55, 0.0, 0.25, 0.5]),
        (COLD, WARM, 20.0, [1.0, 0.0, 0.25, 1.0]),
        // The damper open and the cooling shut: to where cooling begins.
        (COLD, WARM, 10.5, [0.1, 0.0, 0.25, 0.0]),
        (COLD, WARM, 5.0, [0.1, 0.0, 0.25, 0.0]),
        // In the idle band around 0 and below it nothing moves.
        (COLD, WARM, 0.5, [0.05, 0.0, 0.25, 0.0]),
        (COLD, WARM, -5.5, [-0.55, 0.5, 0.25, 0.0]),
        (WARM, COLD, 5.5, [1.55, 0.0, 1.0, 0.5]),
        (WARM, COLD, 10.0, [2.0, 0.0, 1.0, 1.0]),
        (WARM, COLD, 0.5, [0.05, 0.0, 0.25, 0.0]),
        (WARM, COLD, -5.5, [-0.55, 0.5, 0.25, 0.0]),
    ] {
        for hour_before in [7, 12] {
            let mut by_hand = ByHand::new(by_error_alone());
            by_hand.state.supply_air = 15.0 + error;
            by_hand.state.outdoor_air = from;
            by_hand.time_of_day_ms = hour_before * HOUR_MS;
            by_hand.hour();
            by_hand.state.outdoor_air = to;
            by_hand.time_of_day_ms = 12 * HOUR_MS;
            // In the step that changes over, and in the next.
            for _ in 0..2 {
                assert_opened(&by_hand.step(), expected);
            }
        }
    }
}

/// The occupancy begins at 08:00, and with it the least opening goes from 0 to 0.25. The error stays as it is, so what
/// moves is moved by that alone.
#[test]
fn a_new_least_opening_moves_the_damper_no_further_than_it_has_to_and_no_valve() {
    for (outdoor_air, error, stood, expected) in [
        // Below it: (0.2 - 0.1) / 0.8 open. Then at it, above it and fully open.
        (COLD, 2.0, 0.125, [0.1, 0.0, 0.25, 0.0]),
        (COLD, 3.0, 0.25, [0.1, 0.0, 0.25, 0.0]),
        // 0.1 + 0.8 x (0.625 - 0.25) / 0.75
        (COLD, 6.0, 0.625, [0.5, 0.0, 0.625, 0.0]),
        (COLD, 9.0, 1.0, [0.9, 0.0, 1.0, 0.0]),
        // In both idle bands, and at each end of the lower one.
        (COLD, -1.0, 0.0, [-0.1, 0.0, 0.25, 0.0]),
        (COLD, 0.5, 0.0, [0.05, 0.0, 0.25, 0.0]),
        (COLD, 1.0, 0.0, [0.1, 0.0, 0.25, 0.0]),
        (COLD, 10.5, 1.0, [1.05, 0.0, 1.0, 0.0]),
        // With heating open, and with cooling.
        (COLD, -5.5, 0.0, [-0.55, 0.5, 0.25, 0.0]),
        (COLD, 15.5, 1.0, [1.55, 0.0, 1.0, 0.5]),
        // While outdoor air may not cool: idle, heating and cooling.
        (WARM, 0.5, 0.0, [0.05, 0.0, 0.25, 0.0]),
        (WARM, -5.5, 0.0, [-0.55, 0.5, 0.25, 0.0]),
        (WARM, 5.5, 0.0, [0.55, 0.0, 0.25, 0.5]),
    ] {
        let mut by_hand = ByHand::new(by_error_alone());
        by_hand.state.supply_air = 15.0 + error;
        by_hand.state.outdoor_air = outdoor_air;
        by_hand.time_of_day_ms = 8 * HOUR_MS - 1;
        let before = by_hand.hour().commands;
        assert_near(before.outdoor_damper, stood);
        by_hand.time_of_day_ms = 8 * HOUR_MS;
        // In the step in which it begins, and in the next.
        for _ in 0..2 {
            let control = by_hand.step();
            assert_opened(&control, expected);
            let now = control.commands;
            assert_near(now.outdoor_damper, stood.max(0.25));
            assert_near(now.heating_valve, before.heating_valve);
            assert_near(now.cooling_valve, before.cooling_valve);
        }
    }
}

/// A building that is occupied until midnight and starts the morning at once: the fan runs on, and the least opening goes
/// from 0.25 to 0.
#[test]
fn a_least_opening_that_falls_while_the_fan_runs_leaves_an_open_damper_where_it_is() {
    let mut tuning = by_error_alone();
    tuning.hours.morning_start_ms = 0;
    tuning.hours.occupied_until_ms = DAY_MS;
    for (error, stood, expected) in [
        // 0.25 + 0.75 x (0.5 - 0.1) / 0.8, and then 0.1 + 0.8 x 0.625
        (5.0, 0.625, [0.6, 0.0, 0.625, 0.0]),
        (9.0, 1.0, [0.9, 0.0, 1.0, 0.0]),
        // In the lower idle band, and with a valve open, the output stays.
        (0.5, 0.25, [0.05, 0.0, 0.0, 0.0]),
        (-5.5, 0.25, [-0.55, 0.5, 0.0, 0.0]),
        (15.5, 1.0, [1.55, 0.0, 1.0, 0.5]),
    ] {
        let mut by_hand = ByHand::new(tuning);
        by_hand.state.supply_air = 15.0 + error;
        by_hand.time_of_day_ms = DAY_MS - 1;
        assert_near(by_hand.hour().commands.outdoor_damper, stood);
        by_hand.time_of_day_ms = 0;
        for _ in 0..2 {
            assert_opened(&by_hand.step(), expected);
        }
    }
}

/// What the error alone moves the cooling valve in a step, and a hair for the rounding.
fn by_the_error(tuning: &Tuning, before: f64, now: f64) -> f64 {
    let Pi { gain, integral_s } = tuning.supply_air;
    let moved = gain * ((now - before).abs() + now.abs() * 10.0 / integral_s);
    moved / (1.0 - tuning.idle_band / 2.0) + 1e-9
}

/// Outdoor air that is warmer than the return air from about 11:00 to 14:00, on a day with much to cool.
fn a_day_that_changes_over_twice() -> Day {
    let mut day = DayType::Summer.day();
    day.outdoor_air = std::array::from_fn(|hour| {
        let from_noon = (hour as f64 - 12.5).abs();
        if from_noon < 6.0 {
            30.0 - 4.0 * from_noon
        } else {
            6.0
        }
    });
    day
}

#[test]
fn the_cooling_valve_does_not_jump_when_the_economizer_changes_over_in_either_direction() {
    let tuning = Tuning::default();
    let start = DayType::Summer.start(tuning.water);
    let mut plant = Plant::new(Params::default(), a_day_that_changes_over_twice(), start).unwrap();
    let mut loops = Loops::new(tuning, 1, &plant).unwrap();
    let (mut before, mut error_before, mut changes) = (*loops.control(), 0.0, Vec::new());
    let moved = plant.advance_to(DAY_MS * 3 / 4, |moment| {
        let input = loops.input(moment);
        let now = *loops.control();
        let error = loops.readings(moment).supply_air - now.supply_air_setpoint;
        if now.economizer != before.economizer {
            let (from, to) = (before.commands.cooling_valve, now.commands.cooling_valve);
            assert!(from > 0.1, "cooling is open: {from}");
            let most = by_the_error(&tuning, error_before, error);
            assert!(
                (to - from).abs() <= most,
                "{from} to {to}, and {most} at most"
            );
            changes.push(now.economizer);
        }
        (before, error_before) = (now, error);
        input
    });
    assert_eq!((moved, changes), (Ok(()), vec![false, true]));
}

/// A sensor of the outdoor air that reads far too warm for one step, in each step of a morning in which outdoor air
/// alone cools.
#[test]
fn a_changeover_by_a_faulty_sensor_with_the_damper_partly_open_leaves_both_valves_shut() {
    let tuning = Tuning::default();
    let start = DayType::Shoulder.start(tuning.water);
    let mut plant = Plant::new(Params::default(), DayType::Shoulder.day(), start).unwrap();
    let mut loops = Loops::new(tuning, 1, &plant).unwrap();
    let (mut partly_open, mut error_before) = (0, 0.0);
    while plant.moment().time_of_day_ms < 12 * HOUR_MS {
        let before = loops.control().commands;
        if before.cooling_valve == 0.0 && (0.35..0.95).contains(&before.outdoor_damper) {
            let state = State {
                outdoor_air: 45.0,
                ..*plant.state()
            };
            let (mut faulty, moment) = (loops.clone(), plant.moment());
            faulty.input(Moment {
                state: &state,
                ..moment
            });
            let control = faulty.control();
            // The setpoint follows the same sensor, so it is at its warm end.
            let error = faulty.readings(moment).supply_air - 13.0;
            let most = by_the_error(&tuning, error_before, error);
            assert!(!control.economizer);
            assert_eq!(control.commands.heating_valve, 0.0, "{control:?}");
            assert!(control.commands.cooling_valve <= most, "{control:?}");
            partly_open += 1;
        }
        let until_ms = (plant.moment().step + 1) * STEP_MS;
        let moment = plant.moment();
        let supply_air = loops.readings(moment).supply_air;
        plant
            .advance_to(until_ms, |moment| loops.input(moment))
            .unwrap();
        error_before = supply_air - loops.control().supply_air_setpoint;
    }
    assert!(partly_open > 500, "{partly_open}");
}
