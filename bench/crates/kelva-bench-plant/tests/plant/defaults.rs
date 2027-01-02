//! Everything that a run of the plant has by default, as a row of numbers.

use kelva_bench_plant::{
    CoilParams, Day, DayType, Hours, NoiseSizes, Openings, Params, Pi, ResetEnd, Setpoints, Start,
    Tuning, Water, ZoneParams,
};

use crate::readable::Fold;

#[derive(Clone, Debug)]
pub struct Defaults {
    pub params: Params,
    pub tuning: Tuning,
    /// What is outdoors with the gains, and where a day begins, for each type of day.
    pub days: [(Day, Start); 3],
}

/// One of the numbers, in its place.
enum Number<'a> {
    Real(&'a mut f64),
    Whole(&'a mut u64),
}

use Number::{Real, Whole};

impl Number<'_> {
    fn bits(&self) -> u64 {
        match self {
            Real(value) => value.to_bits(),
            Whole(value) => **value,
        }
    }

    /// Makes it the next one that its type has.
    fn step(&mut self) {
        match self {
            Real(value) => **value = value.next_up(),
            Whole(value) => **value += 1,
        }
    }
}

impl Defaults {
    pub fn kept() -> Self {
        let tuning = Tuning::default();
        Self {
            params: Params::default(),
            tuning,
            days: DayType::ALL.map(|of| (of.day(), of.start(tuning.water))),
        }
    }

    /// The fold of every number by its bits. They are taken from a copy, which is how they can be changed too.
    pub fn fold(&self) -> Fold {
        let mut fold = Fold::START;
        for number in self.clone().numbers() {
            fold.take_bytes(number.bits().to_le_bytes());
        }
        fold
    }

    /// Each number, in the order of the fields. Each struct is taken apart without a rest, so a field that comes later cannot
    /// be forgotten here.
    fn numbers(&mut self) -> Vec<Number<'_>> {
        let Self {
            params,
            tuning,
            days,
        } = self;
        let mut all = Vec::new();
        of_params(params, &mut all);
        of_tuning(tuning, &mut all);
        for (day, start) in days {
            let Day { outdoor_air, gains } = day;
            all.extend(outdoor_air.iter_mut().chain(gains).map(Real));
            let Start {
                time_of_day_ms,
                fan,
                positions,
                water,
                zone_temperatures,
            } = start;
            all.extend([Whole(time_of_day_ms), Real(fan)]);
            let Openings {
                outdoor_damper,
                heating_valve,
                cooling_valve,
                box_dampers,
                reheat_valves,
            } = positions;
            all.extend([outdoor_damper, heating_valve, cooling_valve].map(Real));
            all.extend(box_dampers.iter_mut().chain(reheat_valves).map(Real));
            of_water(water, &mut all);
            all.extend(zone_temperatures.iter_mut().map(Real));
        }
        all
    }
}

fn of_params<'a>(params: &'a mut Params, all: &mut Vec<Number<'a>>) {
    let Params {
        air_heat,
        fan_rise,
        fan_s,
        outdoor_damper_s,
        box_damper_s,
        valve_s,
        coil_s,
        heating,
        cooling,
        reheat,
        zones,
    } = params;
    all.extend([air_heat, fan_rise, fan_s, outdoor_damper_s].map(Real));
    all.extend([box_damper_s, valve_s, coil_s].map(Real));
    for coil in [heating, cooling, reheat] {
        let CoilParams {
            effectiveness,
            capacity,
        } = coil;
        all.extend([effectiveness, capacity].map(Real));
    }
    for zone in zones {
        let ZoneParams {
            heat_capacity,
            envelope,
            design_airflow,
            gains_factor,
        } = zone;
        all.extend([heat_capacity, envelope, design_airflow, gains_factor].map(Real));
    }
}

fn of_tuning<'a>(tuning: &'a mut Tuning, all: &mut Vec<Number<'a>>) {
    let Tuning {
        hours,
        occupied,
        night,
        supply_air_reset,
        supply_air,
        zone_heating,
        zone_cooling,
        flow,
        idle_band,
        economizer_hysteresis,
        least_outdoor_air,
        least_airflow,
        heating_airflow,
        noise,
        water,
    } = tuning;
    let Hours {
        morning_start_ms,
        occupied_from_ms,
        occupied_until_ms,
    } = hours;
    all.extend([morning_start_ms, occupied_from_ms, occupied_until_ms].map(Whole));
    for pair in [occupied, night] {
        let Setpoints { heating, cooling } = pair;
        all.extend([heating, cooling].map(Real));
    }
    for end in supply_air_reset {
        let ResetEnd {
            outdoor_air,
            supply_air,
        } = end;
        all.extend([outdoor_air, supply_air].map(Real));
    }
    for pi in [supply_air, zone_heating, zone_cooling, flow] {
        let Pi { gain, integral_s } = pi;
        all.extend([gain, integral_s].map(Real));
    }
    all.extend([idle_band, economizer_hysteresis, least_outdoor_air].map(Real));
    all.extend([least_airflow, heating_airflow].map(Real));
    let NoiseSizes { air, zone, airflow } = noise;
    all.extend([air, zone, airflow].map(Real));
    of_water(water, all);
}

fn of_water<'a>(water: &'a mut Water, all: &mut Vec<Number<'a>>) {
    let Water { hot, chilled } = water;
    all.extend([hot, chilled].map(Real));
}

/// The `Debug` text has every field, also one that the row above would leave out or take twice.
#[test]
fn the_row_of_the_defaults_has_every_number_of_their_text_once_and_in_its_order() {
    let mut of = Defaults::kept();
    let text = format!("{of:?}");
    let words = text.split(|c: char| !c.is_alphanumeric() && !"_.-".contains(c));
    let told: Vec<f64> = words.filter_map(|word| word.parse().ok()).collect();
    let row = of.numbers().into_iter().map(|number| match number {
        Real(value) => *value,
        Whole(value) => *value as f64,
    });
    assert_eq!(row.collect::<Vec<_>>(), told);
}

/// The fold of the version goes on from this one (`version.rs`), so no run is needed here.
#[test]
fn each_default_that_changes_by_the_least_there_is_gives_another_fold() {
    let kept = Defaults::kept();
    let count = kept.clone().numbers().len();
    let mut folds = vec![kept.fold().0];
    for place in 0..count {
        let mut of = kept.clone();
        of.numbers()[place].step();
        folds.push(of.fold().0);
    }
    folds.sort_unstable();
    folds.dedup();
    assert_eq!(folds.len(), count + 1);
}
