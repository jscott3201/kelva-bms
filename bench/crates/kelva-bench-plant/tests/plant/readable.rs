//! The list of what can be read, and its bytes.

use kelva_bench_plant::{
    Coil, Control, Limit, LoopState, Points, Readings, State, Value, ZoneControl,
};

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

/// Everything that the loops read, give and keep, in the order in which the digest of `digest_of_the_loops.rs` takes
/// it. Each struct is taken apart without a rest, so a value that comes later cannot be forgotten here.
pub fn values_of_loops(readings: &Readings, control: &Control) -> Vec<f64> {
    let on = |it: bool| f64::from(u8::from(it));
    let of_loop = |LoopState { output, integral }: LoopState| [output, integral];
    let Readings {
        outdoor_air,
        return_air,
        mixed_air,
        supply_air,
        fan_status,
        zones,
    } = *readings;
    let air = [outdoor_air, return_air, mixed_air, supply_air];
    let mut values = Vec::from(air);
    values.push(on(fan_status));
    values.extend(zones.map(|zone| zone.temperature));
    values.extend(zones.map(|zone| zone.airflow));
    values.extend(zones.map(|zone| zone.discharge_air));

    let Control {
        // The readings are those above, or the last number of a sensor that gives none. Neither was there when the digest
        // was made.
        period: _,
        readings: _,
        fan,
        commands,
        setpoints,
        supply_air_setpoint,
        least_outdoor_air,
        economizer,
        supply_air,
        zones,
    } = *control;
    values.extend([on(fan), on(economizer), supply_air_setpoint]);
    values.push(least_outdoor_air);
    values.extend([setpoints.heating, setpoints.cooling]);
    values.extend([commands.outdoor_damper, commands.heating_valve]);
    values.push(commands.cooling_valve);
    values.extend(commands.box_dampers);
    values.extend(commands.reheat_valves);
    values.extend(of_loop(supply_air));
    for zone in zones {
        let ZoneControl {
            heating,
            cooling,
            airflow_setpoint,
            flow,
        } = zone;
        values.extend([heating, cooling, flow].into_iter().flat_map(of_loop));
        values.push(airflow_setpoint);
    }
    values
}

/// The 62 points of a row. What has no value is no number here.
pub fn values_of_points(row: &Points) -> Vec<f64> {
    let number = |value| match value {
        Some(Value::Real(value)) => value,
        Some(Value::Bool(value)) => f64::from(u8::from(value)),
        Some(Value::Int(value)) => f64::from(value),
        None => f64::NAN,
    };
    row.iter().map(|it| number(it.2)).collect()
}

/// Looks at every number of the state in its `Debug` text and not in the list above, so a value that a later change
/// makes readable is looked at without being added anywhere.
#[track_caller]
pub fn assert_finite(state: &State) {
    let text = format!("{state:?}");
    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
    assert!(!words.any(|word| word == "NaN" || word == "inf"), "{text}");
}

/// Looks at every value of the list for the loops. That takes each struct apart, so it forgets none.
#[track_caller]
pub fn assert_loops_finite(readings: &Readings, control: &Control) {
    let values = values_of_loops(readings, control);
    assert!(
        values.iter().all(|value| value.is_finite()),
        "{readings:?} {control:?}"
    );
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
        self.take_all(values(state));
    }

    pub fn take_all(&mut self, values: Vec<f64>) {
        self.take_bytes(values.into_iter().flat_map(f64::to_le_bytes));
    }

    pub fn take_bytes(&mut self, bytes: impl IntoIterator<Item = u8>) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}
