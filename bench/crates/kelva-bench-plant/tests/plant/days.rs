//! Three days of each type without a fault: what "well controlled" is, in numbers.

use kelva_bench_plant::{
    Control, DAY_MS, DayType, Limit, Loops, Params, Plant, STEP_MS, State, Tuning, ZONES, Zone,
};

use crate::made_up::QUIET;
use crate::readable::assert_loops_finite;

const SEED: u64 = 1;

/// What is counted over one day, from midnight to midnight.
#[derive(Clone, Debug, Default)]
struct Record {
    /// Steps that began while the building was occupied.
    occupied: u32,
    /// Those of them in which each zone was within 0.5 K of its setpoints, by its true temperature.
    in_range: [u32; ZONES],
    /// For how many occupied steps without a break each coil has been at its capacity, and the most of any.
    at_capacity: [u32; 2 + ZONES],
    longest_at_capacity: u32,
    /// How often the command of the outdoor air damper left its least opening while the building was occupied.
    left_the_least: u32,
    at_the_least: bool,
    fan_starts: u32,
    changeovers: u32,
    /// Steps with the fan off in which a zone was not within its setpoints of the night.
    needed_at_night: u32,
    /// Each zone at the beginning and at the end of the day, °C.
    began: [f64; ZONES],
    ended: [f64; ZONES],
}

impl Record {
    /// One step: the state at its beginning, and where the loops stood before and after they saw it.
    fn take(&mut self, state: &State, tuning: &Tuning, before: &Control, control: &Control) {
        let commands = &control.commands;
        assert!(
            commands.heating_valve == 0.0 || commands.cooling_valve == 0.0,
            "{commands:?}"
        );
        for (valve, zone) in commands.reheat_valves.iter().zip(&control.zones) {
            assert_eq!(*valve, zone.heating.output);
        }
        let night = tuning.night.heating..tuning.night.cooling;
        let needs_the_fan = |zone: &Zone| !night.contains(&zone.temperature);
        self.needed_at_night += u32::from(!control.fan && state.zones.iter().any(needs_the_fan));
        self.fan_starts += u32::from(control.fan && !before.fan);
        self.changeovers += u32::from(control.economizer != before.economizer);
    }

    fn take_occupied(&mut self, state: &State, tuning: &Tuning, control: &Control) {
        self.occupied += 1;
        let range = control.setpoints.heating - 0.5..=control.setpoints.cooling + 0.5;
        for (in_range, zone) in self.in_range.iter_mut().zip(&state.zones) {
            *in_range += u32::from(range.contains(&zone.temperature));
        }
        let reheat = state.zones.iter().map(|zone| &zone.reheat);
        let coils = [&state.heating, &state.cooling].into_iter().chain(reheat);
        for (steps, coil) in self.at_capacity.iter_mut().zip(coils) {
            let at_it = coil.limit == Limit::Capacity;
            *steps = if at_it { *steps + 1 } else { 0 };
            self.longest_at_capacity = self.longest_at_capacity.max(*steps);
        }
        let at_the_least = control.commands.outdoor_damper == tuning.least_outdoor_air;
        self.left_the_least += u32::from(self.at_the_least && !at_the_least);
        self.at_the_least = at_the_least;
    }

    /// The part of the occupied time that the worst zone was in its range.
    fn least_in_range(&self) -> f64 {
        let steps = self.in_range.into_iter().min().unwrap();
        f64::from(steps) / f64::from(self.occupied)
    }
}

/// Three days in a row in one run, over two midnights.
fn three_days(day_type: DayType, tuning: Tuning, seed: u64) -> Vec<Record> {
    let start = day_type.start(tuning.water);
    let mut plant = Plant::new(Params::default(), day_type.day(), start).unwrap();
    let mut loops = Loops::new(tuning, seed, &plant).unwrap();
    let mut days = Vec::new();
    for day in 1..=3 {
        let mut record = Record {
            began: plant.state().zones.map(|zone| zone.temperature),
            ..Record::default()
        };
        plant
            .advance_to(day * DAY_MS, |moment| {
                let before = *loops.control();
                let input = loops.input(moment);
                assert_loops_finite(&loops.readings(moment), loops.control());
                record.take(moment.state, &tuning, &before, loops.control());
                let hours = tuning.hours;
                if (hours.occupied_from_ms..hours.occupied_until_ms)
                    .contains(&moment.time_of_day_ms)
                {
                    record.take_occupied(moment.state, &tuning, loops.control());
                }
                input
            })
            .unwrap();
        record.ended = plant.state().zones.map(|zone| zone.temperature);
        days.push(record);
    }
    days
}

const HOUR: u32 = 3_600_000 / STEP_MS as u32;

#[test]
fn three_days_of_each_type_keep_every_zone_in_range_and_no_coil_at_its_capacity() {
    for day_type in DayType::ALL {
        for (day, record) in three_days(day_type, Tuning::default(), SEED)
            .iter()
            .enumerate()
        {
            let context = format!("{day_type:?}, day {day}: {record:?}");
            assert_eq!(record.occupied, 11 * HOUR);
            assert!(record.least_in_range() >= 0.95, "{context}");
            assert!(record.longest_at_capacity <= HOUR, "{context}");
            // To its least opening when it gets warm, and back in the evening: no noise comes in between.
            let changeovers = if day_type == DayType::Summer { 2 } else { 0 };
            assert_eq!(record.changeovers, changeovers, "{context}");
            assert_eq!(
                (record.fan_starts, record.needed_at_night),
                (1, 0),
                "{context}"
            );
            for (began, ended) in record.began.iter().zip(&record.ended) {
                assert!((ended - began).abs() <= 0.5, "{context}");
            }
        }
    }
}

/// So the line above can see what it is for.
#[test]
fn without_a_morning_start_every_winter_day_is_out_of_range() {
    let mut tuning = Tuning::default();
    tuning.hours.morning_start_ms = tuning.hours.occupied_from_ms;
    for record in three_days(DayType::Winter, tuning, SEED) {
        assert!(record.least_in_range() < 0.9, "{record:?}");
    }
}

/// How much more often the damper leaves its least opening in a day with the noise than without it, for each of
/// several seeds: the most of any day.
fn more_often_with_noise(day_type: DayType, idle_band: f64) -> u32 {
    let tuning = Tuning {
        idle_band,
        ..Tuning::default()
    };
    let quiet = Tuning {
        noise: QUIET,
        ..tuning
    };
    let without = three_days(day_type, quiet, SEED);
    let of_a_seed = |seed| {
        let with = three_days(day_type, tuning, seed);
        let days = with.into_iter().zip(&without);
        days.map(|(with, without)| with.left_the_least.saturating_sub(without.left_the_least))
            .max()
            .unwrap()
    };
    [1, 2, 3].into_iter().map(of_a_seed).max().unwrap()
}

#[test]
fn the_idle_band_keeps_the_noise_from_moving_the_damper_at_its_least_opening() {
    for day_type in DayType::ALL {
        let more = more_often_with_noise(day_type, Tuning::default().idle_band);
        assert!(more <= 10, "{day_type:?}: {more}");
    }
    // In winter the damper opens and shuts again on a slow slope, and without the band the line is passed.
    let more = more_often_with_noise(DayType::Winter, 0.0);
    assert!(more > 10, "{more}");
}
