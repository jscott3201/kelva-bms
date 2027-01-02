//! A step that the plant refuses was not made: what it was given counts for nothing, and the row of points stays.

use kelva_bench_plant::{
    ActuatorOverrides, AdvanceError, DayType, FanOverrides, Overrides, STEP_MS, SensorOverrides,
    StepInput, Tuning, Value, WaterOverride,
};
use proptest::collection::vec;
use proptest::prelude::*;

use crate::made_up::HOUR_MS;
use crate::readable::{assert_finite, assert_loops_finite, values_of_points};
use crate::run::{Run, of_13, on_actuator, on_sensor, place_of, place_of_sensor, point_of, value};

/// What makes a step wrong, and the name and the number that its refusal has.
type Wrong = (fn(&mut StepInput), &'static str, f64);

/// Each thing that a step is refused for. What is given is checked as if there were no override, and the water that the
/// coils get is checked too.
const WRONG: [Wrong; 6] = [
    (
        |it| it.commands.heating_valve = 1.5,
        "a command: heating valve",
        1.5,
    ),
    // Each of these two is under an override that the plant takes.
    (
        |it| {
            it.commands.box_dampers[1] = -0.5;
            it.overrides.actuators.box_dampers[1] = ActuatorOverrides::default().held(0.5).unwrap();
        },
        "a command: box damper",
        -0.5,
    ),
    (
        |it| {
            it.water.hot = f64::NAN;
            it.overrides.hot_water = WaterOverride::at(60.0).unwrap();
        },
        "the water: hot water",
        f64::NAN,
    ),
    (
        |it| it.water.chilled = 1_000.5,
        "the water: chilled water",
        1_000.5,
    ),
    // The water that is given is good, and the one that the coils would get is not.
    (
        |it| it.overrides.chilled_water = WaterOverride::at(-300.0).unwrap(),
        "the water: chilled water",
        -300.0,
    ),
    // Both are wrong: the one that is given comes first.
    (
        |it| {
            it.water.hot = -400.0;
            it.overrides.hot_water = WaterOverride::at(-300.0).unwrap();
        },
        "the water: hot water",
        -400.0,
    ),
];

/// The next step with these overrides, refused once for each thing that may be wrong with it. Nothing of it is left.
#[track_caller]
fn refuse(run: &mut Run, overrides: Overrides) {
    let (row, state, step) = (run.row(), *run.plant.state(), run.plant.moment().step);
    for (make_wrong, what, value) in WRONG {
        let moved = run.step_with(|input| {
            input.overrides = overrides;
            make_wrong(input);
        });
        let (kind, at, of) = match moved {
            Err(AdvanceError::Command { step, of }) => ("a command", step, of),
            Err(AdvanceError::Water { step, of }) => ("the water", step, of),
            other => panic!("{what}: {other:?}"),
        };
        assert_eq!((format!("{kind}: {}", of.what), at), (what.into(), step));
        assert_eq!(of.value.to_bits(), value.to_bits());
        assert_eq!(run.row(), row, "the row stays as it was, whole: {what}");
        assert_eq!((run.plant.state(), run.plant.moment().step), (&state, step));
    }
}

/// One override for each of the kinds.
fn of_each_kind() -> Vec<Overrides> {
    let sensor = SensorOverrides::default();
    let actuator = ActuatorOverrides::default();
    let fan = |fan| Overrides {
        fan,
        ..Overrides::default()
    };
    let none = FanOverrides::default();
    vec![
        on_sensor(5, sensor.frozen()),
        on_sensor(5, sensor.dropped_out()),
        on_sensor(5, sensor.biased(2.0).unwrap()),
        on_sensor(5, sensor.noisy(2.0, 3).unwrap()),
        on_actuator(9, actuator.stuck(0.3).unwrap()),
        on_actuator(9, actuator.floor(0.3).unwrap()),
        on_actuator(9, actuator.held(0.3).unwrap()),
        fan(FanOverrides {
            stopped: true,
            ..none
        }),
        fan(FanOverrides {
            status: Some(true),
            ..none
        }),
        fan(FanOverrides {
            held: Some(true),
            ..none
        }),
    ]
}

/// The step after 03:00 is the first of the morning start. Once the loops were asked for it, they stand one step ahead
/// of the plant: the fan is commanded on, and the setpoints are those of the day.
#[test]
fn a_refused_step_at_the_end_of_the_night_leaves_the_row_of_the_night() {
    let mut run = Run::at(DayType::Winter, 3.0);
    let setpoint = |run: &Run| value(&run.row(), Some(0), "Heating_Zone_Air_Temperature_Setpoint");
    refuse(&mut run, Overrides::default());
    assert!(run.control().fan && run.control().setpoints.heating == 21.0);
    assert_eq!(setpoint(&run), Some(Value::Real(10.0)));
    run.step(Overrides::default());
    assert_eq!(setpoint(&run), Some(Value::Real(21.0)));
}

/// The override stands before and after the refused step and is missing in it, or is given in it alone. In the first step
/// of the run, in the one where each period begins, and in the middle of the day.
#[test]
fn a_refused_step_ends_no_override_and_begins_none() {
    let none = Overrides::default();
    let hours = Tuning::default().hours;
    for time_of_day_ms in [
        0,
        hours.morning_start_ms,
        hours.occupied_from_ms,
        12 * HOUR_MS,
        hours.occupied_until_ms,
    ] {
        // The override may stand for three steps before.
        let mut before = Run::of(DayType::Winter);
        before.until(time_of_day_ms.saturating_sub(3 * STEP_MS));
        for (its, [stands, refused]) in of_each_kind()
            .into_iter()
            .flat_map(|it| [[it, none], [none, it], [it, it], [none, none]].map(|of| (it, of)))
        {
            let mut run = before.clone();
            while run.plant.moment().time_of_day_ms < time_of_day_ms {
                run.step(stands);
            }
            let mut undisturbed = run.clone();
            refuse(&mut run, refused);
            refuse(&mut run, refused);
            for overrides in [stands, stands, none, none] {
                assert_eq!(run.step(overrides), undisturbed.step(overrides), "{its:?}");
                assert_eq!(run.plant.state(), undisturbed.plant.state());
                assert_eq!(run.control(), undisturbed.control());
            }
        }
    }
}

/// Something in about one of five parts, up to the ends of what each number may be.
fn any_overrides() -> impl Strategy<Value = Overrides> {
    let at = |ends: (f64, f64)| {
        let number = prop_oneof![Just(ends.0), Just(ends.1), ends.0..=ends.1, -2.0_f64..=2.0];
        let number = number.prop_map(move |it| it.clamp(ends.0, ends.1));
        prop_oneof![4 => Just(None), 1 => number.prop_map(Some)]
    };
    let now_and_then = || prop_oneof![4 => Just(false), 1 => Just(true)];
    let sensor = (
        at((-1_000.0, 1_000.0)),
        at((0.0, 1_000.0)),
        any::<u64>(),
        now_and_then(),
        now_and_then(),
    );
    let sensor = sensor.prop_map(|(bias, size, seed, frozen, dropped_out)| {
        let mut its = SensorOverrides::default();
        its = bias.map_or(its, |it| its.biased(it).unwrap());
        its = size.map_or(its, |it| its.noisy(it, seed).unwrap());
        its = if frozen { its.frozen() } else { its };
        if dropped_out { its.dropped_out() } else { its }
    });
    let part = (0.0, 1.0);
    let actuator = [at(part), at(part), at(part)].prop_map(|[held, stuck, floor]| {
        let mut its = ActuatorOverrides::default();
        its = held.map_or(its, |it| its.held(it).unwrap());
        its = stuck.map_or(its, |it| its.stuck(it).unwrap());
        floor.map_or(its, |it| its.floor(it).unwrap())
    });
    let switch = || prop_oneof![4 => Just(None), 1 => any::<bool>().prop_map(Some)];
    let water = [at((-273.15, 1_000.0)), at((-273.15, 1_000.0))];
    let fan = (switch(), now_and_then(), switch());
    (vec(sensor, 19), vec(actuator, 13), fan, water).prop_map(|(sensors, actuators, fan, water)| {
        let mut all = Overrides::default();
        for (sensor, its) in sensors.into_iter().enumerate() {
            *place_of_sensor(&mut all, sensor) = its;
        }
        for (actuator, its) in actuators.into_iter().enumerate() {
            *place_of(&mut all.actuators, actuator) = its;
        }
        let (held, stopped, status) = fan;
        all.fan = FanOverrides {
            held,
            stopped,
            status,
        };
        let water = water.map(|it| {
            it.map(|it| WaterOverride::at(it).unwrap())
                .unwrap_or_default()
        });
        [all.hot_water, all.chilled_water] = water;
        all
    })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Before each step one with other overrides is refused, and the run is that of a twin without these.
    #[test]
    fn whatever_is_overridden_every_value_is_finite_and_a_refused_step_leaves_no_trace(
        hour in 0_u64..24,
        steps in vec((any_overrides(), any_overrides()), 1..20),
    ) {
        let mut run = Run::starting_at(DayType::Shoulder, hour * HOUR_MS);
        let mut undisturbed = run.clone();
        for (overrides, refused) in steps {
            refuse(&mut run, refused);
            let last = run.readings();
            let row = run.step(overrides);
            prop_assert_eq!(row, undisturbed.step(overrides));
            assert_finite(run.plant.state());
            assert_loops_finite(&run.loops.readings(run.plant.moment()), run.control());
            let positions = of_13(&run.plant.state().positions);
            prop_assert!(positions.iter().all(|it| (0.0..=1.0).contains(it)), "{:?}", positions);
            let mut missing = 0;
            for (sensor, now) in run.readings().into_iter().enumerate() {
                let its = *place_of_sensor(&mut { overrides }, sensor);
                let (of, name) = point_of(sensor);
                let has_dropped_out = its == its.dropped_out();
                prop_assert_eq!(value(&row, of, name).is_none(), has_dropped_out);
                missing += usize::from(has_dropped_out);
                if has_dropped_out || its == its.frozen() {
                    prop_assert_eq!(now, last[sensor]);
                }
            }
            // Every other value is there and finite.
            let values = values_of_points(&row);
            let finite = values.iter().filter(|it| it.is_finite()).count();
            prop_assert_eq!(finite, 62 - missing);
        }
        prop_assert_eq!(run.control(), undisturbed.control());
    }
}
