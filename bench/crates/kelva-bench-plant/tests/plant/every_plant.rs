//! What holds for every plant that can be made, and every command that it takes.

use kelva_bench_plant::{
    Coil, CoilParams, Day, FAN_MOST_S, Limit, Openings, Params, Plant, Start, State, StepInput,
    Water, ZoneParams,
};
use proptest::collection::vec;
use proptest::prelude::*;

use crate::made_up::{self, run};
use crate::readable::assert_finite;

/// From closed to open, and both ends often.
fn opening() -> impl Strategy<Value = f64> {
    prop_oneof![1 => Just(0.0), 1 => Just(1.0), 4 => 0.0..=1.0]
}

/// Any temperature that the plant takes, and mostly those of a building.
fn temperature() -> impl Strategy<Value = f64> {
    prop_oneof![1 => Just(-273.15), 1 => Just(1_000.0), 2 => -273.15..=1_000.0, 12 => -30.0..=90.0]
}

/// A parameter over all eighteen powers of ten that it may have.
fn above_zero() -> impl Strategy<Value = f64> {
    (-9.0..=9.0).prop_map(|power: f64| 10.0_f64.powf(power).clamp(1e-9, 1e9))
}

fn from_zero() -> impl Strategy<Value = f64> {
    prop_oneof![1 => Just(0.0), 5 => above_zero()]
}

fn coil() -> impl Strategy<Value = CoilParams> {
    (opening(), from_zero())
        .prop_map(|(effectiveness, capacity)| made_up::coil(effectiveness, capacity))
}

fn zone() -> impl Strategy<Value = ZoneParams> {
    let of = (above_zero(), from_zero(), above_zero(), from_zero());
    of.prop_map(|(heat_capacity, envelope, airflow, gains)| {
        made_up::zone(heat_capacity, envelope, airflow, gains)
    })
}

fn params() -> impl Strategy<Value = Params> {
    let numbers = (above_zero(), from_zero(), 0.0..=FAN_MOST_S);
    let lags = [from_zero(), from_zero(), from_zero(), from_zero()];
    let any = (
        numbers,
        lags,
        [coil(), coil(), coil()],
        [zone(), zone(), zone(), zone(), zone()],
    );
    let any = any.prop_map(|((air_heat, fan_rise, fan_s), lags, coils, zones)| {
        let ([outdoor_damper_s, box_damper_s, valve_s, coil_s], [heating, cooling, reheat]) =
            (lags, coils);
        Params {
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
        }
    });
    prop_oneof![1 => Just(Params::default()), 3 => any]
}

fn input() -> impl Strategy<Value = StepInput> {
    (
        any::<bool>(),
        vec(opening(), 13),
        temperature(),
        temperature(),
    )
        .prop_map(|(fan, of, hot, chilled)| {
            let commands = Openings {
                outdoor_damper: of[0],
                heating_valve: of[1],
                cooling_valve: of[2],
                box_dampers: std::array::from_fn(|i| of[3 + i]),
                reheat_valves: std::array::from_fn(|i| of[8 + i]),
            };
            StepInput::new(fan, commands, Water { hot, chilled })
        })
}

/// Close to, for numbers as large as `scale`.
fn close(one: f64, other: f64, scale: f64) -> bool {
    (one - other).abs() <= 1e-9 * (1.0 + scale.abs())
}

/// Between the coldest and the warmest of `ends`.
fn between(value: f64, ends: &[f64]) -> bool {
    let coldest = ends.iter().copied().fold(f64::INFINITY, f64::min);
    let warmest = ends.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let room = 1e-9 * (1.0 + coldest.abs() + warmest.abs());
    (coldest - room..=warmest + room).contains(&value)
}

/// A coil between its entering air and its water, both °C, with an airflow that carries `carries` kW/K.
fn assert_coil(coil: &Coil, (air, water): (f64, f64), carries: f64, params: &CoilParams) {
    let context = format!("{coil:?} from {air} to {water} at {carries} kW/K, {params:?}");
    // Without a tolerance: the leaving air is never past the water or behind the entering air.
    let (coldest, warmest) = (air.min(water), air.max(water));
    assert!((coldest..=warmest).contains(&coil.leaving_air), "{context}");
    assert!(
        coil.heat.abs() <= params.capacity * (1.0 + 1e-9),
        "{context}"
    );
    let scale = carries * (air.abs() + coil.leaving_air.abs());
    assert!(
        close(coil.heat, carries * (coil.leaving_air - air), scale),
        "{context}"
    );
    let at_its_limit = match coil.limit {
        Limit::None => true,
        Limit::Capacity => coil.heat.abs() == params.capacity,
        Limit::Water => coil.leaving_air == air || coil.leaving_air == water,
    };
    assert!(at_its_limit, "{context}");
}

fn assert_balanced(state: &State, params: &Params, water: &Water) {
    assert_finite(state);
    let it = state.positions;
    let air_handler = [
        state.fan,
        it.outdoor_damper,
        it.heating_valve,
        it.cooling_valve,
    ];
    let mut openings = air_handler
        .iter()
        .chain(&it.box_dampers)
        .chain(&it.reheat_valves);
    assert!(openings.all(|it| (0.0..=1.0).contains(it)), "{state:?}");

    let zones = state.zones.map(|zone| zone.temperature);
    assert!(between(state.return_air, &zones), "{state:?}");
    let mixed_from = [state.return_air, state.outdoor_air];
    assert!(between(state.mixed_air, &mixed_from), "{state:?}");
    let airflows: f64 = state.zones.iter().map(|zone| zone.airflow).sum();
    assert!(close(state.airflow, airflows, airflows), "{state:?}");

    let carries = params.air_heat * state.airflow;
    let to_heating = (state.mixed_air, water.hot);
    assert_coil(&state.heating, to_heating, carries, &params.heating);
    let to_cooling = (state.heating.leaving_air, water.chilled);
    assert_coil(&state.cooling, to_cooling, carries, &params.cooling);
    for zone in &state.zones {
        let carries = params.air_heat * zone.airflow;
        assert_coil(
            &zone.reheat,
            (state.supply_air, water.hot),
            carries,
            &params.reheat,
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn every_value_of_every_plant_is_finite_and_within_what_it_is_balanced_from(
        params in params(),
        outdoor_air in [temperature(), temperature()],
        gains in prop_oneof![Just(0.0), -1e9..=1e9, 0.0..=5.0],
        first in input(),
        fan in opening(),
        zone_temperatures in [temperature(), temperature(), temperature(), temperature(), temperature()],
        inputs in vec((input(), 1_u64..20), 1..20),
    ) {
        // The outdoor air jumps nowhere, but it goes from one to the other in an hour.
        let mut day = Day { outdoor_air: [outdoor_air[0]; 24], gains: [gains; 24] };
        day.outdoor_air[1] = outdoor_air[1];
        let start = Start {
            time_of_day_ms: 0,
            fan,
            positions: first.commands,
            water: first.water,
            zone_temperatures,
        };
        let mut plant = Plant::new(params, day, start).unwrap();
        assert_balanced(plant.state(), &params, &first.water);
        for (input, steps) in inputs {
            for _ in 0..steps {
                let before = *plant.state();
                let state = run(&mut plant, 1, input);
                assert_balanced(&state, &params, &input.water);
                for (zone, later) in before.zones.iter().zip(&state.zones) {
                    // Without gains a zone goes toward the outdoor and the discharge air and never past both.
                    let ends = [zone.temperature, before.outdoor_air, zone.reheat.leaving_air];
                    prop_assert!(gains != 0.0 || between(later.temperature, &ends), "{zone:?} {later:?}");
                }
            }
        }
    }
}
