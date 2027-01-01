//! No heat comes from nowhere and none is lost: the ledger of a day, kept from what can be read.

use kelva_bench_plant::{
    DAY_MS, Day, Limit, Moment, Openings, Params, Plant, STEP_MS, STEP_S, State, StepInput,
};

use crate::made_up::{WATER, params, run, start, zone};

/// Zones that warm and cool as those of a building.
fn lived_in() -> Params {
    let mut params = params();
    params.zones = [
        zone(8_000.0, 0.10, 400.0, 1.0),
        zone(6_000.0, 0.15, 300.0, 0.8),
        zone(9_000.0, 0.05, 500.0, 1.3),
        zone(7_000.0, 0.12, 200.0, 0.6),
        zone(10_000.0, 0.08, 600.0, 1.1),
    ];
    params
}

/// Outdoor air from `coldest` at 04:00 up 12 K to 16:00 and down again, and gains from 07:00 to 18:00.
fn day(coldest: f64) -> Day {
    let mut day = Day {
        outdoor_air: [0.0; 24],
        gains: [0.2; 24],
    };
    for (hour, air) in day.outdoor_air.iter_mut().enumerate() {
        let from_16 = (hour as f64 - 16.0).abs();
        *air = coldest + 12.0 - from_16.min(24.0 - from_16);
    }
    day.gains[7..18].fill(3.0);
    day
}

/// The fan from 05:00 to 20:00, and valves and dampers that follow the zones and the supply air, each box for itself.
fn commands(moment: &Moment<'_>) -> StepInput {
    let state = moment.state;
    let hour = moment.time_of_day_ms / 3_600_000;
    let part = |error: f64| error.clamp(0.0, 1.0);
    let warm = |i: usize| part((state.zones[i].temperature - 21.5) / 2.0);
    let commands = Openings {
        outdoor_damper: if hour < 7 { 0.0 } else { 0.3 },
        heating_valve: part((15.0 - state.supply_air) / 5.0),
        cooling_valve: part((state.supply_air - 14.0) / 5.0),
        box_dampers: std::array::from_fn(|i| 0.3 + 0.7 * warm(i)),
        reheat_valves: std::array::from_fn(|i| part((21.0 - state.zones[i].temperature) / 2.0)),
    };
    StepInput::new((5..20).contains(&hour), commands, WATER)
}

/// The heat of a day by where it came from or went, kJ.
#[derive(Debug, Default)]
struct Ledger {
    heating: f64,
    cooling: f64,
    reheat: f64,
    fan: f64,
    gains: f64,
    envelope: f64,
    /// What the zones have more at the end than at the beginning.
    kept: f64,
    /// What the air takes outdoors: for each part of outdoor air that comes in, as much return air goes out.
    taken: f64,
    /// In how many steps one of the seven coils gave or took all the heat that it can.
    at_capacity: u32,
}

impl Ledger {
    /// One step. Heat flows as it stands at the beginning, but what the envelope lets through goes by the zones at
    /// the end.
    fn add(&mut self, params: &Params, before: &State, after: &State) {
        self.heating += before.heating.heat * STEP_S;
        self.cooling += before.cooling.heat * STEP_S;
        self.fan += before.fan_heat * STEP_S;
        let reheat = before.zones.iter().map(|zone| &zone.reheat);
        let mut coils = reheat.chain([&before.heating, &before.cooling]);
        self.at_capacity += u32::from(coils.any(|coil| coil.limit == Limit::Capacity));
        let exchanged = params.air_heat * before.airflow * before.positions.outdoor_damper;
        self.taken += exchanged * (before.return_air - before.outdoor_air) * STEP_S;
        for ((zone, later), of) in before.zones.iter().zip(&after.zones).zip(&params.zones) {
            self.reheat += zone.reheat.heat * STEP_S;
            self.gains += zone.gains * STEP_S;
            self.envelope += of.envelope * (before.outdoor_air - later.temperature) * STEP_S;
            self.kept += of.heat_capacity * (later.temperature - zone.temperature);
        }
    }

    /// What is left over, as a part of the sum of all amounts without their signs.
    fn left_over(&self) -> f64 {
        let given = [
            self.heating,
            self.cooling,
            self.reheat,
            self.fan,
            self.gains,
            self.envelope,
        ];
        let all: f64 = given.iter().map(|it| it.abs()).sum();
        (given.iter().sum::<f64>() - self.kept - self.taken).abs()
            / (all + self.kept.abs() + self.taken.abs())
    }
}

fn ledger_of(coldest: f64) -> Ledger {
    let params = lived_in();
    let mut plant = Plant::new(params, day(coldest), start()).unwrap();
    let mut ledger = Ledger::default();
    for _ in 0..DAY_MS / STEP_MS {
        let before = *plant.state();
        let input = commands(&plant.moment());
        let after = run(&mut plant, 1, input);
        ledger.add(&params, &before, &after);
    }
    ledger
}

#[test]
fn over_a_day_the_heat_that_comes_in_is_kept_by_the_zones_or_taken_by_the_air() {
    let days = [
        ("deep winter", -40.0),
        ("winter", -12.0),
        ("between", 6.0),
        ("summer", 22.0),
        ("heat wave", 38.0),
    ];
    let ledgers = days.map(|(name, coldest)| {
        let ledger = ledger_of(coldest);
        let left_over = ledger.left_over();
        println!("{name}: {left_over:e} left over of {ledger:?}");
        assert!(left_over < 0.001, "{name}: {left_over} of {ledger:?}");
        ledger
    });
    // The days are not idle: each kind of coil works on one of them, and for more than two hours of the coldest and of
    // the hottest day a coil is at its capacity.
    let [deep_winter, winter, _, summer, heat_wave] = ledgers;
    assert!(winter.heating > 5e4 && winter.reheat > 5e4, "{winter:?}");
    assert!(summer.cooling < -5e4, "{summer:?}");
    for of_a_day in [deep_winter, heat_wave] {
        assert!(of_a_day.at_capacity > 720, "{of_a_day:?}");
    }
}
