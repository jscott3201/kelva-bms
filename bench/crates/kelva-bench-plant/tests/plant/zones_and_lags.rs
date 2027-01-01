//! The heat balance of a zone, and how fast each part follows its command.

use kelva_bench_plant::{FAN_MOST_S, Openings, Params, Plant, Start, StepInput};

use crate::made_up::{
    WATER, assert_near, params, run, start, steady_day, water, without_lags, zone,
};

/// Zones that are light enough to settle: the slowest in 20 minutes.
fn light_zones() -> Params {
    let mut params = params();
    params.zones = [
        zone(300.0, 0.05, 160.0, 1.0),
        zone(300.0, 0.10, 320.0, 1.5),
        zone(300.0, 0.15, 480.0, 2.0),
        zone(300.0, 0.20, 640.0, 2.5),
        zone(300.0, 0.25, 800.0, 3.0),
    ];
    params
}

/// Outdoor air of 10 °C alone, and 1 K of the fan: supply air of 11 °C.
const ALL_OUTDOOR: Openings = Openings {
    outdoor_damper: 1.0,
    box_dampers: [1.0; 5],
    ..Openings::CLOSED
};

#[test]
fn each_zone_settles_where_gains_envelope_and_supply_air_are_balanced() {
    let mut plant = Plant::new(light_zones(), steady_day(10.0, 2.0), start()).unwrap();
    let state = run(
        &mut plant,
        12 * 360,
        StepInput::new(true, ALL_OUTDOOR, WATER),
    );
    // (gains + envelope x 10 °C + carried x 11 °C) / (envelope + carried), with 0.2 to 1.0 kW/K carried:
    // (2 + 0.5 + 2.2) / 0.25, (3 + 1 + 4.4) / 0.5, (4 + 1.5 + 6.6) / 0.75, (5 + 2 + 8.8) / 1 and (6 + 2.5 + 11) / 1.25
    let expected = [18.8, 16.8, 16.1333, 15.8, 15.6];
    for ((zone, expected), gains) in state
        .zones
        .iter()
        .zip(expected)
        .zip([2.0, 3.0, 4.0, 5.0, 6.0])
    {
        assert_near(zone.temperature, expected);
        assert_near(zone.gains, gains);
    }
    // (0.2 x 18.8 + 0.4 x 16.8 + 0.6 x 16.1333 + 0.8 x 15.8 + 1 x 15.6) / 3 = 48.4 / 3
    assert_near(state.return_air, 16.1333);

    // The fifth reheat coil gives its 5 kW: 5 / 1.25 = 4 K more, and nothing to its neighbours.
    let commands = Openings {
        reheat_valves: [0.0, 0.0, 0.0, 0.0, 1.0],
        ..ALL_OUTDOOR
    };
    let state = run(&mut plant, 12 * 360, StepInput::new(true, commands, WATER));
    assert_near(state.zones[4].temperature, 19.6);
    assert_near(state.zones[3].temperature, 15.8);
}

#[test]
fn a_zone_takes_in_one_step_the_heat_that_stood_at_its_beginning() {
    let mut params = light_zones();
    params.zones[0].heat_capacity = 297.5;
    let start = Start {
        fan: 1.0,
        positions: ALL_OUTDOOR,
        zone_temperatures: [20.0; 5],
        ..start()
    };
    let mut plant = Plant::new(params, steady_day(10.0, 2.0), start).unwrap();
    // The commands change everything, and reach the zone in the step after this one.
    let state = run(
        &mut plant,
        1,
        StepInput::new(false, Openings::CLOSED, WATER),
    );
    // 2 kW of gains, 0.05 x (10 - 20) and 0.2 x (11 - 20): -0.3 kW for 10 s, over 297.5 + 10 x (0.05 + 0.2) = 300 kJ/K.
    assert!(
        (state.zones[0].temperature - 19.99).abs() < 1e-9,
        "{state:?}"
    );
}

/// An explicit step would swing far past the balance here, and grow.
#[test]
fn a_zone_as_light_as_it_can_be_goes_to_its_balance_and_not_past_it() {
    let mut params = light_zones();
    for zone in &mut params.zones {
        zone.heat_capacity = 1e-9;
    }
    let mut plant = Plant::new(params, steady_day(10.0, 2.0), start()).unwrap();
    run(&mut plant, 100, StepInput::new(true, ALL_OUTDOOR, WATER));
    let state = run(&mut plant, 1, StepInput::new(true, ALL_OUTDOOR, WATER));
    assert_near(state.zones[0].temperature, 18.8);
    assert_near(state.zones[4].temperature, 15.6);
}

#[test]
fn every_actuator_and_the_fan_go_toward_their_commands_each_with_its_own_lag() {
    let params = Params {
        valve_s: 30.0,
        box_damper_s: 40.0,
        ..params()
    };
    let mut plant = Plant::new(params, steady_day(10.0, 0.0), start()).unwrap();
    let commands = Openings {
        outdoor_damper: 1.0,
        heating_valve: 0.8,
        cooling_valve: 0.4,
        box_dampers: [1.0, 0.8, 0.6, 0.4, 0.2],
        reheat_valves: [0.2, 0.4, 0.6, 0.8, 1.0],
    };
    // 10 s of 15 + 10, 20 + 10, 30 + 10 and 40 + 10 s: two fifths, a third, a quarter and a fifth of the way.
    let first = run(&mut plant, 1, StepInput::new(true, commands, WATER));
    assert_near(first.fan, 0.4);
    assert_near(first.positions.outdoor_damper, 0.3333);
    assert_near(first.positions.heating_valve, 0.2);
    assert_near(first.positions.cooling_valve, 0.1);
    for (is, expected) in first
        .positions
        .box_dampers
        .iter()
        .zip([0.2, 0.16, 0.12, 0.08, 0.04])
    {
        assert_near(*is, expected);
    }
    for (is, expected) in first
        .positions
        .reheat_valves
        .iter()
        .zip([0.05, 0.1, 0.15, 0.2, 0.25])
    {
        assert_near(*is, expected);
    }
    let second = run(&mut plant, 1, StepInput::new(true, commands, WATER));
    assert_near(second.fan, 0.64);
    assert_near(second.positions.outdoor_damper, 0.5556);
    assert_near(second.positions.heating_valve, 0.35);
    assert_near(second.positions.box_dampers[0], 0.36);
    // Back to closed by the same law.
    let third = run(
        &mut plant,
        1,
        StepInput::new(false, Openings::CLOSED, WATER),
    );
    assert_near(third.fan, 0.384);
    assert_near(third.positions.outdoor_damper, 0.3704);
    assert_near(third.positions.reheat_valves[4], 0.3281);
}

#[test]
fn the_rise_of_a_coil_follows_its_water_with_a_lag() {
    let positions = Openings {
        heating_valve: 1.0,
        ..ALL_OUTDOOR
    };
    let water = |hot| water(hot, 4.5);
    let start = Start {
        fan: 1.0,
        positions,
        water: water(50.0),
        ..start()
    };
    let mut plant = Plant::new(params(), steady_day(10.0, 0.0), start).unwrap();
    assert_near(plant.state().heating.leaving_air, 30.0);
    // 0.5 x 40 K, and toward 0.5 x 20 K a fifth of the way in each step: 18 K and 16.4 K.
    let state = run(&mut plant, 1, StepInput::new(true, positions, water(30.0)));
    assert_near(state.heating.leaving_air, 28.0);
    let state = run(&mut plant, 1, StepInput::new(true, positions, water(30.0)));
    assert_near(state.heating.leaving_air, 26.4);
}

/// The shortest lag is none.
#[test]
fn without_a_time_constant_everything_is_at_its_command_after_one_step() {
    let mut plant = Plant::new(without_lags(), steady_day(10.0, 0.0), start()).unwrap();
    let commands = Openings {
        outdoor_damper: 1.0,
        heating_valve: 0.3,
        cooling_valve: 0.0,
        box_dampers: [0.1, 0.3, 0.5, 0.7, 0.9],
        reheat_valves: [0.9, 0.7, 0.5, 0.3, 0.1],
    };
    let input = StepInput::new(true, commands, water(50.0, 5.0));
    let first = run(&mut plant, 1, input);
    assert_eq!((first.fan, first.positions), (1.0, commands));
    // 0.5 x 0.3 x 40 K.
    assert_near(first.heating.leaving_air, 16.0);
    let second = run(&mut plant, 1, input);
    assert_near(second.supply_air, first.supply_air);
    let closed = run(
        &mut plant,
        1,
        StepInput::new(false, Openings::CLOSED, WATER),
    );
    assert_eq!((closed.fan, closed.positions), (0.0, Openings::CLOSED));
    assert_eq!(closed.airflow, 0.0);
}

#[test]
fn the_slowest_fan_changes_its_status_within_the_second_inner_step() {
    let params = Params {
        fan_s: FAN_MOST_S,
        ..params()
    };
    let mut plant = Plant::new(params, steady_day(10.0, 0.0), start()).unwrap();
    let mut status_after = |fan, steps| {
        let input = StepInput::new(fan, Openings::CLOSED, WATER);
        let state = run(&mut plant, steps, input);
        (state.fan_status(), (state.fan * 1e4) as u64)
    };
    assert_eq!(status_after(true, 1), (false, 3333));
    assert_eq!(status_after(true, 1), (true, 5555));
    assert_eq!(status_after(true, 360), (true, 9999));
    assert_eq!(status_after(false, 1), (true, 6666));
    assert_eq!(status_after(false, 1), (false, 4444));
}

/// The status is on from half of the state, the half included.
#[test]
fn the_fan_reads_as_running_from_half_of_its_state() {
    let status = |fan| {
        let start = Start { fan, ..start() };
        let plant = Plant::new(params(), steady_day(10.0, 0.0), start).unwrap();
        plant.state().fan_status()
    };
    assert!(!status(0.499_999));
    assert!(status(0.5));
}
