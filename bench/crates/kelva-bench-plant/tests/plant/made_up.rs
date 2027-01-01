//! A plant made up for the tests, with round numbers to work out by hand, and no default.

use kelva_bench_plant::{
    CoilParams, Day, Openings, Params, Plant, STEP_MS, Start, State, StepInput, Water, ZoneParams,
};

pub fn zone(
    heat_capacity: f64,
    envelope: f64,
    design_airflow: f64,
    gains_factor: f64,
) -> ZoneParams {
    ZoneParams {
        heat_capacity,
        envelope,
        design_airflow,
        gains_factor,
    }
}

pub fn coil(effectiveness: f64, capacity: f64) -> CoilParams {
    CoilParams {
        effectiveness,
        capacity,
    }
}

/// 800 L/s carry 1 kW for each kelvin. So the five boxes, fully open, carry 0.2, 0.4, 0.6, 0.8 and 1.0 kW/K, and
/// together 3.
///
/// The zones are so heavy that they stay where they start.
pub fn params() -> Params {
    Params {
        air_heat: 0.00125,
        fan_rise: 1.0,
        fan_s: 15.0,
        outdoor_damper_s: 20.0,
        box_damper_s: 30.0,
        valve_s: 10.0,
        coil_s: 40.0,
        heating: coil(0.5, 60.0),
        cooling: coil(0.8, 40.0),
        reheat: coil(0.6, 5.0),
        zones: [160.0, 320.0, 480.0, 640.0, 800.0].map(|airflow| zone(1e9, 0.1, airflow, 1.0)),
    }
}

/// The plant above without a lag anywhere, so that a command, and with it an airflow or an entering air, jumps in one
/// step.
pub fn without_lags() -> Params {
    Params {
        fan_s: 0.0,
        outdoor_damper_s: 0.0,
        box_damper_s: 0.0,
        valve_s: 0.0,
        coil_s: 0.0,
        ..params()
    }
}

/// The same outdoor air and the same gains all day.
pub fn steady_day(outdoor_air: f64, gains: f64) -> Day {
    Day {
        outdoor_air: [outdoor_air; 24],
        gains: [gains; 24],
    }
}

pub const WATER: Water = water(54.5, 4.5);

pub const fn water(hot: f64, chilled: f64) -> Water {
    Water { hot, chilled }
}

/// Midnight, everything off and closed, and five zones that differ.
pub fn start() -> Start {
    Start {
        time_of_day_ms: 0,
        fan: 0.0,
        positions: Openings::CLOSED,
        water: WATER,
        zone_temperatures: [18.0, 20.0, 22.0, 24.0, 26.0],
    }
}

/// Does `steps` inner steps with the same input.
pub fn run(plant: &mut Plant, steps: u64, input: StepInput) -> State {
    let until_ms = (plant.moment().step + steps) * STEP_MS;
    plant.advance_to(until_ms, |_| input).unwrap();
    *plant.state()
}

/// What can be read when the commands have stood for an hour, which is 90 times the longest lag, from everything off
/// and closed.
pub fn settled(params: Params, outdoor_air: f64, commands: Openings, water: Water) -> State {
    let mut plant = Plant::new(params, steady_day(outdoor_air, 0.0), start()).unwrap();
    run(&mut plant, 360, StepInput::new(true, commands, water))
}

/// Within the tolerance of a balance, 0.001 K, which serves for kW and L/s too.
#[track_caller]
pub fn assert_near(is: f64, expected: f64) {
    assert!((is - expected).abs() <= 0.001, "{is}, expected {expected}");
}
