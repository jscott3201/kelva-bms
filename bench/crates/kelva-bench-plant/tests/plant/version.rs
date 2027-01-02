//! The version of the plant: a third digest, over what the plant serves with its defaults.
//!
//! The two other digests have numbers of their own, so a default that is tuned leaves them as they are. This one is made to
//! move with it, because a fault case was written for the plant as it was.

use kelva_bench_plant::{
    ActuatorOverrides, DAY_MS, Day, DayType, Loops, Moment, Overrides, Params, Plant, STEP_MS,
    SensorOverrides, Start, StepInput, Tuning, VERSION, Value, WaterOverride, ZONES,
};

use crate::made_up::HOUR_MS;
use crate::readable::Fold;

/// Everything that a run has by default.
#[derive(Clone)]
struct Defaults {
    params: Params,
    tuning: Tuning,
    /// What is outdoors, the gains, and the zones at midnight, for each type of day.
    days: [(Day, [f64; ZONES]); 3],
}

impl Defaults {
    fn kept() -> Self {
        let tuning = Tuning::default();
        let day = |of: DayType| (of.day(), of.start(tuning.water).zone_temperatures);
        Self {
            params: Params::default(),
            tuning,
            days: DayType::ALL.map(day),
        }
    }
}

/// One override, by its row in the table of `overrides.rs`.
struct Given {
    what: &'static str,
    /// The hours of the winter day between which it is given.
    hours: [f64; 2],
    to: fn(&mut Overrides),
}

const fn given(what: &'static str, hours: [f64; 2], to: fn(&mut Overrides)) -> Given {
    Given { what, hours, to }
}

/// The winter day of the fourth run: each row of the table in `overrides.rs` once. The fan runs from 03:00 to 18:00, so each
/// but the first is given while it does.
///
/// Three are given where they take the plant to what no day without a fault has, so that the version also moves with those
/// defaults: the cooling coil at its capacity, for which two act together, the heating coil at its own, and outdoor air that
/// reads warmer than the return air and then colder again, by which the hysteresis of the economizer counts.
const EACH_OVERRIDE_ONCE: [Given; 11] = [
    given("the fan held on at night", [1.0, 1.5], |all| {
        all.fan.held = Some(true);
    }),
    given("the cooling valve held open", [4.0, 4.5], |all| {
        all.actuators.cooling_valve = ActuatorOverrides::default().held(1.0).unwrap();
    }),
    given("chilled water of -20 °C", [4.0, 4.5], |all| {
        all.chilled_water = WaterOverride::at(-20.0).unwrap();
    }),
    given("a heating valve that leaks all", [5.0, 5.5], |all| {
        all.actuators.heating_valve = ActuatorOverrides::default().floor(1.0).unwrap();
    }),
    given("noise of 0.5 K on the supply air", [6.0, 6.5], |all| {
        all.supply_air = SensorOverrides::default().noisy(0.5, 3).unwrap();
    }),
    given("a zone that is frozen", [7.5, 8.0], |all| {
        all.zones[0].temperature = SensorOverrides::default().frozen();
    }),
    given("an airflow that drops out", [9.0, 9.5], |all| {
        all.zones[2].airflow = SensorOverrides::default().dropped_out();
    }),
    given("a fan that stands still", [10.0, 10.2], |all| {
        all.fan.stopped = true;
    }),
    given("a status that reads off", [11.0, 11.2], |all| {
        all.fan.status = Some(false);
    }),
    given(
        "outdoor air that reads 19.5 K too warm",
        [12.0, 17.5],
        |all| {
            all.outdoor_air = SensorOverrides::default().biased(19.5).unwrap();
        },
    ),
    given("a box damper stuck at 7 %", [13.5, 14.0], |all| {
        all.actuators.box_dampers[1] = ActuatorOverrides::default().stuck(0.07).unwrap();
    }),
];

/// Goes on with `fold` over the points after each step of a day, and asks `overrides` for those of a step that begins at a
/// time of day.
fn day(
    mut fold: Fold,
    of: &Defaults,
    day_type: usize,
    overrides: impl Fn(u64) -> Overrides,
) -> Fold {
    let (day, zone_temperatures) = of.days[day_type];
    let start = Start {
        zone_temperatures,
        ..DayType::ALL[day_type].start(of.tuning.water)
    };
    let mut plant = Plant::new(of.params, day, start).unwrap();
    let mut loops = Loops::new(of.tuning, 0, &plant).unwrap();
    for step in 1..=DAY_MS / STEP_MS {
        let input = |moment: Moment<'_>| StepInput {
            overrides: overrides(moment.time_of_day_ms),
            ..loops.input(moment)
        };
        plant.advance_to(step * STEP_MS, input).unwrap();
        for (_, _, value) in loops.points(plant.moment()).iter() {
            // What kind of value it is goes first. So a reading that is missing is no number, whichever one.
            match value {
                None => fold.take_bytes([0]),
                Some(Value::Real(value)) => {
                    fold.take_bytes([1]);
                    fold.take_bytes(value.to_le_bytes());
                }
                Some(Value::Bool(value)) => fold.take_bytes([2, u8::from(value)]),
                Some(Value::Int(value)) => fold.take_bytes([3, value]),
            }
        }
    }
    fold
}

fn three_days(of: &Defaults) -> Fold {
    (0..3).fold(Fold::START, |fold, day_type| {
        day(fold, of, day_type, |_| Overrides::default())
    })
}

/// The fourth run behind the three in `fold`, without the override number `left_out`, if there is one.
fn day_of_overrides(fold: Fold, of: &Defaults, left_out: Option<usize>) -> Fold {
    day(fold, of, 0, |time_of_day_ms| {
        let hour = time_of_day_ms as f64 / HOUR_MS as f64;
        let mut all = Overrides::default();
        for (number, given) in EACH_OVERRIDE_ONCE.iter().enumerate() {
            let [from, to] = given.hours;
            if (from..to).contains(&hour) && left_out != Some(number) {
                (given.to)(&mut all);
            }
        }
        all
    })
}

fn version(of: &Defaults) -> String {
    format!("{:016x}", day_of_overrides(three_days(of), of, None).0)
}

/// When this is red, the plant serves other values than it did. If that is meant, the number on the left goes into `VERSION`,
/// and into every case file of this repository. `docs/testing.md`, "The gate plant", has the steps.
#[test]
fn the_plant_with_its_defaults_has_the_version_that_is_kept() {
    for run in ["first", "second"] {
        assert_eq!(version(&Defaults::kept()), VERSION, "the {run} run");
    }
}

/// What a default belongs to, and a small change of it.
type Change = (&'static str, fn(&mut Defaults));

#[test]
fn another_default_of_the_plant_of_the_loops_or_of_a_day_gives_another_version() {
    let changes: [Change; 5] = [
        ("Params", |of| of.params.fan_rise += 0.001),
        ("Tuning", |of| of.tuning.zone_heating.gain += 0.001),
        ("the outdoor air of a day", |of| {
            of.days[1].0.outdoor_air[13] += 0.001;
        }),
        ("the gains of a day", |of| of.days[2].0.gains[9] += 0.001),
        ("where a day begins", |of| of.days[0].1[4] += 0.001),
    ];
    for (what, change) in changes {
        let mut of = Defaults::kept();
        change(&mut of);
        assert_ne!(version(&of), VERSION, "{what}");
    }
}

#[test]
fn each_of_the_eleven_overrides_is_in_the_version() {
    let of = Defaults::kept();
    let three_days = three_days(&of);
    let without = |left_out| format!("{:016x}", day_of_overrides(three_days, &of, left_out).0);
    assert_eq!(without(None), VERSION);
    for (number, given) in EACH_OVERRIDE_ONCE.iter().enumerate() {
        assert_ne!(without(Some(number)), VERSION, "{}", given.what);
    }
}
