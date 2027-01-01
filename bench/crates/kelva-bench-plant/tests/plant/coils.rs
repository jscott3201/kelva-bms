//! The two limits of a coil, each from both sides and while what it looks at jumps.

use kelva_bench_plant::{Coil, Limit, Openings, Params, Plant, Start, State, StepInput};

use crate::made_up::{assert_near, params, run, settled, start, steady_day, water, without_lags};

/// Only outdoor air, and every box fully open: 3 kW/K.
const ALL_OUTDOOR: Openings = Openings {
    outdoor_damper: 1.0,
    box_dampers: [1.0; 5],
    ..Openings::CLOSED
};

/// The fan on, and water of 50 °C and 5 °C.
fn on(commands: Openings) -> StepInput {
    StepInput::new(true, commands, water(50.0, 5.0))
}

#[track_caller]
fn assert_coil(coil: &Coil, leaving_air: f64, heat: f64, limit: Limit) {
    assert_near(coil.leaving_air, leaving_air);
    assert_near(coil.heat, heat);
    assert_eq!(coil.limit, limit);
}

#[test]
fn a_heating_coil_gives_its_capacity_and_no_more() {
    let of = |outdoor_air, hot, heating_valve| {
        let commands = Openings {
            heating_valve,
            ..ALL_OUTDOOR
        };
        settled(params(), outdoor_air, commands, water(hot, 5.0)).heating
    };
    // Air of -10 °C and water of 50 °C: 30 K at a fully open valve. 60 kW are 20 K, two thirds of it.
    assert_coil(&of(-10.0, 50.0, 0.0), -10.0, 0.0, Limit::None);
    assert_coil(&of(-10.0, 50.0, 0.66), 9.8, 59.4, Limit::None);
    assert_coil(&of(-10.0, 50.0, 0.67), 10.0, 60.0, Limit::Capacity);
    assert_coil(&of(-10.0, 50.0, 1.0), 10.0, 60.0, Limit::Capacity);
    // Air of 30 °C and "hot" water of -20 °C: -25 K at a fully open valve.
    assert_coil(&of(30.0, -20.0, 0.79), 10.25, -59.25, Limit::None);
    assert_coil(&of(30.0, -20.0, 0.81), 10.0, -60.0, Limit::Capacity);
}

#[test]
fn a_cooling_coil_takes_its_capacity_and_no_more() {
    let of = |outdoor_air, chilled, cooling_valve| {
        let commands = Openings {
            cooling_valve,
            ..ALL_OUTDOOR
        };
        settled(params(), outdoor_air, commands, water(50.0, chilled)).cooling
    };
    // Air of 30 °C and water of 5 °C: -20 K at a fully open valve. 40 kW are 13.3333 K, two thirds of it.
    assert_coil(&of(30.0, 5.0, 0.0), 30.0, 0.0, Limit::None);
    assert_coil(&of(30.0, 5.0, 0.66), 16.8, -39.6, Limit::None);
    assert_coil(&of(30.0, 5.0, 0.67), 16.6667, -40.0, Limit::Capacity);
    assert_coil(&of(30.0, 5.0, 1.0), 16.6667, -40.0, Limit::Capacity);
    // Air of -10 °C and "chilled" water of 30 °C: 32 K at a fully open valve.
    assert_coil(&of(-10.0, 30.0, 0.41), 3.12, 39.36, Limit::None);
    assert_coil(&of(-10.0, 30.0, 0.42), 3.3333, 40.0, Limit::Capacity);
}

#[test]
fn a_reheat_coil_gives_its_capacity_and_no_more() {
    let of = |valve| {
        let commands = Openings {
            reheat_valves: [valve; 5],
            ..ALL_OUTDOOR
        };
        // Supply air of 15 °C with the fan: 0.6 x 35 K = 21 K at a fully open valve.
        settled(params(), 14.0, commands, water(50.0, 5.0)).zones
    };
    // The fifth box carries 1 kW/K and the fourth 0.8, and each coil has its own 5 kW.
    assert_coil(&of(0.0)[4].reheat, 15.0, 0.0, Limit::None);
    assert_coil(&of(0.23)[4].reheat, 19.83, 4.83, Limit::None);
    assert_coil(&of(0.24)[4].reheat, 20.0, 5.0, Limit::Capacity);
    assert_coil(&of(0.24)[3].reheat, 20.04, 4.032, Limit::None);
    assert_coil(&of(1.0)[4].reheat, 20.0, 5.0, Limit::Capacity);
    assert_coil(&of(1.0)[0].reheat, 36.0, 4.2, Limit::None);
}

/// The coil has had 30 K for long at a tenth of the airflow, and the airflow jumps to ten times as much in one step.
#[test]
fn a_coil_keeps_to_its_capacity_while_the_airflow_jumps() {
    let params = Params {
        box_damper_s: 0.0,
        ..params()
    };
    let mut plant = Plant::new(params, steady_day(-10.0, 0.0), start()).unwrap();
    let mut with_boxes_at = |opening, steps| {
        let commands = Openings {
            heating_valve: 1.0,
            box_dampers: [opening; 5],
            ..ALL_OUTDOOR
        };
        run(&mut plant, steps, on(commands)).heating
    };
    // 0.3 kW/K x 30 K.
    assert_coil(&with_boxes_at(0.1, 360), 20.0, 9.0, Limit::None);
    assert_coil(&with_boxes_at(1.0, 1), 10.0, 60.0, Limit::Capacity);
    assert_coil(&with_boxes_at(1.0, 100), 10.0, 60.0, Limit::Capacity);
    // The limit was never in the lag, so the whole rise is there when the airflow has gone.
    assert_coil(&with_boxes_at(0.1, 1), 20.0, 9.0, Limit::None);
}

/// A fully open coil that brings the air all the way to its water, and entering air that jumps toward the water in
/// one step. What is left of the old rise would carry the air past the water.
#[test]
fn air_never_leaves_a_coil_past_its_water_while_the_entering_air_jumps() {
    let mut params = Params {
        outdoor_damper_s: 0.0,
        ..params()
    };
    params.heating.effectiveness = 1.0;
    params.cooling.effectiveness = 1.0;
    let after = |outdoor_air, heating_valve, cooling_valve| {
        let mut plant = Plant::new(params, steady_day(outdoor_air, 0.0), start()).unwrap();
        let mut with_damper_at = |outdoor_damper, steps| {
            let commands = Openings {
                outdoor_damper,
                heating_valve,
                cooling_valve,
                box_dampers: [0.1; 5],
                ..Openings::CLOSED
            };
            run(&mut plant, steps, on(commands))
        };
        [
            with_damper_at(1.0, 360),
            with_damper_at(0.0, 1),
            with_damper_at(1.0, 1),
        ]
    };
    // From -10 °C to 23.3333 °C of return air, at 0.3 kW/K: the rise of 60 K goes to
    // 60 + 0.2 x (26.6667 - 60) = 53.3333 K, and 26.6667 K are left to the water.
    let [cold, jumped, back]: [State; 3] = after(-10.0, 1.0, 0.0);
    assert_coil(&cold.heating, 50.0, 18.0, Limit::None);
    assert_coil(&jumped.heating, 50.0, 8.0, Limit::Water);
    assert_eq!(jumped.heating.leaving_air, 50.0);
    // 53.3333 + 0.2 x (60 - 53.3333) = 54.6667 K from -10 °C.
    assert_coil(&back.heating, 44.6667, 16.4, Limit::None);
    // From 40 °C to 23.3333 °C: 18.3333 K are left to the water.
    let [warm, jumped, _]: [State; 3] = after(40.0, 0.0, 1.0);
    assert_coil(&warm.cooling, 5.0, -10.5, Limit::None);
    assert_coil(&jumped.cooling, 5.0, -5.5, Limit::Water);
    assert_eq!(jumped.cooling.leaving_air, 5.0);
}

/// Water that goes to the other side of the air in one step: what is left of the old rise would still move the air
/// away from it.
#[test]
fn a_coil_never_moves_the_air_away_from_its_water() {
    let mut plant = Plant::new(params(), steady_day(24.5, 0.0), start()).unwrap();
    let mut with_chilled_water = |chilled, steps| {
        let commands = Openings {
            cooling_valve: 0.5,
            ..ALL_OUTDOOR
        };
        let input = StepInput::new(true, commands, water(50.0, chilled));
        run(&mut plant, steps, input).cooling
    };
    // 0.8 x 0.5 x -20 K, and then toward +8 K: -4.8, -2.24, -0.192 and 1.4464 K.
    assert_coil(&with_chilled_water(4.5, 360), 16.5, -24.0, Limit::None);
    for _ in 0..3 {
        let coil = with_chilled_water(44.5, 1);
        assert_coil(&coil, 24.5, 0.0, Limit::Water);
        assert_eq!((coil.leaving_air, coil.heat), (24.5, 0.0));
    }
    assert_coil(&with_chilled_water(44.5, 1), 25.9464, 4.3392, Limit::None);
}

/// With both limits past, the nearer one holds.
#[test]
fn of_two_limits_the_tighter_one_is_named() {
    let of = |capacity| {
        let mut params = without_lags();
        // No lag but in the coil: its old rise of 60 K stays for the most part.
        params.coil_s = 1e6;
        params.heating.effectiveness = 1.0;
        params.heating.capacity = capacity;
        let positions = Openings {
            heating_valve: 1.0,
            ..ALL_OUTDOOR
        };
        let start = Start {
            fan: 1.0,
            positions,
            water: water(50.0, 5.0),
            ..start()
        };
        let mut plant = Plant::new(params, steady_day(-10.0, 0.0), start).unwrap();
        // The entering air jumps to 23.3333 °C: 26.6667 K are left, which are 80 kW at 3 kW/K.
        let commands = Openings {
            outdoor_damper: 0.0,
            ..positions
        };
        run(&mut plant, 1, on(commands)).heating
    };
    assert_coil(&of(75.0), 48.3333, 75.0, Limit::Capacity);
    assert_coil(&of(85.0), 50.0, 80.0, Limit::Water);
}
