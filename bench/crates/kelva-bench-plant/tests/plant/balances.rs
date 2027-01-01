//! The balances of the air against values worked out by hand, with every command pinned and the lags run out.

use kelva_bench_plant::{Openings, Params, Plant, Start, State};

use crate::made_up::{WATER, assert_near, params, settled, start, steady_day, water};

/// Five boxes at five openings. Their airflows are 160, 160, 120, 480 and 0 L/s, together 920, and carry 1.15 kW/K.
const BOXES: [f64; 5] = [1.0, 0.5, 0.25, 0.75, 0.0];

/// The mean of 18, 20, 22, 24 and 26 °C with these airflows:
/// (160 x 18 + 160 x 20 + 120 x 22 + 480 x 24 + 0 x 26) / 920 = 20,240 / 920 = 22. The plain mean is 22 too, so
/// `return_air_follows_the_boxes` has other openings.
const RETURN_AIR: f64 = 22.0;

#[test]
fn return_air_follows_the_boxes() {
    let of = |box_dampers| {
        let commands = Openings {
            box_dampers,
            ..Openings::CLOSED
        };
        settled(params(), 0.0, commands, WATER).return_air
    };
    // (160 x 18 + 320 x 20 + 480 x 22 + 640 x 24 + 800 x 26) / 2,400 = 56,000 / 2,400
    assert_near(of([1.0; 5]), 23.3333);
    assert_near(of([0.0, 0.0, 0.0, 0.0, 1.0]), 26.0);
    // (160 x 18 + 32 x 20) / 192 = 3,520 / 192
    assert_near(of([1.0, 0.1, 0.0, 0.0, 0.0]), 18.3333);
    assert_near(of(BOXES), RETURN_AIR);
}

#[test]
fn mixed_air_lies_between_return_and_outdoor_air_where_the_damper_stands() {
    let of = |outdoor_damper| {
        let commands = Openings {
            outdoor_damper,
            box_dampers: BOXES,
            ..Openings::CLOSED
        };
        settled(params(), -8.0, commands, WATER).mixed_air
    };
    assert_near(of(0.0), RETURN_AIR);
    // 0.25 x -8 + 0.75 x 22
    assert_near(of(0.25), 14.5);
    assert_near(of(1.0), -8.0);
}

/// 14.5 °C mixed air, as above, and hot water of 54.5 °C: 40 K between them.
fn winter() -> Openings {
    Openings {
        outdoor_damper: 0.25,
        heating_valve: 0.5,
        cooling_valve: 0.0,
        box_dampers: BOXES,
        reheat_valves: [0.5, 0.0, 1.0, 0.25, 1.0],
    }
}

fn assert_winter(state: &State) {
    assert_near(state.mixed_air, 14.5);
    // 0.5 x 0.5 x 40 K = 10 K, which is 11.5 kW at 1.15 kW/K.
    assert_near(state.heating.leaving_air, 24.5);
    assert_near(state.heating.heat, 11.5);
    assert_near(state.cooling.leaving_air, 24.5);
    assert_near(state.cooling.heat, 0.0);
    // 1 K of the fan.
    assert_near(state.supply_air, 25.5);
    assert_near(state.fan_heat, 1.15);
    // 29 K to the water. 0.6 x 29 K = 17.4 K at a fully open valve. The boxes carry 0.2, 0.2, 0.15, 0.6 and 0 kW/K.
    let expected = [
        (160.0, 34.2, 1.74),
        (160.0, 25.5, 0.0),
        (120.0, 42.9, 2.61),
        (480.0, 29.85, 2.61),
        (0.0, 42.9, 0.0),
    ];
    for (zone, (airflow, discharge_air, heat)) in state.zones.iter().zip(expected) {
        assert_near(zone.airflow, airflow);
        assert_near(zone.reheat.leaving_air, discharge_air);
        assert_near(zone.reheat.heat, heat);
    }
    assert_near(state.airflow, 920.0);
}

#[test]
fn heated_supply_and_discharge_air_follow_valves_water_and_entering_air() {
    assert_winter(&settled(params(), -8.0, winter(), WATER));
}

#[test]
fn cooled_and_supply_air_follow_valve_water_and_entering_air() {
    let commands = Openings {
        outdoor_damper: 0.25,
        cooling_valve: 0.5,
        box_dampers: BOXES,
        ..Openings::CLOSED
    };
    let state = settled(params(), 32.0, commands, WATER);
    // 0.25 x 32 + 0.75 x 22, and 20 K above the water.
    assert_near(state.mixed_air, 24.5);
    // 0.8 x 0.5 x -20 K = -8 K, at 1.15 kW/K.
    assert_near(state.cooling.leaving_air, 16.5);
    assert_near(state.cooling.heat, -9.2);
    assert_near(state.supply_air, 17.5);
}

/// The heating coil comes first: the cooling coil takes what it gives.
#[test]
fn with_both_coils_open_the_cooling_coil_gets_heated_air() {
    let commands = Openings {
        cooling_valve: 1.0,
        ..winter()
    };
    let state = settled(params(), -8.0, commands, WATER);
    assert_near(state.heating.leaving_air, 24.5);
    // 0.8 x (4.5 - 24.5) = -16 K, at 1.15 kW/K.
    assert_near(state.cooling.leaving_air, 8.5);
    assert_near(state.cooling.heat, -18.4);
}

/// Each coil moves the air toward its water, whichever of the two is warmer.
#[test]
fn chilled_water_warmer_than_the_air_warms_it_and_hot_water_colder_cools_it() {
    let commands = Openings {
        cooling_valve: 0.5,
        ..winter()
    };
    let state = settled(params(), -8.0, commands, water(-5.5, 29.5));
    // 0.5 x 0.5 x (-5.5 - 14.5) = -5 K, at 1.15 kW/K.
    assert_near(state.heating.leaving_air, 9.5);
    assert_near(state.heating.heat, -5.75);
    // 0.8 x 0.5 x (29.5 - 9.5) = 8 K.
    assert_near(state.cooling.leaving_air, 17.5);
    assert_near(state.cooling.heat, 9.2);
    // Supply air of 18.5 °C: 0.6 x 0.5 x (-5.5 - 18.5) = -7.2 K, at 0.2 kW/K.
    assert_near(state.zones[0].reheat.leaving_air, 11.3);
    assert_near(state.zones[0].reheat.heat, -1.44);
}

/// The fan gives its rise and its air in proportion to its state.
#[test]
fn half_a_fan_moves_half_the_air_and_warms_it_half_as_much() {
    let start = Start {
        fan: 0.5,
        positions: winter(),
        ..start()
    };
    let plant = Plant::new(params(), steady_day(-8.0, 0.0), start).unwrap();
    let state = plant.state();
    assert_near(state.airflow, 460.0);
    // The coils bring the air as far at every airflow.
    assert_near(state.supply_air, 25.0);
    // 0.575 kW/K x 0.5 K, and 0.575 kW/K x 10 K.
    assert_near(state.fan_heat, 0.2875);
    assert_near(state.heating.heat, 5.75);
}

#[test]
fn every_value_is_balanced_before_the_first_step() {
    let start = Start {
        fan: 1.0,
        positions: winter(),
        ..start()
    };
    let plant = Plant::new(params(), steady_day(-8.0, 2.5), start).unwrap();
    assert_winter(plant.state());
    assert_eq!(plant.state().positions, winter());
    assert_eq!(plant.state().outdoor_air, -8.0);
    assert!(plant.state().zones.iter().all(|zone| zone.gains == 2.5));
}

/// The zones that the plant comes with are five different ones, in everything that the weights and the balances go by.
#[test]
fn no_two_default_zones_are_alike() {
    let zones = Params::default().zones;
    for (i, one) in zones.iter().enumerate() {
        for other in &zones[i + 1..] {
            assert_ne!(one.heat_capacity, other.heat_capacity);
            assert_ne!(one.envelope, other.envelope);
            assert_ne!(one.design_airflow, other.design_airflow);
            assert_ne!(one.gains_factor, other.gains_factor);
        }
    }
    let start = Start {
        fan: 1.0,
        positions: winter(),
        ..start()
    };
    assert!(Plant::new(Params::default(), steady_day(-8.0, 2.0), start).is_ok());
}
