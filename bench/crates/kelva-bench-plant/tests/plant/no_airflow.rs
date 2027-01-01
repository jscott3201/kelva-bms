//! No airflow: a fan that stands, boxes that are closed, and how the return air gets from one to the other.

use kelva_bench_plant::{Openings, Params, Plant, STEP_MS, Start, State, StepInput};

use crate::made_up::{WATER, assert_near, params, run, start, steady_day};
use crate::readable::assert_finite;

/// Every valve fully open, so that each coil is asked for all it has.
const VALVES_OPEN: Openings = Openings {
    outdoor_damper: 0.5,
    heating_valve: 1.0,
    cooling_valve: 1.0,
    box_dampers: [0.0; 5],
    reheat_valves: [1.0; 5],
};

/// Runs for a day from `start`, looks at every step, and gives the last one.
fn a_day(start: Start, input: StepInput) -> State {
    let mut plant = Plant::new(Params::default(), steady_day(-5.0, 1.0), start).unwrap();
    assert_finite(plant.state());
    for _ in 0..8_640 {
        assert_finite(&run(&mut plant, 1, input));
    }
    *plant.state()
}

/// No air, so no heat from any coil or from the fan. The zones have only gains and envelope.
#[track_caller]
fn assert_still(state: &State) {
    assert!(state.airflow < 1e-9, "{state:?}");
    let coils = [state.heating, state.cooling];
    let reheat = state.zones.iter().map(|zone| zone.reheat);
    let heat: f64 = coils
        .into_iter()
        .chain(reheat)
        .map(|coil| coil.heat.abs())
        .sum();
    assert!(heat + state.fan_heat < 1e-9, "{state:?}");
}

#[test]
fn a_fan_that_is_off_moves_no_air_through_open_boxes() {
    let open = Openings {
        box_dampers: [1.0; 5],
        ..VALVES_OPEN
    };
    let state = a_day(start(), StepInput::new(false, open, WATER));
    assert_still(&state);
    assert_eq!((state.fan, state.airflow), (0.0, 0.0));
    // The weights go by the dampers alone, so return air is that of open boxes.
    let weighted = |weight: fn(f64, f64) -> f64| {
        let zones = state.zones.iter().zip(Params::default().zones);
        zones
            .map(|(zone, of)| weight(of.design_airflow, zone.temperature))
            .sum::<f64>()
    };
    assert_near(
        state.return_air,
        weighted(|flow, t| flow * t) / weighted(|flow, _| flow),
    );
}

#[test]
fn a_fan_that_runs_moves_no_air_through_closed_boxes() {
    let state = a_day(start(), StepInput::new(true, VALVES_OPEN, WATER));
    assert_still(&state);
    assert!(state.fan_status());
}

#[test]
fn a_fan_that_is_off_and_closed_boxes_leave_every_value_finite() {
    assert_still(&a_day(start(), StepInput::new(false, VALVES_OPEN, WATER)));
}

/// The state of a fan that stops comes nearer to 0 for the whole day.
#[test]
fn a_fan_that_stopped_leaves_every_value_finite() {
    let running = Start {
        fan: 1.0,
        positions: Openings {
            box_dampers: [1.0; 5],
            ..VALVES_OPEN
        },
        ..start()
    };
    let state = a_day(running, StepInput::new(false, running.positions, WATER));
    assert_still(&state);
    assert!(!state.fan_status());
}

/// Boxes that stood at five different openings and close. The two warm zones had most of the air, so the return air
/// has 2.9 K to go to the plain mean, of the 8 K between the warmest and the coldest zone.
fn boxes_that_closed(params: Params) -> Plant {
    let positions = Openings {
        box_dampers: [0.05, 0.1, 0.2, 0.6, 1.0],
        ..Openings::CLOSED
    };
    let start = Start {
        fan: 1.0,
        positions,
        ..start()
    };
    Plant::new(params, steady_day(-5.0, 1.0), start).unwrap()
}

fn plain_mean(state: &State) -> f64 {
    state.zones.iter().map(|zone| zone.temperature).sum::<f64>() / 5.0
}

#[test]
fn return_air_is_the_plain_mean_of_the_zones_while_every_box_stays_closed_for_three_days() {
    let mut plant = boxes_that_closed(Params::default());
    let all_off = StepInput::new(false, Openings::CLOSED, WATER);
    run(&mut plant, 360, all_off);
    for _ in 360..3 * 8_640 {
        let state = run(&mut plant, 1, all_off);
        assert!(
            (state.return_air - plain_mean(&state)).abs() < 0.001,
            "{state:?}"
        );
        assert_finite(&state);
    }
    assert_eq!(plant.moment().step * STEP_MS, 3 * 24 * 3_600_000);
    // The zones are apart to the end, so the mean is one of five temperatures and not of one.
    let zones = plant.state().zones.map(|zone| zone.temperature);
    assert!(
        zones.iter().any(|one| (one - zones[0]).abs() > 1.0),
        "{zones:?}"
    );
}

#[test]
fn return_air_goes_over_to_the_plain_mean_without_a_jump() {
    for box_damper_s in [Params::default().box_damper_s, 10.0] {
        let params = Params {
            box_damper_s,
            ..params()
        };
        let mut plant = boxes_that_closed(params);
        let mut before = *plant.state();
        // (8 x 18 + 32 x 20 + 96 x 22 + 384 x 24 + 800 x 26) / 1,320 = 32,912 / 1,320
        assert_near(before.return_air, 24.9333);
        for _ in 0..360 {
            let state = run(
                &mut plant,
                1,
                StepInput::new(false, Openings::CLOSED, WATER),
            );
            let change = (state.return_air - before.return_air).abs();
            assert!(change < (26.0 - 18.0) / 5.0, "{change} K in one step");
            before = state;
        }
        assert_near(before.return_air, 22.0);
    }
}
