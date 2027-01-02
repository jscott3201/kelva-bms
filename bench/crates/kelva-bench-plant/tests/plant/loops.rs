//! The loops as a whole: their first step, a step that is asked for twice, and whatever they read.

use kelva_bench_plant::{
    AdvanceError, Control, DAY_MS, DayType, Hours, LoopState, Loops, Moment, NoiseSizes, Openings,
    Params, Pi, Plant, STEP_MS, Setpoints, State, StepInput, Tuning,
};
use proptest::collection::vec;
use proptest::prelude::*;

use crate::made_up::{self, ByHand, HOUR_MS, assert_near, start, steady_day};
use crate::readable::values_of_loops;

fn made(day_type: DayType) -> (Plant, Loops) {
    let tuning = Tuning::default();
    let start = day_type.start(tuning.water);
    let plant = Plant::new(Params::default(), day_type.day(), start).unwrap();
    let loops = Loops::new(tuning, 1, &plant).unwrap();
    (plant, loops)
}

/// The boxes are left out of the second part: after a cold night their reheat valves are commanded open at once, and
/// after a warm one their dampers.
#[test]
fn the_first_step_moves_nothing_and_the_first_with_the_fan_proven_no_valve_of_the_air_handler() {
    for day_type in DayType::ALL {
        let (mut plant, mut loops) = made(day_type);
        let (before, start) = (*loops.control(), *plant.state());
        plant
            .advance_to(STEP_MS, |moment| loops.input(moment))
            .unwrap();
        // Only the supply air setpoint goes on, by the noise of the outdoor air.
        let after = Control {
            supply_air_setpoint: before.supply_air_setpoint,
            ..*loops.control()
        };
        assert_eq!(after, before);
        assert_eq!(after.commands, Openings::CLOSED);
        for (zone, began) in plant.state().zones.iter().zip(start.zones) {
            assert!((zone.temperature - began.temperature).abs() < 0.01);
        }
        // The first step in which the fan reads as running: the supply air loop begins near 0.
        while loops.control().supply_air.output == 0.0 {
            let until_ms = (plant.moment().step + 1) * STEP_MS;
            assert!(until_ms < 4 * HOUR_MS);
            plant
                .advance_to(until_ms, |moment| loops.input(moment))
                .unwrap();
        }
        let Openings {
            heating_valve,
            cooling_valve,
            ..
        } = loops.control().commands;
        assert_eq!((heating_valve, cooling_valve), (0.0, 0.0), "{day_type:?}");
    }
}

/// With a noise that is far larger than that of a sensor, and true values that stay as they are.
#[test]
fn the_loops_act_on_what_the_sensors_read_and_not_on_what_is_true() {
    let noise = NoiseSizes {
        air: 3.0,
        zone: 2.0,
        airflow: 40.0,
    };
    let quiet = made_up::tuning();
    let mut may_cool = [0; 2];
    for step in 0..500 {
        let mut by_hand = ByHand::at(Tuning { noise, ..quiet }, step);
        // So that the noise makes each loop act, and the economizer change over.
        by_hand.state.return_air = by_hand.state.outdoor_air;
        for (zone, temperature) in by_hand
            .state
            .zones
            .iter_mut()
            .zip([20.0, 25.0, 20.0, 25.0, 20.0])
        {
            zone.temperature = temperature;
        }
        let read = by_hand.loops.readings(by_hand.moment());
        let control = by_hand.step();
        assert_eq!(control.economizer, read.outdoor_air <= read.return_air);
        may_cool[usize::from(control.economizer)] += 1;
        // 20 °C at 0 °C outdoors and 10 °C at 20 °C.
        let setpoint = (20.0 - read.outdoor_air / 2.0).clamp(10.0, 20.0);
        assert_near(control.supply_air_setpoint, setpoint);
        let most = if control.economizer { 2.0 } else { 1.0 };
        let output = 0.11 * (read.supply_air - setpoint);
        assert_near(control.supply_air.output, output.clamp(-1.0, most));
        for ((zone, read), of) in control
            .zones
            .iter()
            .zip(read.zones)
            .zip(made_up::params().zones)
        {
            let (too_cold, too_warm) = (20.0 - read.temperature, read.temperature - 25.0);
            assert_near(zone.heating.output, (0.2625 * too_cold).clamp(0.0, 1.0));
            assert_near(zone.cooling.output, (0.55 * too_warm).clamp(0.0, 1.0));
            let opening = zone.airflow_setpoint / of.design_airflow;
            let missing = opening - read.airflow / of.design_airflow;
            assert_near(
                zone.flow.output,
                (0.6 * missing).clamp(-opening, 1.0 - opening),
            );
        }
    }
    assert!(may_cool.iter().all(|&steps| steps > 100), "{may_cool:?}");
}

/// A caller that spoils a command in some steps is refused and asks again, over two hours of a winter morning.
#[test]
fn a_step_that_is_asked_for_twice_moves_no_integral_twice() {
    let ((mut plant, mut loops), (mut undisturbed, mut loops_of_it)) =
        (made(DayType::Winter), made(DayType::Winter));
    let until_ms = 5 * HOUR_MS;
    undisturbed
        .advance_to(until_ms, |moment| loops_of_it.input(moment))
        .unwrap();
    for spoilt in (0..until_ms / STEP_MS).step_by(7) {
        let refused = plant.advance_to(until_ms, |moment| {
            let input = loops.input(moment);
            let mut commands = input.commands;
            if moment.step == spoilt {
                commands.heating_valve = f64::NAN;
            }
            StepInput { commands, ..input }
        });
        assert!(matches!(refused, Err(AdvanceError::Command { step, .. }) if step == spoilt));
    }
    plant
        .advance_to(until_ms, |moment| loops.input(moment))
        .unwrap();
    assert!(loops.control().zones[3].heating.integral > 0.1);
    assert_eq!(loops.control(), loops_of_it.control());
    assert_eq!(plant.state(), undisturbed.state());
}

/// Any number, also none and those without an end, and mostly those of a building.
fn any_number() -> impl Strategy<Value = f64> {
    let odd = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        -0.0,
    ];
    prop_oneof![1 => proptest::sample::select(odd.to_vec()), 1 => any::<f64>(), 8 => -30.0..=60.0]
}

fn any_state() -> impl Strategy<Value = State> {
    (vec(any_number(), 19), 0..5).prop_map(|(of, fan)| {
        let plant = Plant::new(made_up::params(), steady_day(0.0, 0.0), start()).unwrap();
        let mut state = *plant.state();
        // It reads as running in four of five.
        state.fan = if fan == 0 { 0.0 } else { 1.0 };
        (state.outdoor_air, state.return_air) = (of[0], of[1]);
        (state.mixed_air, state.supply_air) = (of[2], of[3]);
        for (i, zone) in state.zones.iter_mut().enumerate() {
            (zone.temperature, zone.airflow) = (of[4 + i], of[9 + i]);
            zone.reheat.leaving_air = of[14 + i];
        }
        state
    })
}

/// A tuning that is not refused, up to the ends of what each number may be.
fn any_tuning() -> impl Strategy<Value = Tuning> {
    let above_zero = || (-9.0..=9.0).prop_map(|power: f64| 10.0_f64.powf(power).clamp(1e-9, 1e9));
    let pi =
        move || (above_zero(), above_zero()).prop_map(|(gain, integral_s)| Pi { gain, integral_s });
    let part = || prop_oneof![Just(0.0), Just(1.0), 0.0..=1.0];
    let size = || prop_oneof![Just(0.0), 0.0..=1.0, Just(1e9)];
    (
        [pi(), pi(), pi(), pi()],
        [part(), part(), part()],
        prop_oneof![Just(0.0), 0.0..0.999_999],
        [size(), size(), size(), size()],
        (18.0..22.0, 0.001..8.0),
    )
        .prop_map(|(loops, parts, idle_band, sizes, (heating, apart))| {
            let [supply_air, zone_heating, zone_cooling, flow] = loops;
            let [least_outdoor_air, one, other] = parts;
            let [air, zone, airflow, economizer_hysteresis] = sizes;
            Tuning {
                hours: Hours {
                    morning_start_ms: 0,
                    occupied_from_ms: HOUR_MS,
                    occupied_until_ms: DAY_MS,
                },
                occupied: Setpoints {
                    heating,
                    cooling: heating + apart,
                },
                night: Setpoints {
                    heating: 0.0,
                    cooling: 50.0,
                },
                supply_air,
                zone_heating,
                zone_cooling,
                flow,
                idle_band,
                economizer_hysteresis,
                least_outdoor_air,
                least_airflow: one.min(other),
                heating_airflow: one.max(other),
                noise: NoiseSizes { air, zone, airflow },
                ..made_up::tuning()
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// A reading that is no number, or without an end, is one that no plant gives. It makes no command that is refused,
    /// and the loops keep nothing of it but the reading itself, which a sensor that drops out next would leave them with.
    #[test]
    fn whatever_the_loops_read_the_plant_takes_their_commands_and_all_that_they_work_out_is_finite(
        tuning in any_tuning(),
        states in vec((any_state(), any::<bool>()), 1..40),
    ) {
        let mut plant = Plant::new(made_up::params(), steady_day(0.0, 0.0), start()).unwrap();
        let mut loops = Loops::new(tuning, 1, &plant).unwrap();
        let given = StepInput::new(true, Openings::CLOSED, tuning.water);
        for (step, (state, occupied)) in (0..).zip(&states) {
            // The morning start ends after an hour.
            let time_of_day_ms = if *occupied { HOUR_MS } else { 0 };
            let input = loops.input(Moment { state, given: &given, step, time_of_day_ms });
            prop_assert_eq!(plant.advance_to((step + 1) * STEP_MS, |_| input), Ok(()));
            let (control, readings) = (loops.control(), loops.readings(plant.moment()));
            let kept = values_of_loops(&readings, control);
            prop_assert!(kept.iter().all(|it| it.is_finite()), "{:?}", control);
            let Openings { heating_valve, cooling_valve, outdoor_damper, .. } = control.commands;
            prop_assert!(heating_valve == 0.0 || cooling_valve == 0.0);
            let running = control.supply_air != LoopState { output: 0.0, integral: 0.0 };
            prop_assert!(!(running && *occupied) || outdoor_damper >= tuning.least_outdoor_air);
        }
    }
}
