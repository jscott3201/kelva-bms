//! What the sensors read: the noise by its numbers, and each signal for itself.

use kelva_bench_plant::{
    Loops, Moment, NoiseSizes, Openings, Plant, Readings, Start, State, StepInput, Tuning, draw,
    noise,
};

use crate::made_up::{WATER, params, start, steady_day, tuning};

const SIZES: NoiseSizes = NoiseSizes {
    air: 0.5,
    zone: 0.25,
    airflow: 8.0,
};

/// SplitMix64 as it is published: a state that goes on with each draw.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[test]
fn a_draw_gives_the_published_numbers_of_its_generator() {
    let published = [
        6_457_827_717_110_365_317,
        3_203_168_211_198_807_973,
        9_817_491_932_198_370_423,
    ];
    assert_eq!([1, 2, 3].map(|nth| draw(1_234_567, nth)), published);
    let mut state = 1_234_567;
    assert_eq!([(); 3].map(|()| next(&mut state)), published);
}

#[test]
fn noise_is_twelve_even_draws_less_six_from_its_three_numbers_alone() {
    for (seed, signal, step) in [(0, 0, 0), (7, 3, 1), (7, 4, 8_640), (u64::MAX, 18, 25_919)] {
        // A mix without a draw is a draw from a state that is one addition behind.
        let mixed = |it: u64| next(&mut it.wrapping_sub(0x9e37_79b9_7f4a_7c15));
        let mut state = mixed(mixed(seed) ^ signal);
        for _ in 0..12 * step {
            next(&mut state);
        }
        let mut sum = 0.0;
        for _ in 0..12 {
            sum += (next(&mut state) >> 11) as f64 / 9_007_199_254_740_992.0;
        }
        assert_eq!(noise(seed, signal, step), sum - 6.0);
    }
    // The product of twelve and the step has no room in 64 bits, and the noise is there all the same.
    assert!(noise(7, 3, u64::MAX).abs() < 6.0);
}

#[test]
fn noise_has_the_mean_0_and_the_size_1() {
    let steps = 100_000;
    let (mut sum, mut squares, mut furthest) = (0.0, 0.0, 0.0);
    for step in 0..steps {
        let it = noise(1, 0, step);
        sum += it;
        squares += it * it;
        furthest = f64::max(furthest, it.abs());
    }
    let (mean, size) = (sum / steps as f64, (squares / steps as f64).sqrt());
    assert!(
        mean.abs() < 0.01 && (size - 1.0).abs() < 0.01,
        "{mean} {size}"
    );
    assert!((3.5..6.0).contains(&furthest), "{furthest}");
}

/// A plant that runs, with five boxes that differ, and every true value its own.
fn running() -> Plant {
    let positions = Openings {
        outdoor_damper: 0.4,
        heating_valve: 0.3,
        box_dampers: [0.5; 5],
        reheat_valves: [0.1, 0.2, 0.3, 0.4, 0.5],
        ..Openings::CLOSED
    };
    let start = Start {
        fan: 1.0,
        positions,
        ..start()
    };
    Plant::new(params(), steady_day(4.0, 0.0), start).unwrap()
}

fn read(noise: NoiseSizes, seed: u64, state: &State, step: u64) -> Readings {
    let tuning = Tuning { noise, ..tuning() };
    let loops = Loops::new(tuning, seed, &running()).unwrap();
    loops.readings(Moment {
        state,
        given: &StepInput::new(false, Openings::CLOSED, WATER),
        step,
        time_of_day_ms: 0,
    })
}

/// The 19 readings in the order of their numbers.
pub fn by_number(readings: &Readings) -> Vec<f64> {
    let zones = &readings.zones;
    let mut all = vec![
        readings.outdoor_air,
        readings.return_air,
        readings.mixed_air,
        readings.supply_air,
    ];
    all.extend(zones.map(|zone| zone.temperature));
    all.extend(zones.map(|zone| zone.airflow));
    all.extend(zones.map(|zone| zone.discharge_air));
    all
}

/// What is true of each of the 19 in the order of their numbers, and the size of the noise of its sensor.
pub fn true_values(state: &State, sizes: &NoiseSizes) -> Vec<(f64, f64)> {
    let NoiseSizes { air, zone, airflow } = *sizes;
    let mut of = vec![
        (state.outdoor_air, air),
        (state.return_air, air),
        (state.mixed_air, air),
        (state.supply_air, air),
    ];
    of.extend(state.zones.map(|it| (it.temperature, zone)));
    of.extend(state.zones.map(|it| (it.airflow, airflow)));
    of.extend(state.zones.map(|it| (it.reheat.leaving_air, air)));
    of
}

#[test]
fn each_of_the_19_sensors_reads_its_true_value_with_the_noise_of_its_own_number() {
    let state = *running().state();
    let of = true_values(&state, &SIZES);
    for step in [0, 1, 8_640] {
        let readings = by_number(&read(SIZES, 7, &state, step));
        assert_eq!(readings.len(), 19);
        for (signal, (reading, (value, size))) in readings.iter().zip(&of).enumerate() {
            let expected = value + size * noise(7, signal as u64, step);
            assert_eq!(*reading, expected, "sensor {signal} after step {step}");
        }
    }
}

#[test]
fn a_signal_that_changes_or_has_no_noise_moves_no_other() {
    let state = *running().state();
    let mut changed = state;
    changed.return_air += 5.0;
    changed.zones[2].airflow += 50.0;
    let without_zones = NoiseSizes { zone: 0.0, ..SIZES };
    for step in 0..100 {
        let all = by_number(&read(SIZES, 7, &state, step));
        let differ = |others: Readings| -> Vec<usize> {
            let others = by_number(&others);
            (0..19).filter(|&i| all[i] != others[i]).collect()
        };
        assert_eq!(differ(read(SIZES, 7, &changed, step)), [1, 11]);
        assert_eq!(
            differ(read(without_zones, 7, &state, step)),
            [4, 5, 6, 7, 8]
        );
        let every: Vec<_> = (0..19).collect();
        assert_eq!(differ(read(SIZES, 8, &state, step)), every, "another seed");
    }
}

#[test]
fn an_airflow_reads_0_where_its_noise_is_below_it_and_the_fan_status_has_none() {
    let mut state = *running().state();
    for zone in &mut state.zones {
        zone.airflow = 0.0;
    }
    (state.supply_air, state.outdoor_air) = (0.0, 0.0);
    let (mut at_0, mut below) = (0, 0);
    for step in 0..1_000 {
        state.fan = if step % 2 == 0 { 0.5 } else { 0.499 };
        let readings = read(SIZES, 7, &state, step);
        assert_eq!(readings.fan_status, step % 2 == 0);
        for zone in &readings.zones {
            assert!(zone.airflow >= 0.0);
            at_0 += u32::from(zone.airflow == 0.0);
        }
        // A temperature may well be below 0.
        below += u32::from(readings.supply_air < 0.0);
    }
    assert!((2_300..2_700).contains(&at_0), "{at_0} of 5,000");
    assert!((450..550).contains(&below), "{below} of 1,000");
}
