//! The same bytes in every run and on every kind of machine: a run against a digest that is kept here.

use kelva_bench_plant::{
    Coil, Day, Limit, Moment, Openings, Params, Plant, STEP_MS, Start, State, StepInput,
};

use crate::made_up::{coil, water, zone};
use crate::readable::{Fold, assert_finite};

/// 30 hours from 18:00 on, so over midnight.
const STEPS: u64 = 10_800;

/// The fold over every value of `readable::values` after each step of the run below, and the start before them.
///
/// It was worked out a second time by a program in another language, from what the crate says about itself. It moves
/// when the physics change, and then the pull request says why. `docs/testing.md`, "The gate plant", has the steps.
const DIGEST: u64 = 13_061_248_412_139_369_231;

/// Everything that the run is made of is written here, and nothing is a default. So a default that is tuned later
/// does not move the digest.
pub fn run_of_the_digest() -> Plant {
    let params = Params {
        air_heat: 0.0012,
        fan_rise: 1.1,
        fan_s: 12.0,
        outdoor_damper_s: 35.0,
        box_damper_s: 25.0,
        valve_s: 20.0,
        coil_s: 45.0,
        heating: coil(0.9, 30.0),
        cooling: coil(0.95, 25.0),
        reheat: coil(0.8, 6.0),
        zones: [
            zone(900.0, 0.11, 410.0, 1.0),
            zone(700.0, 0.13, 330.0, 0.7),
            zone(1_100.0, 0.07, 470.0, 1.3),
            zone(600.0, 0.0, 280.0, 0.9),
            zone(1_300.0, 0.05, 520.0, 1.6),
        ],
    };
    let day = Day {
        outdoor_air: [
            -3.1, -4.3, -5.7, -6.2, -6.9, -7.4, -5.8, -2.6, 1.9, 6.3, 11.2, 16.4, 21.7, 25.3, 28.8,
            30.1, 31.6, 29.9, 24.2, 18.5, 12.7, 7.1, 2.8, -0.9,
        ],
        gains: [
            0.2, 0.2, 0.1, 0.1, 0.1, 0.3, 0.6, 1.4, 2.7, 3.1, 3.3, 3.2, 2.9, 3.4, 3.6, 3.3, 2.8,
            1.9, 1.1, 0.7, 0.5, 0.4, 0.3, 0.2,
        ],
    };
    let start = Start {
        time_of_day_ms: 18 * 3_600_000,
        fan: 0.25,
        positions: Openings {
            outdoor_damper: 0.2,
            heating_valve: 0.1,
            cooling_valve: 0.3,
            box_dampers: [0.9, 0.7, 0.5, 0.3, 0.1],
            reheat_valves: [0.0, 0.2, 0.4, 0.6, 0.8],
        },
        water: water(62.0, 6.5),
        zone_temperatures: [19.3, 20.6, 21.9, 23.2, 24.5],
    };
    Plant::new(params, day, start).unwrap()
}

/// Up from 0 to 1 and down again in `period` steps, which is an even number.
fn swing(step: u64, period: u64) -> f64 {
    let (at, half) = (step % period, period / 2);
    (if at < half { at } else { period - at }) as f64 / half as f64
}

/// What a step is given, by its number and by the state, with plain operations alone. It opens and closes everything,
/// in step with nothing else, and jumps too. Of 2,000 steps the fan stands in 250 and every box is closed in 250, 125
/// of them at the same time.
fn input(moment: &Moment<'_>) -> StepInput {
    let (step, state) = (moment.step, moment.state);
    let of_2_000 = step % 2_000;
    let closed = (1_625..1_875).contains(&of_2_000);
    let full_or = |full, period| if full { 1.0 } else { swing(step, period) };
    let boxes = [170, 230, 310, 370, 430];
    let commands = Openings {
        outdoor_damper: full_or(step % 700 < 60, 530),
        heating_valve: full_or(step % 900 < 200, 610),
        cooling_valve: full_or(step % 1_100 < 200, 750),
        box_dampers: boxes.map(|period| if closed { 0.0 } else { swing(step, period) }),
        // Between 0 and 1 without a limit, and at a half where the zone has 21 °C.
        reheat_valves: state.zones.map(|zone| {
            let error = 21.0 - zone.temperature;
            0.5 + 0.5 * error / (1.0 + error.abs())
        }),
    };
    // For a while in every 2,000 steps the hot water is cold, and then the chilled water is warm.
    let water = match of_2_000 {
        400..480 => water(-8.0, 6.5),
        900..980 => water(62.0, 38.0),
        _ => water(62.0, 6.5),
    };
    StepInput::new(!(1_500..1_750).contains(&of_2_000), commands, water)
}

/// What a kind of coil did in the run: whether it went without a limit and at each of the two, and whether it warmed
/// and cooled.
#[derive(Debug, PartialEq)]
struct Seen {
    limits: [bool; 3],
    warmed_and_cooled: [bool; 2],
}

impl Seen {
    const NOTHING: Self = Self::all(false);
    const EVERYTHING: Self = Self::all(true);

    const fn all(it: bool) -> Self {
        Self {
            limits: [it; 3],
            warmed_and_cooled: [it; 2],
        }
    }

    fn take(&mut self, coil: &Coil) {
        let limits = [Limit::None, Limit::Capacity, Limit::Water];
        for (seen, limit) in self.limits.iter_mut().zip(limits) {
            *seen |= coil.limit == limit;
        }
        self.warmed_and_cooled[0] |= coil.heat > 0.1;
        self.warmed_and_cooled[1] |= coil.heat < -0.1;
    }
}

fn digest_of(mut each: impl FnMut(&State)) -> Fold {
    let (mut plant, mut fold) = (run_of_the_digest(), Fold::START);
    fold.take(plant.state());
    for step in 1..=STEPS {
        plant
            .advance_to(step * STEP_MS, |moment| input(&moment))
            .unwrap();
        fold.take(plant.state());
        each(plant.state());
    }
    fold
}

#[test]
fn every_run_and_every_machine_gives_the_bytes_of_the_digest_that_is_kept() {
    for run in ["first", "second"] {
        assert_eq!(digest_of(|_| ()), Fold(DIGEST), "the {run} run");
    }
}

/// A digest says nothing about a branch that its run never took.
#[test]
fn the_run_of_the_digest_takes_every_branch_with_every_value_finite() {
    let [mut heating, mut cooling, mut reheat] = [const { Seen::NOTHING }; 3];
    let (mut still, mut closed, mut proven, mut stopped) = (0, 0, 0, 0);
    digest_of(|state| {
        assert_finite(state);
        heating.take(&state.heating);
        cooling.take(&state.cooling);
        state
            .zones
            .iter()
            .for_each(|zone| reheat.take(&zone.reheat));
        let boxes_closed = state.positions.box_dampers.iter().all(|it| *it < 1e-9);
        still += u32::from(state.airflow < 1e-9);
        closed += u32::from(boxes_closed && state.fan > 0.9);
        proven += u32::from(state.fan_status());
        stopped += u32::from(!boxes_closed && state.fan < 1e-9);
    });
    assert_eq!([heating, cooling, reheat], [const { Seen::EVERYTHING }; 3]);
    assert!(still > 100 && closed > 100 && stopped > 100 && proven > 5_000);
}
