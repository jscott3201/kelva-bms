//! A plant made up for the tests, with round numbers to work out by hand, and no default.

use kelva_bench_plant::{
    CoilParams, Control, Day, Hours, Loops, Moment, NoiseSizes, Openings, Params, Pi, Plant,
    ResetEnd, STEP_MS, Setpoints, Start, State, StepInput, Tuning, Water, ZoneParams,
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

pub const HOUR_MS: u64 = 3_600_000;

pub const QUIET: NoiseSizes = NoiseSizes {
    air: 0.0,
    zone: 0.0,
    airflow: 0.0,
};

/// A tuning with round numbers and no noise. The supply air setpoint is 15 °C at an outdoor air of 10 °C.
pub fn tuning() -> Tuning {
    let pi = |gain, integral_s| Pi { gain, integral_s };
    let pair = |heating, cooling| Setpoints { heating, cooling };
    let reset_end = |outdoor_air, supply_air| ResetEnd {
        outdoor_air,
        supply_air,
    };
    Tuning {
        hours: Hours {
            morning_start_ms: 5 * HOUR_MS,
            occupied_from_ms: 8 * HOUR_MS,
            occupied_until_ms: 18 * HOUR_MS,
        },
        occupied: pair(20.0, 25.0),
        night: pair(15.0, 30.0),
        supply_air_reset: [reset_end(0.0, 20.0), reset_end(20.0, 10.0)],
        supply_air: pi(0.1, 100.0),
        zone_heating: pi(0.25, 200.0),
        zone_cooling: pi(0.5, 100.0),
        flow: pi(0.5, 50.0),
        idle_band: 0.2,
        economizer_hysteresis: 2.0,
        least_outdoor_air: 0.25,
        least_airflow: 0.2,
        heating_airflow: 0.6,
        noise: QUIET,
        water: WATER,
    }
}

/// Loops that are handed each state by the test. No plant answers to what they command.
#[derive(Clone)]
pub struct ByHand {
    pub loops: Loops,
    pub state: State,
    /// What the step before was given, for the overrides of the sensors and for the commands that are served.
    pub given: StepInput,
    pub time_of_day_ms: u64,
    step: u64,
}

impl ByHand {
    /// Noon, the fan at full speed, and nothing to do for any loop: the outdoor air has 10 °C, the supply air its
    /// setpoint of 15 °C, the return air and the zones 22 °C, and each box its least airflow, a fifth of its design.
    pub fn new(tuning: Tuning) -> Self {
        Self::at(tuning, 0)
    }

    /// The same, from a step with another number on, so with other noise.
    pub fn at(tuning: Tuning, step: u64) -> Self {
        let mut start = start();
        start.fan = 1.0;
        let plant = Plant::new(params(), steady_day(10.0, 0.0), start).unwrap();
        let mut state = *plant.state();
        (state.return_air, state.supply_air) = (22.0, 15.0);
        for (zone, of) in state.zones.iter_mut().zip(params().zones) {
            (zone.temperature, zone.airflow) = (22.0, 0.2 * of.design_airflow);
        }
        Self {
            loops: Loops::new(tuning, 0, &plant).unwrap(),
            state,
            given: StepInput::new(true, Openings::CLOSED, WATER),
            time_of_day_ms: 12 * HOUR_MS,
            step,
        }
    }

    /// What the next step is asked for with.
    pub fn moment(&self) -> Moment<'_> {
        Moment {
            state: &self.state,
            given: &self.given,
            step: self.step,
            time_of_day_ms: self.time_of_day_ms,
        }
    }

    /// The next step with the state as it is now.
    pub fn step(&mut self) -> Control {
        self.loops.input(Moment {
            state: &self.state,
            given: &self.given,
            step: self.step,
            time_of_day_ms: self.time_of_day_ms,
        });
        self.step += 1;
        *self.loops.control()
    }

    /// An hour with the state as it is now.
    pub fn hour(&mut self) -> Control {
        for _ in 1..360 {
            self.step();
        }
        self.step()
    }
}
