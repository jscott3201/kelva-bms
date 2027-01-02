//! What is refused, with the reason, and where the plant stands after it.

use kelva_bench_plant::{
    ActuatorOverrides, AdvanceError, DAY_MS, Day, FAN_MOST_S, Openings, OutOfRange, Params, Plant,
    STEP_MS, SensorOverrides, SetupError, Start, StepInput, Water, WaterOverride,
};

use crate::made_up::{WATER, params, run, start, steady_day, water};

/// A number that the plant is given, by the name that a refusal has for it, with the least and the most that it may be.
pub type Number<'a> = (&'static str, Option<usize>, &'a mut f64, (f64, f64));

pub const PART: (f64, f64) = (0.0, 1.0);
pub const FROM_ZERO: (f64, f64) = (0.0, 1e9);
/// What a balance divides by may not be 0.
pub const ABOVE_ZERO: (f64, f64) = (1e-9, 1e9);
pub const TEMPERATURE: (f64, f64) = (-273.15, 1_000.0);

// Each of these takes its struct apart without a rest, so a number that comes later cannot be forgotten here.

fn of_params(params: &mut Params) -> Vec<Number<'_>> {
    let Params {
        air_heat,
        fan_rise,
        // It has a test of its own below.
        fan_s: _,
        outdoor_damper_s,
        box_damper_s,
        valve_s,
        coil_s,
        heating,
        cooling,
        reheat,
        zones,
    } = params;
    let mut all = vec![
        ("heat of the air", None, air_heat, ABOVE_ZERO),
        ("rise of the fan", None, fan_rise, FROM_ZERO),
        (
            "lag of the outdoor air damper",
            None,
            outdoor_damper_s,
            FROM_ZERO,
        ),
        ("lag of the box dampers", None, box_damper_s, FROM_ZERO),
        ("lag of the valves", None, valve_s, FROM_ZERO),
        ("lag of the coils", None, coil_s, FROM_ZERO),
    ];
    for (effectiveness, capacity, coil) in [
        (
            "effectiveness of the heating coil",
            "capacity of the heating coil",
            heating,
        ),
        (
            "effectiveness of the cooling coil",
            "capacity of the cooling coil",
            cooling,
        ),
        (
            "effectiveness of the reheat coils",
            "capacity of the reheat coils",
            reheat,
        ),
    ] {
        all.push((effectiveness, None, &mut coil.effectiveness, PART));
        all.push((capacity, None, &mut coil.capacity, FROM_ZERO));
    }
    for (i, zone) in zones.iter_mut().enumerate() {
        let mut add = |what, value, range| all.push((what, Some(i), value, range));
        add("heat capacity of zone", &mut zone.heat_capacity, ABOVE_ZERO);
        add("envelope of zone", &mut zone.envelope, FROM_ZERO);
        add(
            "design airflow of zone",
            &mut zone.design_airflow,
            ABOVE_ZERO,
        );
        add("gains factor of zone", &mut zone.gains_factor, FROM_ZERO);
    }
    all
}

fn each_of<'a>(
    what: &'static str,
    values: &'a mut [f64],
    range: (f64, f64),
) -> impl Iterator<Item = Number<'a>> {
    let places = values.iter_mut().enumerate();
    places.map(move |(i, value)| (what, Some(i), value, range))
}

fn of_day(day: &mut Day) -> Vec<Number<'_>> {
    let Day { outdoor_air, gains } = day;
    let outdoor_air = each_of("outdoor air at hour", outdoor_air, TEMPERATURE);
    outdoor_air
        .chain(each_of("gains at hour", gains, (-1e9, 1e9)))
        .collect()
}

fn of_openings(openings: &mut Openings) -> Vec<Number<'_>> {
    let Openings {
        outdoor_damper,
        heating_valve,
        cooling_valve,
        box_dampers,
        reheat_valves,
    } = openings;
    let mut all = vec![
        ("outdoor air damper", None, outdoor_damper, PART),
        ("heating valve", None, heating_valve, PART),
        ("cooling valve", None, cooling_valve, PART),
    ];
    all.extend(each_of("box damper", box_dampers, PART));
    all.extend(each_of("reheat valve", reheat_valves, PART));
    all
}

pub fn of_water(water: &mut Water) -> Vec<Number<'_>> {
    let Water { hot, chilled } = water;
    vec![
        ("hot water", None, hot, TEMPERATURE),
        ("chilled water", None, chilled, TEMPERATURE),
    ]
}

fn of_start(start: &mut Start) -> Vec<Number<'_>> {
    let Start {
        time_of_day_ms: _,
        fan,
        positions,
        water,
        zone_temperatures,
    } = start;
    let mut all = vec![("state of the fan", None, fan, PART)];
    all.extend(of_openings(positions));
    all.extend(of_water(water));
    all.extend(each_of("zone", zone_temperatures, TEMPERATURE));
    all
}

/// Sets each number of `good` by itself to what it may not be, and to both ends of what it may be.
pub fn each_number<T: Copy>(
    good: T,
    numbers: fn(&mut T) -> Vec<Number<'_>>,
    refused: impl Fn(T) -> Option<OutOfRange>,
) {
    for i in 0..numbers(&mut { good }).len() {
        let (what, place, _, (least, most)) = numbers(&mut { good }).swap_remove(i);
        let refused_with = |value| {
            let mut given = good;
            *numbers(&mut given).swap_remove(i).2 = value;
            refused(given)
        };
        let (under, over) = (least - 1e-3 * (1.0 + least.abs()), most * 1.001);
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, under, over] {
            let of = refused_with(value).unwrap();
            assert_eq!(
                (of.what, of.place, of.least, of.most),
                (what, place, least, most)
            );
            assert_eq!(of.value.to_bits(), value.to_bits(), "{of:?}");
        }
        for value in [least, most] {
            assert_eq!(refused_with(value), None, "{what} {place:?} of {value}");
        }
    }
}

fn refused(params: Params, day: Day, start: Start) -> Option<SetupError> {
    Plant::new(params, day, start).err()
}

#[test]
fn a_parameter_that_breaks_a_balance_is_refused_by_name() {
    each_number(params(), of_params, |params| {
        refused(params, steady_day(0.0, 1.0), start()).map(|refused| match refused {
            SetupError::Parameter(of) => of,
            other => panic!("{other:?}"),
        })
    });
}

#[test]
fn a_fan_too_slow_to_be_proven_in_the_second_step_is_refused_for_that() {
    let with = |fan_s| refused(Params { fan_s, ..params() }, steady_day(0.0, 1.0), start());
    assert_eq!(with(0.0), None);
    assert_eq!(with(FAN_MOST_S), None);
    for seconds in [20.001, 300.0, f64::INFINITY] {
        assert_eq!(with(seconds), Some(SetupError::FanTooSlow { seconds }));
    }
    for seconds in [-0.001, f64::NAN] {
        let Some(SetupError::Parameter(of)) = with(seconds) else {
            panic!("{seconds}")
        };
        assert_eq!((of.what, of.least, of.most), ("lag of the fan", 0.0, 20.0));
    }
}

#[test]
fn a_table_with_a_value_that_is_no_number_is_refused_with_its_hour() {
    each_number(steady_day(0.0, 1.0), of_day, |day| {
        refused(params(), day, start()).map(|refused| match refused {
            SetupError::Day(of) => of,
            other => panic!("{other:?}"),
        })
    });
}

#[test]
fn a_start_with_a_value_that_is_no_number_or_out_of_range_is_refused_by_name() {
    each_number(start(), of_start, |start| {
        refused(params(), steady_day(0.0, 1.0), start).map(|refused| match refused {
            SetupError::Start(of) => of,
            other => panic!("{other:?}"),
        })
    });
}

#[test]
fn a_start_outside_the_day_is_refused() {
    let at = |time_of_day_ms| {
        let start = Start {
            time_of_day_ms,
            ..start()
        };
        refused(params(), steady_day(0.0, 1.0), start)
    };
    assert_eq!(at(DAY_MS - 1), None);
    for ms in [DAY_MS, u64::MAX] {
        assert_eq!(at(ms), Some(SetupError::TimeOfDay { ms }));
    }
}

#[test]
fn a_command_or_a_water_temperature_that_is_no_number_or_out_of_range_is_refused_by_name() {
    let refused = |commands, water| {
        let mut plant = Plant::new(params(), steady_day(0.0, 1.0), start()).unwrap();
        plant
            .advance_to(STEP_MS, |_| StepInput::new(true, commands, water))
            .err()
    };
    each_number(Openings::CLOSED, of_openings, |commands| {
        refused(commands, WATER).map(|refused| match refused {
            AdvanceError::Command { step: 0, of } => of,
            other => panic!("{other:?}"),
        })
    });
    each_number(WATER, of_water, |water| {
        refused(Openings::CLOSED, water).map(|refused| match refused {
            AdvanceError::Water { step: 0, of } => of,
            other => panic!("{other:?}"),
        })
    });
}

/// A call over a whole hour whose input is bad in the middle of it.
#[test]
fn after_a_refused_command_the_plant_stands_at_the_last_step_that_was_done() {
    let good = Openings {
        outdoor_damper: 0.4,
        heating_valve: 0.6,
        box_dampers: [0.2, 0.4, 0.6, 0.8, 1.0],
        ..Openings::CLOSED
    };
    let bad = Openings {
        heating_valve: f64::NAN,
        ..good
    };
    let too_cold = Water {
        chilled: -300.0,
        ..WATER
    };
    let good = StepInput::new(true, good, WATER);
    let made = || Plant::new(Params::default(), steady_day(-5.0, 1.0), start()).unwrap();
    for bad in [
        StepInput::new(true, bad, WATER),
        StepInput {
            water: too_cold,
            ..good
        },
    ] {
        let mut plant = made();
        // A time between two steps, so that the plant stands past the last one.
        plant.advance_to(25_000, |_| good).unwrap();
        let mut asked = Vec::new();
        let mut until_bad_at = |plant: &mut Plant, until_ms, number| {
            let moved = plant.advance_to(until_ms, |moment| {
                asked.push(moment.step);
                if moment.step == number { bad } else { good }
            });
            match moved {
                Err(AdvanceError::Command { step, .. } | AdvanceError::Water { step, .. }) => {
                    assert_eq!(step, number);
                }
                other => panic!("{other:?}"),
            }
        };
        // Refused at once: nothing was done, and the time of the call before stands.
        until_bad_at(&mut plant, 3_600_000, 2);
        assert_eq!(plant.state(), &run(&mut made(), 2, good));
        let earlier = plant.advance_to(24_999, |_| good);
        assert_eq!(
            earlier,
            Err(AdvanceError::Earlier {
                stands_at_ms: 25_000,
                until_ms: 24_999
            })
        );
        // Refused after 98 more steps: the plant stands at the end of the last, 1,000 s, and not at the hour.
        until_bad_at(&mut plant, 3_600_000, 100);
        assert_eq!(plant.moment().step, 100);
        assert_eq!(plant.state(), &run(&mut made(), 100, good));
        let earlier = plant.advance_to(999_999, |_| good);
        assert_eq!(
            earlier,
            Err(AdvanceError::Earlier {
                stands_at_ms: 1_000_000,
                until_ms: 999_999
            })
        );
        // The same number is asked for again, and the run goes on as if nothing had been refused.
        until_bad_at(&mut plant, 1_010_000, 100);
        assert!(
            asked
                .iter()
                .copied()
                .eq([2].into_iter().chain(2..=100).chain([100]))
        );
        plant.advance_to(3_600_000, |_| good).unwrap();
        assert_eq!(plant.state(), &run(&mut made(), 360, good));
    }
}

/// Each form of a message, from a plant that refused.
#[test]
fn a_refusal_says_what_was_wrong() {
    let made = |params, day, start| refused(params, day, start).unwrap().to_string();
    let (good, day) = (params(), steady_day(0.0, 1.0));
    let (mut valves, mut slow_fan, mut no_gains) = (good, good, day);
    valves.valve_s = -1.0;
    slow_fan.fan_s = 21.0;
    no_gains.gains[7] = f64::NAN;
    let (mut fan, mut next_day) = (start(), start());
    fan.fan = 2.0;
    next_day.time_of_day_ms = DAY_MS;

    let mut plant = Plant::new(good, day, start()).unwrap();
    let mut moved = |until_ms, box_damper, chilled| {
        let mut commands = Openings::CLOSED;
        commands.box_dampers[3] = box_damper;
        let input = StepInput::new(true, commands, water(54.5, chilled));
        plant
            .advance_to(until_ms, |_| input)
            .map_err(|refused| refused.to_string())
    };
    moved(20_000, 1.0, 4.5).unwrap();

    for (says, expected) in [
        (
            made(valves, day, start()),
            "a parameter of the plant breaks a balance: lag of the valves is -1, and may be from 0 to 1000000000",
        ),
        (
            made(slow_fan, day, start()),
            "the time constant of the fan is 21 s, and may be 20 s at most",
        ),
        (
            made(good, no_gains, start()),
            "a table of the day cannot be used: gains at hour 7 is NaN, and may be from -1000000000 to 1000000000",
        ),
        (
            made(good, day, fan),
            "the plant cannot start: state of the fan is 2, and may be from 0 to 1",
        ),
        (
            made(good, day, next_day),
            "the plant cannot start 86400000 ms after midnight: a day has 86400000 ms",
        ),
        (
            moved(5_000, 1.0, 4.5).unwrap_err(),
            "the plant stands at 20000 ms and cannot go back to 5000 ms",
        ),
        (
            moved(30_000, 1.5, 4.5).unwrap_err(),
            "a command of inner step 2 is refused: box damper 3 is 1.5, and may be from 0 to 1",
        ),
        (
            moved(30_000, 1.0, -300.0).unwrap_err(),
            "the water of inner step 2 is refused: chilled water is -300, and may be from -273.15 to 1000",
        ),
    ] {
        assert_eq!(says, expected);
    }
}

/// Each number that an override is made from, by the name that its refusal has, with the ends of its range. What is
/// just outside is refused, and so is what is not finite.
#[test]
fn no_override_is_made_from_a_number_that_it_may_not_have() {
    type Made = fn(f64) -> Result<(), OutOfRange>;
    let finite = (f64::MIN, f64::MAX);
    let all: [(&str, Made, (f64, f64)); 6] = [
        (
            "bias of a sensor",
            |it| SensorOverrides::default().biased(it).map(|_| ()),
            (-1_000.0, 1_000.0),
        ),
        (
            "size of an added noise",
            |it| SensorOverrides::default().noisy(it, 7).map(|_| ()),
            (0.0, 1_000.0),
        ),
        (
            "held command",
            |it| ActuatorOverrides::default().held(it).map(|_| ()),
            PART,
        ),
        (
            "stuck position",
            |it| ActuatorOverrides::default().stuck(it).map(|_| ()),
            PART,
        ),
        (
            "floor of a position",
            |it| ActuatorOverrides::default().floor(it).map(|_| ()),
            PART,
        ),
        (
            "temperature of the water",
            |it| WaterOverride::at(it).map(|_| ()),
            finite,
        ),
    ];
    for (what, made, (least, most)) in all {
        for value in [least, most] {
            assert_eq!(made(value), Ok(()), "{what} {value}");
        }
        let (under, over) = (least.next_down(), most.next_up());
        for value in [under, over, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let of = made(value).unwrap_err();
            assert_eq!(
                (of.what, of.place, of.least, of.most),
                (what, None, least, most)
            );
            assert_eq!(of.value.to_bits(), value.to_bits());
        }
    }
    let says = SensorOverrides::default().biased(-1_000.5).unwrap_err();
    assert_eq!(
        says.to_string(),
        "bias of a sensor is -1000.5, and may be from -1000 to 1000"
    );
    for (value, says) in [
        (
            f64::NAN,
            "temperature of the water is NaN, and has to be finite",
        ),
        (
            f64::NEG_INFINITY,
            "temperature of the water is -inf, and has to be finite",
        ),
    ] {
        assert_eq!(WaterOverride::at(value).unwrap_err().to_string(), says);
    }
}
