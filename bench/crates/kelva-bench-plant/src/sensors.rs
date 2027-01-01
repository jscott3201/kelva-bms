//! The sensors: what the loops read in place of the true values.
//!
//! Each of the 19 has a number for good, which its noise hangs on. A sensor that is added gets the next one.
//!
//! | Number | Sensor |
//! | --- | --- |
//! | 0, 1, 2, 3 | Outdoor, return, mixed and supply air |
//! | 4 to 8 | Temperature of each zone |
//! | 9 to 13 | Airflow of each box |
//! | 14 to 18 | Discharge air of each box |

use crate::input::each_zone;
use crate::noise::noise;
use crate::{State, ZONES};

/// What the controllers read at one moment. None of the sensors has a lag of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readings {
    /// The temperature of the outdoor air, °C.
    pub outdoor_air: f64,
    /// The temperature of the return air, °C.
    pub return_air: f64,
    /// The temperature of the mixed air, °C.
    pub mixed_air: f64,
    /// The temperature of the supply air, °C.
    pub supply_air: f64,
    /// Whether the fan reads as running. It is a contact, and has no noise.
    pub fan_status: bool,
    /// What is read in each zone and its box.
    pub zones: [ZoneReadings; ZONES],
}

/// What is read in one zone and its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneReadings {
    /// The temperature of the zone, °C.
    pub temperature: f64,
    /// The airflow of the box, L/s. It reads 0 where the noise would make it negative.
    pub airflow: f64,
    /// The temperature of the discharge air, °C.
    pub discharge_air: f64,
}

/// The size of the noise of each kind of sensor: its standard deviation. No reading is further from the true value
/// than six times that. 0 is no noise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoiseSizes {
    /// Outdoor, return, mixed, supply and discharge air, K.
    pub air: f64,
    /// The temperature of a zone, K.
    pub zone: f64,
    /// The airflow of a box, L/s.
    pub airflow: f64,
}

impl Readings {
    /// The readings of `state`, which stands after inner step number `step`, or before the first one with 0.
    pub(crate) fn of(state: &State, step: u64, seed: u64, sizes: &NoiseSizes) -> Self {
        let read = |value, size, signal| value + size * noise(seed, signal, step);
        Self {
            outdoor_air: read(state.outdoor_air, sizes.air, 0),
            return_air: read(state.return_air, sizes.air, 1),
            mixed_air: read(state.mixed_air, sizes.air, 2),
            supply_air: read(state.supply_air, sizes.air, 3),
            fan_status: state.fan_status(),
            zones: each_zone(|i| {
                let (zone, place) = (&state.zones[i], i as u64);
                let airflow = read(zone.airflow, sizes.airflow, 9 + place);
                ZoneReadings {
                    temperature: read(zone.temperature, sizes.zone, 4 + place),
                    airflow: if airflow < 0.0 { 0.0 } else { airflow },
                    discharge_air: read(zone.reheat.leaving_air, sizes.air, 14 + place),
                }
            }),
        }
    }
}
