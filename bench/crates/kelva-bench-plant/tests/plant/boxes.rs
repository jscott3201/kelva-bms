//! The loops of a zone and its box, and how each loop leaves the end of its output.

use kelva_bench_plant::{Control, Pi, State, Tuning};

use crate::made_up::{ByHand, assert_near, tuning};

/// The five boxes have 160, 320, 480, 640 and 800 L/s, and each reads a fifth of that, its least airflow.
#[test]
fn the_heating_loop_opens_the_reheat_valve_and_either_loop_raises_the_airflow() {
    let mut by_hand = ByHand::new(tuning());
    // 1 K too cold, nothing to do, 1 K too warm, and at both setpoints.
    for (zone, temperature) in by_hand
        .state
        .zones
        .iter_mut()
        .zip([19.0, 22.0, 26.0, 20.0, 25.0])
    {
        zone.temperature = temperature;
    }
    let control = by_hand.step();
    let assert_zone = |i: usize, [heating, cooling, airflow, damper]: [f64; 4]| {
        let zone = &control.zones[i];
        assert_near(zone.heating.output, heating);
        assert_near(control.commands.reheat_valves[i], heating);
        assert_near(zone.cooling.output, cooling);
        assert_near(zone.airflow_setpoint, airflow);
        assert_near(control.commands.box_dampers[i], damper);
    };
    // 0.25 and a twentieth of it. Airflow: 0.2 + 0.2625 x (0.6 - 0.2) = 0.305 of 160. Damper: 0.305, and for the
    // 0.105 that are missing 0.5 x 0.105 and a fifth of it.
    assert_zone(0, [0.2625, 0.0, 48.8, 0.368]);
    assert_zone(1, [0.0, 0.0, 64.0, 0.2]);
    // 0.5 and a tenth of it. Airflow: 0.2 + 0.55 x (1 - 0.2) = 0.64 of 480. Damper: 0.64 + 0.5 x 0.44 x 1.2.
    assert_zone(2, [0.0, 0.55, 307.2, 0.904]);
    assert_zone(3, [0.0, 0.0, 128.0, 0.2]);
    assert_zone(4, [0.0, 0.0, 160.0, 0.2]);
}

/// A heating loop that nearly only adds up still has most of its output when the zone is too warm already.
#[test]
fn while_both_loops_of_a_zone_stand_open_the_larger_airflow_is_asked_for() {
    let slow = Pi {
        gain: 0.01,
        integral_s: 10.0,
    };
    let asked_at = |temperature| {
        let mut by_hand = ByHand::new(Tuning {
            zone_heating: slow,
            ..tuning()
        });
        by_hand.state.zones[0].temperature = 15.0;
        assert_eq!(by_hand.hour().zones[0].heating.output, 1.0);
        by_hand.state.zones[0].temperature = temperature;
        by_hand.step().zones[0].airflow_setpoint / 160.0
    };
    // Cooling asks for 0.2 + 0.8 x 0.5 x 1.1 x 0.2 K = 0.288, and heating for 0.2 + 0.4 x (1 - 2 x 0.052) = 0.5584.
    assert_near(asked_at(25.2), 0.5584);
    // Cooling asks for 0.2 + 0.8 x 0.55 = 0.64, and heating for 0.2 + 0.4 x (1 - 2 x 0.06) = 0.552.
    assert_near(asked_at(26.0), 0.64);
}

#[test]
fn a_box_without_air_opens_its_damper_and_asks_for_no_more_than_before() {
    let mut by_hand = ByHand::new(tuning());
    for zone in &mut by_hand.state.zones {
        zone.airflow = 0.0;
    }
    let control = by_hand.hour();
    assert_eq!(control.commands.box_dampers, [1.0; 5]);
    for (zone, design) in control
        .zones
        .iter()
        .zip([160.0, 320.0, 480.0, 640.0, 800.0])
    {
        assert_near(zone.airflow_setpoint, 0.2 * design);
    }
}

/// The plant gives no such reading. A loop that gets one all the same opens and shuts nothing because of it.
#[test]
fn a_loop_whose_reading_is_no_number_stays_where_its_integral_stands() {
    for no_number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut by_hand = ByHand::new(tuning());
        let state = &mut by_hand.state;
        state.supply_air = 13.0;
        (state.zones[0].temperature, state.zones[1].temperature) = (19.0, 26.0);
        state.zones[1].airflow = 32.0;
        let before = by_hand.hour();
        let state = &mut by_hand.state;
        state.supply_air = no_number;
        for zone in &mut state.zones {
            (zone.temperature, zone.airflow) = (no_number, no_number);
        }
        let now = by_hand.step();
        let loops = |it: &Control| {
            let [cold, warm, ..] = it.zones;
            [it.supply_air, cold.heating, warm.cooling]
        };
        for (before, now) in loops(&before).iter().zip(loops(&now)) {
            assert!(before.integral.abs() > 0.5, "{before:?}");
            assert_eq!([now.output, now.integral], [before.integral; 2]);
        }
    }
}

type Case = (
    &'static str,
    fn(&mut State, f64),
    [f64; 2],
    fn(&Control) -> f64,
    f64,
);

/// Each loop at each of its ends for an hour with a large error, and then with a small one the other way.
#[test]
fn a_loop_that_was_at_an_end_for_an_hour_leaves_it_within_a_minute_once_its_error_turns() {
    let supply_air = |state: &mut State, value| state.supply_air = value;
    let temperature = |state: &mut State, value| state.zones[1].temperature = value;
    let airflow = |state: &mut State, value| state.zones[1].airflow = value;
    let cases: [Case; 8] = [
        (
            "cooling open",
            supply_air,
            [40.0, 14.9],
            |it| it.supply_air.output,
            2.0,
        ),
        (
            "heating open",
            supply_air,
            [-10.0, 15.1],
            |it| it.supply_air.output,
            -1.0,
        ),
        (
            "reheat open",
            temperature,
            [5.0, 20.1],
            |it| it.zones[1].heating.output,
            1.0,
        ),
        (
            "reheat shut",
            temperature,
            [35.0, 19.9],
            |it| it.zones[1].heating.output,
            0.0,
        ),
        (
            "zone cooled",
            temperature,
            [40.0, 24.9],
            |it| it.zones[1].cooling.output,
            1.0,
        ),
        (
            "zone not cooled",
            temperature,
            [5.0, 25.1],
            |it| it.zones[1].cooling.output,
            0.0,
        ),
        (
            "damper open",
            airflow,
            [0.0, 65.0],
            |it| it.commands.box_dampers[1],
            1.0,
        ),
        (
            "damper shut",
            airflow,
            [900.0, 63.0],
            |it| it.commands.box_dampers[1],
            0.0,
        ),
    ];
    for (name, set, [far, turned], output, end) in cases {
        let mut by_hand = ByHand::new(tuning());
        set(&mut by_hand.state, far);
        assert_eq!(output(&by_hand.hour()), end, "{name}");
        set(&mut by_hand.state, turned);
        let left = (0..6).any(|_| output(&by_hand.step()) != end);
        assert!(left, "{name}");
    }
}
