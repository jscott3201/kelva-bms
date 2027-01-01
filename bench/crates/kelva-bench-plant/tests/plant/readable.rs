//! The list of what can be read, and its bytes.

use kelva_bench_plant::{Coil, Limit, State};

/// Every value that the physics alone makes readable, in the order in which the digest of `digest.rs` takes them.
/// What is no number is one here: the status as 0 or 1, a limit as 0, 1 or 2.
///
/// A value that a later change makes readable is not added. Then the digest stays.
pub fn values(state: &State) -> Vec<f64> {
    let coil = |coil: &Coil| {
        let limit = match coil.limit {
            Limit::None => 0.0,
            Limit::Capacity => 1.0,
            Limit::Water => 2.0,
        };
        [coil.leaving_air, coil.heat, limit]
    };
    let positions = &state.positions;
    let mut values = vec![
        state.outdoor_air,
        state.return_air,
        state.mixed_air,
        state.supply_air,
        state.airflow,
        state.fan,
        f64::from(u8::from(state.fan_status())),
        state.fan_heat,
        positions.outdoor_damper,
        positions.heating_valve,
        positions.cooling_valve,
    ];
    values.extend(positions.box_dampers);
    values.extend(positions.reheat_valves);
    values.extend(coil(&state.heating));
    values.extend(coil(&state.cooling));
    for zone in &state.zones {
        values.extend([zone.temperature, zone.airflow, zone.gains]);
        values.extend(coil(&zone.reheat));
    }
    values
}

/// Looks at every number of the state in its `Debug` text and not in the list above, so a value that a later change
/// makes readable is looked at without being added anywhere.
#[track_caller]
pub fn assert_finite(state: &State) {
    let text = format!("{state:?}");
    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
    assert!(!words.any(|word| word == "NaN" || word == "inf"), "{text}");
}

/// FNV-1a with 64 bits over the values as little-endian bytes.
///
/// Each byte changes the fold in a way that can be undone. So two runs that differ in one byte never end alike, and
/// it takes five lines here and in another language, without a dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold(pub u64);

impl Fold {
    pub const START: Self = Self(0xcbf2_9ce4_8422_2325);

    pub fn take(&mut self, state: &State) {
        for byte in values(state).into_iter().flat_map(f64::to_le_bytes) {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}
