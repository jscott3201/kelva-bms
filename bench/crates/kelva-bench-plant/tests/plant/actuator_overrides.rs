//! The overrides of the 13 actuators, of their commands and of the water.

use kelva_bench_plant::{
    ActuatorOverrides, AdvanceError, DayType, Loops, Openings, Overrides, Params, Plant, STEP_MS,
    StepInput, WaterOverride,
};

use crate::made_up::{WATER, assert_near, params, start, steady_day, tuning, water, without_lags};
use crate::run::{Run, command_of, differ, of_13, on_actuator, place_of, real};

const NONE: fn() -> ActuatorOverrides = ActuatorOverrides::default;

fn held(command: f64) -> ActuatorOverrides {
    NONE().held(command).unwrap()
}

fn stuck(position: f64) -> ActuatorOverrides {
    NONE().stuck(position).unwrap()
}

fn floor(position: f64) -> ActuatorOverrides {
    NONE().floor(position).unwrap()
}

/// The step in which an override begins, beside the same step without it. Of the points only sensors, which follow the
/// air, the operating state, and `its_own` may differ. Each sensor still has its own noise.
#[track_caller]
fn assert_nothing_else_moves(
    with: &Run,
    without: &Run,
    its_own: &[(Option<usize>, &str)],
    position: Option<usize>,
) {
    let (row, as_before) = (with.row(), without.row());
    let others = differ(&row, &as_before)
        .into_iter()
        .filter(|it| !its_own.contains(it));
    for (of, name) in others {
        let follows = name.contains("_Sensor") && !name.contains("Demand");
        let follows = follows && name != "Damper_Position_Sensor__Damper";
        assert!(follows || name == "Operating_Mode_Status", "{of:?} {name}");
    }
    assert_eq!(with.control(), without.control());
    let positions = [with, without].map(|run| of_13(&run.plant.state().positions));
    for actuator in (0..13).filter(|it| Some(*it) != position) {
        assert_eq!(positions[0][actuator], positions[1][actuator], "{actuator}");
    }
    assert_eq!(with.readings(), with.own_readings());
}

#[test]
fn in_its_first_step_an_override_of_an_actuator_moves_no_other_command_and_no_other_position() {
    for (day_type, hour) in [(DayType::Winter, 4.0), (DayType::Summer, 14.0)] {
        let before = Run::at(day_type, hour);
        let mut without = before.clone();
        without.step(Overrides::default());
        for actuator in 0..13 {
            for (its, is_held) in [
                (held(0.55), true),
                (stuck(0.55), false),
                (floor(1.0), false),
            ] {
                let mut with = before.clone();
                with.step(on_actuator(actuator, its));
                let mut its_own = Vec::from_iter(command_of(actuator).filter(|_| is_held));
                if let 3..8 = actuator {
                    its_own.push((Some(actuator - 3), "Damper_Position_Sensor__Damper"));
                }
                assert_nothing_else_moves(&with, &without, &its_own, Some(actuator));
                let position = |run: &Run| of_13(&run.plant.state().positions)[actuator];
                assert_ne!(position(&with), position(&without), "{its:?}");
            }
        }
        for hot in [true, false] {
            let (mut with, mut overrides) = (before.clone(), Overrides::default());
            let its = if hot {
                &mut overrides.hot_water
            } else {
                &mut overrides.chilled_water
            };
            *its = WaterOverride::at(30.0).unwrap();
            with.step(overrides);
            assert_nothing_else_moves(&with, &without, &[], None);
            // In winter no cooling valve is open, and in summer no heating or reheat valve.
            let moves = with.plant.state() != without.plant.state();
            assert_eq!(moves, hot == (day_type == DayType::Winter), "hot: {hot}");
        }
    }
}

/// Each step with the command that is given in it, the override, and then the command that is served and the position.
///
/// The actuators have a time constant of 10 s here, so in each step of 10 s one goes half of the way to its command.
fn from_first_to_last() -> [(f64, ActuatorOverrides, f64, f64); 24] {
    let both = |position, least| stuck(position).floor(least).unwrap();
    [
        (0.8, NONE(), 0.8, 0.4),
        (0.8, NONE(), 0.8, 0.6),
        // Stuck, then elsewhere. When it ends, the position goes on from there.
        (0.8, stuck(0.1), 0.8, 0.1),
        (0.8, stuck(0.1), 0.8, 0.1),
        (0.8, stuck(0.3), 0.8, 0.3),
        (0.8, NONE(), 0.8, 0.55),
        // For a single step, and again.
        (0.8, stuck(0.1), 0.8, 0.1),
        (0.8, NONE(), 0.8, 0.45),
        // A floor: 0.625 underneath, and then 0.7125, which is above it.
        (0.8, floor(0.9), 0.8, 0.9),
        (0.8, floor(0.65), 0.8, 0.7125),
        // 0.35625 and 0.178125 underneath, where the lag goes on. When it ends, the position is the one underneath.
        (0.0, floor(0.5), 0.0, 0.5),
        (0.0, floor(0.3), 0.0, 0.3),
        (0.0, NONE(), 0.0, 0.089_062_5),
        // Held: the position goes there with its lag, and back.
        (0.0, held(1.0), 1.0, 0.544_531_25),
        (0.0, held(0.2), 0.2, 0.372_265_625),
        (0.0, NONE(), 0.0, 0.186_132_812_5),
        // Stuck below its floor.
        (0.0, both(0.2, 0.5), 0.0, 0.5),
        (0.0, both(0.6, 0.5), 0.0, 0.6),
        (0.0, both(0.2, 0.5), 0.0, 0.5),
        (0.0, NONE(), 0.0, 0.1),
        // Held and stuck: the command is served, and the position goes there only when it is free.
        (0.0, stuck(0.3).held(0.9).unwrap(), 0.9, 0.3),
        (0.0, held(0.9), 0.9, 0.6),
        // All three.
        (0.0, both(0.1, 0.4).held(1.0).unwrap(), 1.0, 0.4),
        (0.0, floor(0.4), 0.0, 0.4),
    ]
}

#[test]
fn each_override_of_an_actuator_does_what_it_says_from_its_first_step_to_its_last() {
    let params = Params {
        outdoor_damper_s: 10.0,
        box_damper_s: 10.0,
        valve_s: 10.0,
        ..params()
    };
    for actuator in 0..13 {
        let mut plant = Plant::new(params, steady_day(10.0, 0.0), start()).unwrap();
        // They are never asked, and only read the plant.
        let loops = Loops::new(tuning(), 0, &plant).unwrap();
        for (nth, (command, its, served, position)) in from_first_to_last().into_iter().enumerate()
        {
            let mut commands = Openings::CLOSED;
            *place_of(&mut commands, actuator) = command;
            let input = StepInput {
                overrides: on_actuator(actuator, its),
                ..StepInput::new(true, commands, WATER)
            };
            let until_ms = (plant.moment().step + 1) * STEP_MS;
            plant.advance_to(until_ms, |_| input).unwrap();

            let context = format!("{actuator}, step {nth}: {its:?}");
            let mut expected = [0.0; 13];
            expected[actuator] = position;
            let is = of_13(&plant.state().positions);
            for (is, expected) in is.iter().zip(expected) {
                assert!((is - expected).abs() < 1e-12, "{is:?}, {context}");
            }
            let row = loops.points(plant.moment());
            match command_of(actuator) {
                Some((of, name)) => assert_eq!(real(&row, of, name), 100.0 * served, "{context}"),
                None => {
                    let name = "Damper_Position_Sensor__Damper";
                    assert_eq!(real(&row, Some(actuator - 3), name), 100.0 * is[actuator]);
                }
            }
        }
    }
}

/// The reheat valve of a zone that needs no heat is held open for two hours of a spring afternoon.
#[test]
fn the_loops_go_on_beside_a_held_command_and_their_own_outputs_are_served() {
    let mut run = Run::at(DayType::Shoulder, 14.0);
    let demand = |run: &Run| {
        let of = |it: &str| real(&run.row(), Some(0), &format!("{it}_Demand_Sensor"));
        [of("Heating"), of("Cooling")]
    };
    let before = demand(&run);
    for _ in 0..720 {
        let row = run.step(on_actuator(8, held(0.4)));
        assert_eq!(
            real(&row, Some(0), "Valve_Position_Command__Reheat_Valve"),
            40.0
        );
        assert_eq!(demand(&run)[0], 0.0);
        // What the loop asks for is not what is served.
        assert_eq!(run.control().commands.reheat_valves[0], 0.0);
    }
    assert!(
        demand(&run)[1] > before[1] + 10.0,
        "{before:?} {:?}",
        demand(&run)
    );
}

/// Mixed air of 17.7 °C enters the heating coil, whose valve is half open, and then the cooling coil, fully open.
#[test]
fn hot_water_that_is_cold_and_chilled_water_that_is_warm_work_the_other_way_while_they_are_given() {
    let commands = Openings {
        outdoor_damper: 0.5,
        heating_valve: 0.5,
        cooling_valve: 1.0,
        box_dampers: [0.1; 5],
        reheat_valves: [1.0; 5],
    };
    let given = StepInput::new(true, commands, WATER);
    let mut wrong = given;
    wrong.overrides.hot_water = WaterOverride::at(5.0).unwrap();
    wrong.overrides.chilled_water = WaterOverride::at(44.0).unwrap();
    let mut plant = Plant::new(without_lags(), steady_day(12.0, 0.0), start()).unwrap();
    let mut heat = |input: StepInput| {
        let until_ms = (plant.moment().step + 1) * STEP_MS;
        plant.advance_to(until_ms, |_| input).unwrap();
        *plant.state()
    };
    for input in [given, wrong, wrong, given] {
        let state = heat(input);
        let (heating, cooling) = (state.heating, state.cooling);
        if input == given {
            assert!(heating.heat > 0.0 && cooling.heat < 0.0, "{state:?}");
            assert!(state.zones.iter().all(|it| it.reheat.heat > 0.0));
            continue;
        }
        assert!(heating.heat < 0.0 && cooling.heat > 0.0, "{state:?}");
        // A quarter of the way to 5 °C, and then four fifths of the way to 44 °C.
        assert_near(
            heating.leaving_air,
            state.mixed_air + 0.25 * (5.0 - state.mixed_air),
        );
        assert_near(
            cooling.leaving_air,
            heating.leaving_air + 0.8 * (44.0 - heating.leaving_air),
        );
        // The reheat coils have the same hot water.
        assert!(state.zones.iter().all(|it| it.reheat.heat < 0.0));
    }
}

/// One that is finite can be made, and the step refuses it with the error that it has for water.
#[test]
fn a_step_refuses_water_that_the_plant_does_not_take_also_by_an_override() {
    for (temperature, refused) in [
        (-273.15, false),
        (1_000.0, false),
        (-273.16, true),
        (1_000.1, true),
        (f64::MAX, true),
    ] {
        for (what, its) in [
            ("hot water", water(temperature, 7.0)),
            ("chilled water", water(70.0, temperature)),
        ] {
            let mut run = Run::of(DayType::Winter);
            let moved = run.step_with(|input| {
                input.overrides.hot_water = WaterOverride::at(its.hot).unwrap();
                input.overrides.chilled_water = WaterOverride::at(its.chilled).unwrap();
            });
            match moved {
                Ok(()) => assert!(!refused, "{temperature}"),
                Err(AdvanceError::Water { step: 0, of }) => {
                    assert!(refused);
                    assert_eq!((of.what, of.value), (what, temperature));
                    // Who has the water before the run asks the same.
                    assert_eq!(its.check(), Err(of));
                }
                other => panic!("{other:?}"),
            }
            assert_eq!(its.check().is_err(), refused);
        }
    }
}
