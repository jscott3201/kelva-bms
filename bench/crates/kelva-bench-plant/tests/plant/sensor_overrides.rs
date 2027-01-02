//! The overrides of the 19 sensors: what each does to its reading, and what the loops make of it.

use kelva_bench_plant::{DayType, Overrides, SensorOverrides, Value, noise};

use crate::made_up::{HOUR_MS, assert_near};
use crate::run::{Run, SEED, differ, on_sensor, place_of_sensor, point_of, real, value};

fn biased(bias: f64) -> SensorOverrides {
    SensorOverrides::default().biased(bias).unwrap()
}

fn noisy(size: f64, seed: u64) -> SensorOverrides {
    SensorOverrides::default().noisy(size, seed).unwrap()
}

fn frozen() -> SensorOverrides {
    SensorOverrides::default().frozen()
}

fn dropped_out() -> SensorOverrides {
    SensorOverrides::default().dropped_out()
}

/// In the morning start of a winter day, and on an afternoon that is cooled with outdoor air. Each sensor has a noise of
/// its own, so a frozen one reads another number than it would.
#[test]
fn in_its_first_step_an_override_of_a_sensor_changes_its_own_reading_and_nothing_else() {
    for (day_type, hour) in [(DayType::Winter, 4.0), (DayType::Shoulder, 14.0)] {
        let before = Run::at(day_type, hour);
        let mut without = before.clone();
        let row = without.step(Overrides::default());
        for sensor in 0..19 {
            for its in [biased(0.5), noisy(0.5, 3), frozen(), dropped_out()] {
                let mut with = before.clone();
                let changed = with.step(on_sensor(sensor, its));
                assert_eq!(differ(&changed, &row), [point_of(sensor)], "{its:?}");
                assert_eq!(with.plant.state(), without.plant.state());
                assert_eq!(with.control(), without.control());
            }
        }
    }
}

/// What the point of a sensor gives at the end of a step.
enum Gives {
    /// Its own reading with this bias, and with added noise of this size and seed.
    Own(f64, f64, u64),
    /// The last number that it gave before.
    Same,
    Nothing,
}

/// Each step with what the sensor is given in it: an override that lasts, one for a single step, one that is taken away
/// and given again, and one whose size changes.
fn from_first_to_last() -> Vec<(SensorOverrides, Gives)> {
    use Gives::{Nothing, Own, Same};
    let none = SensorOverrides::default();
    let both = |bias, size, seed| biased(bias).noisy(size, seed).unwrap();
    vec![
        (none, Own(0.0, 0.0, 0)),
        (biased(1.5), Own(1.5, 0.0, 0)),
        (biased(4.0), Own(4.0, 0.0, 0)),
        (none, Own(0.0, 0.0, 0)),
        (biased(-2.0), Own(-2.0, 0.0, 0)),
        (none, Own(0.0, 0.0, 0)),
        (noisy(0.5, 3), Own(0.0, 0.5, 3)),
        (noisy(2.0, 3), Own(0.0, 2.0, 3)),
        (noisy(2.0, SEED), Own(0.0, 2.0, SEED)),
        (none, Own(0.0, 0.0, 0)),
        (both(3.0, 1.0, 4), Own(3.0, 1.0, 4)),
        // The last number is the one with the bias and the noise.
        (frozen(), Same),
        (frozen(), Same),
        (frozen(), Same),
        (none, Own(0.0, 0.0, 0)),
        // It begins anew, with the number of the step before.
        (frozen(), Same),
        (none, Own(0.0, 0.0, 0)),
        (dropped_out(), Nothing),
        (dropped_out(), Nothing),
        (none, Own(0.0, 0.0, 0)),
        (dropped_out(), Nothing),
        (none, Own(0.0, 0.0, 0)),
        // It freezes in the step after a dropout: the number from before that.
        (dropped_out(), Nothing),
        (dropped_out(), Nothing),
        (frozen(), Same),
        (frozen(), Same),
        (none, Own(0.0, 0.0, 0)),
        // It freezes while it has dropped out.
        (dropped_out(), Nothing),
        (frozen().dropped_out(), Nothing),
        (frozen(), Same),
        (none, Own(0.0, 0.0, 0)),
        // It drops out while it is frozen.
        (frozen(), Same),
        (frozen().dropped_out(), Nothing),
        (frozen(), Same),
        // One number, whatever else stands on it. The rest goes on underneath.
        (both(1.0, 0.5, 5).frozen(), Same),
        (both(2.0, 0.5, 5).frozen(), Same),
        (both(3.0, 0.5, 5).frozen().dropped_out(), Nothing),
        (both(4.0, 0.5, 5).frozen(), Same),
        (both(5.0, 0.5, 5), Own(5.0, 0.5, 5)),
        (both(6.0, 0.5, 5).dropped_out(), Nothing),
        (none, Own(0.0, 0.0, 0)),
    ]
}

/// The run goes on from step to step, so the loops act on what each step gave. What a sensor reads by itself is worked
/// out from what is true then.
#[test]
fn each_override_of_a_sensor_does_what_it_says_from_its_first_step_to_its_last() {
    let before = Run::at(DayType::Winter, 10.0);
    for sensor in 0..19 {
        let (mut run, (of, name)) = (before.clone(), point_of(sensor));
        let mut last = before.readings()[sensor];
        for (nth, (its, gives)) in from_first_to_last().into_iter().enumerate() {
            let row = run.step(on_sensor(sensor, its));
            let step = run.plant.moment().step;
            let given = value(&row, of, name);
            let expected = match gives {
                Gives::Own(bias, size, seed) => {
                    let added = size * noise(seed, 1_000 + sensor as u64, step);
                    last = run.own_readings()[sensor] + bias + added;
                    Some(Value::Real(last))
                }
                Gives::Same => Some(Value::Real(last)),
                Gives::Nothing => None,
            };
            assert_eq!(given, expected, "{name} {of:?}, step {nth}: {its:?}");
            assert_eq!(run.readings()[sensor], last, "what the loops go by");
        }
    }
}

#[test]
fn an_added_noise_with_the_seed_of_the_run_is_not_that_of_the_sensor_again() {
    let before = Run::at(DayType::Winter, 10.0);
    for sensor in [0, 4, 9, 18] {
        let (mut run, mut alike) = (before.clone(), 0.0);
        for _ in 0..1_000 {
            run.step(on_sensor(sensor, noisy(1.0, SEED)));
            let added = run.readings()[sensor] - run.own_readings()[sensor];
            alike += added * noise(SEED, sensor as u64, run.plant.moment().step);
        }
        // 1 for the same noise, and 0 for one that has nothing to do with it.
        assert!((alike / 1_000.0).abs() < 0.15, "{sensor}: {alike}");
    }
}

/// 5 K more on the supply air, whose loop has a gain of 0.015 and an integral time of 120 s.
#[test]
fn the_loops_act_on_an_overridden_reading_in_the_next_step() {
    let mut without = Run::at(DayType::Shoulder, 14.0);
    let mut with = without.clone();
    let output = |run: &Run| run.control().supply_air.output;
    with.step(on_sensor(3, biased(5.0)));
    without.step(Overrides::default());
    assert_eq!(output(&with), output(&without));
    with.step(Overrides::default());
    without.step(Overrides::default());
    assert_near(
        output(&with) - output(&without),
        0.075 * (1.0 + 10.0 / 120.0),
    );
}

#[test]
fn a_bias_that_takes_an_airflow_below_0_reads_0_and_opens_the_damper() {
    let mut run = Run::at(DayType::Shoulder, 14.0);
    for _ in 0..360 {
        let row = run.step(on_sensor(11, biased(-1_000.0)));
        assert_eq!(real(&row, Some(2), "Supply_Air_Flow_Sensor"), 0.0);
    }
    assert!(run.plant.state().positions.box_dampers[2] > 0.99);
    // A temperature may well be below 0.
    let row = run.step(on_sensor(2, biased(-100.0)));
    assert!(real(&row, None, "Mixed_Air_Temperature_Sensor") < -70.0);
}

/// Every sensor of the plant at once, over the night and the first two hours of the morning start.
#[test]
fn a_dropout_from_the_first_step_leaves_the_loops_with_the_readings_of_the_start() {
    let mut all = Overrides::default();
    (0..19).for_each(|sensor| *place_of_sensor(&mut all, sensor) = dropped_out());
    let mut run = Run::of(DayType::Winter);
    let start = run.readings();
    while run.plant.moment().time_of_day_ms < 5 * HOUR_MS {
        let row = run.step(all);
        for sensor in 0..19 {
            let (of, name) = point_of(sensor);
            assert_eq!(value(&row, of, name), None);
        }
        assert_eq!(row.iter().filter(|it| it.2.is_some()).count(), 62 - 19);
        assert_eq!(run.readings(), start);
    }
    // The loops run all the same, with 14.7 °C for zone 3, which has more than 16 °C by now.
    assert_eq!(run.control().zones[3].heating.output, 1.0);
    run.step(Overrides::default());
    assert_eq!(run.readings(), run.own_readings());
    assert!(run.readings()[7] > 16.0);
}

/// The setpoint and the economizer go by the outdoor air. On the spring day it gets warmer in this hour, and on the
/// summer day warmer than the return air.
#[test]
fn while_the_outdoor_air_sensor_has_dropped_out_the_setpoint_and_the_economizer_stay() {
    for (day_type, hour) in [(DayType::Shoulder, 10.0), (DayType::Summer, 7.5)] {
        let mut with = Run::at(day_type, hour);
        // Once more without the fault, so that both act on the last reading before it.
        let mut without = with.clone();
        let stood = |run: &Run| (run.control().supply_air_setpoint, run.control().economizer);
        let row = with.step(on_sensor(0, dropped_out()));
        without.step(Overrides::default());
        let before = stood(&with);
        assert_eq!(before, stood(&without));
        for _ in 1..360 {
            with.step(on_sensor(0, dropped_out()));
            without.step(Overrides::default());
            assert_eq!(stood(&with), before);
        }
        assert_eq!(value(&row, None, "Outside_Air_Temperature_Sensor"), None);
        assert_ne!(stood(&without), before);
        // The step in which it ends still acts on the reading that it begins with, and the next one on a new one.
        for expected in [before, stood_after(&without)] {
            with.step(Overrides::default());
            assert_eq!(stood(&with), expected);
        }
    }
}

/// How the setpoint and the economizer stand two steps later without a fault.
fn stood_after(run: &Run) -> (f64, bool) {
    let mut run = run.clone();
    run.step(Overrides::default());
    run.step(Overrides::default());
    (run.control().supply_air_setpoint, run.control().economizer)
}

/// A winter morning. Zone 1 passes its heating setpoint of 21 °C half an hour after its sensor drops out, so the loop
/// goes on with a reading that is too cold.
#[test]
fn a_loop_whose_zone_passed_its_setpoint_during_a_dropout_leaves_its_end_within_a_minute() {
    let mut run = Run::at(DayType::Winter, 3.0);
    let mut ahead = vec![run.clone()];
    while run.plant.state().zones[1].temperature < 21.0 {
        run.step(Overrides::default());
        ahead.push(run.clone());
    }
    let mut run = ahead.swap_remove(ahead.len() - 181);
    let heating = |run: &Run| run.control().zones[1].heating.output;
    for _ in 0..360 {
        let row = run.step(on_sensor(5, dropped_out()));
        assert_eq!(value(&row, Some(1), point_of(5).1), None);
    }
    assert!(run.plant.state().zones[1].temperature > 21.5);
    assert_eq!(heating(&run), 1.0);
    let mut steps = 0;
    while heating(&run) == 1.0 {
        run.step(Overrides::default());
        steps += 1;
    }
    assert!(steps <= 6, "{steps}");
}
