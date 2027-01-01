//! The same bytes of the loops in every run and on every kind of machine: a run against a digest of its own.

use kelva_bench_plant::{
    DAY_MS, Hours, Loops, Moment, NoiseSizes, Pi, Plant, ResetEnd, Setpoints, Tuning, ZoneControl,
};

use crate::digest::run_of_the_digest;
use crate::made_up::{HOUR_MS, water};
use crate::readable::{Fold, assert_finite, assert_loops_finite, values_of_loops};

/// 30 hours from 18:00 on, so over midnight.
const UNTIL_MS: u64 = DAY_MS + 6 * HOUR_MS;

/// The fold over the state and everything of `readable::values_of_loops`, at the beginning of each step of the run
/// below.
///
/// It moves when the loops, the sensors or the physics change, and then the pull request says why. `docs/testing.md`,
/// "The gate plant", has the steps.
const DIGEST: u64 = 13_710_319_944_800_307_229;

/// Every number is written here and none is a default, so a default that is tuned later does not move the digest. The
/// plant and the day are those of `digest.rs`: from -7 °C to 32 °C within one day.
fn tuning_of_the_digest() -> Tuning {
    let pi = |gain, integral_s| Pi { gain, integral_s };
    let pair = |heating, cooling| Setpoints { heating, cooling };
    let reset_end = |outdoor_air, supply_air| ResetEnd {
        outdoor_air,
        supply_air,
    };
    Tuning {
        hours: Hours {
            morning_start_ms: 4 * HOUR_MS,
            occupied_from_ms: 6 * HOUR_MS,
            occupied_until_ms: 22 * HOUR_MS,
        },
        occupied: pair(20.7, 23.9),
        night: pair(13.1, 31.3),
        supply_air_reset: [reset_end(-4.3, 19.2), reset_end(21.7, 11.9)],
        supply_air: pi(0.031, 97.0),
        zone_heating: pi(0.43, 710.0),
        zone_cooling: pi(0.37, 830.0),
        flow: pi(0.29, 71.0),
        idle_band: 0.13,
        economizer_hysteresis: 1.7,
        least_outdoor_air: 0.21,
        least_airflow: 0.17,
        heating_airflow: 0.61,
        noise: NoiseSizes {
            air: 0.11,
            zone: 0.07,
            airflow: 5.3,
        },
        water: water(63.0, 6.3),
    }
}

/// The run in calls that lie `every_ms` apart. `each` sees the loops in each step, after they gave its commands.
fn digest_of(every_ms: u64, seed: u64, mut each: impl FnMut(Moment<'_>, &Loops)) -> Fold {
    let (mut plant, mut fold): (Plant, _) = (run_of_the_digest(), Fold::START);
    let mut loops = Loops::new(tuning_of_the_digest(), seed, &plant).unwrap();
    fold.take_all(values_of_loops(
        &loops.readings(plant.moment()),
        loops.control(),
    ));
    let mut until_ms = 0;
    while until_ms < UNTIL_MS {
        until_ms = (until_ms + every_ms).min(UNTIL_MS);
        plant
            .advance_to(until_ms, |moment| {
                let input = loops.input(moment);
                fold.take(moment.state);
                fold.take_all(values_of_loops(&loops.readings(moment), loops.control()));
                each(moment, &loops);
                input
            })
            .unwrap();
    }
    fold
}

const SEED: u64 = 20_270_101;

#[test]
fn every_run_of_the_loops_gives_the_bytes_of_the_digest_that_is_kept() {
    for run in ["first", "second"] {
        assert_eq!(
            digest_of(UNTIL_MS, SEED, |_, _| ()),
            Fold(DIGEST),
            "the {run} run"
        );
    }
}

#[test]
fn the_loops_give_the_same_bytes_however_the_calls_are_spaced_and_others_with_another_seed() {
    let in_one_call = digest_of(DAY_MS, SEED, |_, _| ());
    for every_ms in [7_300, 60_000] {
        assert_eq!(
            digest_of(every_ms, SEED, |_, _| ()),
            in_one_call,
            "calls of {every_ms} ms"
        );
    }
    assert_ne!(digest_of(DAY_MS, SEED + 1, |_, _| ()), in_one_call);
}

/// A digest says nothing about a branch that its run never took. One is missing here: when the occupancy begins, the
/// damper always stands below its new least opening. The other cases of that are in `supply_air.rs`.
#[test]
fn the_run_of_the_loops_takes_every_branch_with_every_value_finite() {
    let mut seen = [0_u32; 17];
    let mut before = None;
    digest_of(DAY_MS, SEED, |moment, loops| {
        let control = loops.control();
        assert_finite(moment.state);
        assert_loops_finite(&loops.readings(moment), control);
        let commands = &control.commands;
        let of = |any: fn(&ZoneControl) -> bool| control.zones.iter().any(any);
        let least = 0.21;
        let before = before.replace(*control).unwrap_or(*control);
        let changed = before.economizer != control.economizer;
        let begins = before.least_outdoor_air < control.least_outdoor_air;
        let cases = [
            !control.fan,
            control.fan && !moment.state.fan_status(),
            !control.fan && moment.state.fan_status(),
            commands.heating_valve > 0.0,
            commands.heating_valve == 0.0
                && commands.cooling_valve == 0.0
                && commands.outdoor_damper == least,
            commands.outdoor_damper > least && commands.outdoor_damper < 1.0,
            commands.cooling_valve > 0.0 && control.economizer,
            commands.cooling_valve > 0.0 && !control.economizer,
            changed && control.economizer,
            changed && !control.economizer,
            begins && before.commands.outdoor_damper > 0.0,
            of(|zone| zone.heating.output == 1.0),
            of(|zone| zone.heating.output > 0.0 && zone.heating.output < 1.0),
            of(|zone| zone.cooling.output == 1.0),
            of(|zone| zone.cooling.output > 0.0 && zone.cooling.output < 1.0),
            of(|zone| zone.flow.output < 0.0),
            of(|zone| zone.flow.output > 0.0),
        ];
        for (seen, case) in seen.iter_mut().zip(cases) {
            *seen += u32::from(case);
        }
    });
    println!("{seen:?}");
    assert!(seen.iter().all(|&steps| steps > 0), "{seen:?}");
}
