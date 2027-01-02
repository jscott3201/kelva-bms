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
//!
//! An override of a sensor changes its reading here and nothing else, so the loops act on it as a real controller does.

use crate::input::each_zone;
use crate::noise::noise;
use crate::{Moment, Overrides, SensorOverrides, ZONES};

/// What the controllers go by at one moment. None of the sensors has a lag of its own.
///
/// A sensor that is frozen or has dropped out has the last number here that it gave. A controller goes on with that,
/// but it is no reading of one that has dropped out: that one's point has no value ([`crate::Points`]).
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
    /// The airflow of the box, L/s. It reads 0 where its noise, a bias or an added noise would make it negative: they
    /// are all summed first, and the sum is cut once.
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
    /// What the sensors read at `moment`, each with its own noise, and with the bias and the added noise of its
    /// override.
    pub(crate) fn of(moment: Moment<'_>, seed: u64, sizes: &NoiseSizes) -> Self {
        let (state, step, on) = (moment.state, moment.step, &moment.given.overrides);
        let read = |value, size, signal, on: &SensorOverrides| {
            on.added_to(value + size * noise(seed, signal, step), signal, step)
        };
        Self {
            outdoor_air: read(state.outdoor_air, sizes.air, 0, &on.outdoor_air),
            return_air: read(state.return_air, sizes.air, 1, &on.return_air),
            mixed_air: read(state.mixed_air, sizes.air, 2, &on.mixed_air),
            supply_air: read(state.supply_air, sizes.air, 3, &on.supply_air),
            fan_status: on.fan.status.unwrap_or(state.fan_status()),
            zones: each_zone(|i| {
                let (zone, on, place) = (&state.zones[i], &on.zones[i], i as u64);
                let airflow = read(zone.airflow, sizes.airflow, 9 + place, &on.airflow);
                let discharge_air = zone.reheat.leaving_air;
                ZoneReadings {
                    temperature: read(zone.temperature, sizes.zone, 4 + place, &on.temperature),
                    airflow: if airflow < 0.0 { 0.0 } else { airflow },
                    discharge_air: read(discharge_air, sizes.air, 14 + place, &on.discharge_air),
                }
            }),
        }
    }

    /// These readings, but the one from `last` of each sensor that gives nothing new: it is frozen or has dropped out.
    /// `last` has the last number that each sensor gave.
    pub(crate) fn or_last(&self, on: &Overrides, last: &Self) -> Self {
        let or_last = |now, last, on: &SensorOverrides| {
            if on.gives_nothing_new() { last } else { now }
        };
        Self {
            outdoor_air: or_last(self.outdoor_air, last.outdoor_air, &on.outdoor_air),
            return_air: or_last(self.return_air, last.return_air, &on.return_air),
            mixed_air: or_last(self.mixed_air, last.mixed_air, &on.mixed_air),
            supply_air: or_last(self.supply_air, last.supply_air, &on.supply_air),
            fan_status: self.fan_status,
            zones: each_zone(|i| {
                let (now, last, on) = (&self.zones[i], &last.zones[i], &on.zones[i]);
                ZoneReadings {
                    temperature: or_last(now.temperature, last.temperature, &on.temperature),
                    airflow: or_last(now.airflow, last.airflow, &on.airflow),
                    discharge_air: or_last(
                        now.discharge_air,
                        last.discharge_air,
                        &on.discharge_air,
                    ),
                }
            }),
        }
    }
}
