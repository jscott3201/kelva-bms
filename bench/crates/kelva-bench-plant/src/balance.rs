//! The balances of one moment, and the heat balance of a zone over an inner step.

use crate::coil::Through;
use crate::input::each_zone;
use crate::params::{Params, ZoneParams};
use crate::{Openings, STEP_S, State, Water, ZONES, Zone};

/// What the weight of each box in the return air has on top, as a part of a fully open box: as if a closed damper
/// leaked a little. No airflow comes from it.
const LEAK: f64 = 1e-9;

/// The rise of temperature that each coil would give without its limits, K. It has a lag, so it goes from one step to
/// the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rises {
    heating: f64,
    cooling: f64,
    reheat: [f64; ZONES],
}

impl Rises {
    pub(crate) const NONE: Self = Self {
        heating: 0.0,
        cooling: 0.0,
        reheat: [0.0; ZONES],
    };
}

/// What the balances of a moment begin with.
pub(crate) struct Given {
    /// The temperature of the outdoor air, °C.
    pub(crate) outdoor_air: f64,
    /// The gains of a zone whose factor is 1, kW.
    pub(crate) gains: f64,
    pub(crate) water: Water,
    /// The state of the fan.
    pub(crate) fan: f64,
    pub(crate) positions: Openings,
    /// The temperature of each zone, °C.
    pub(crate) temperatures: [f64; ZONES],
}

impl Given {
    /// All that can be read at this moment. `rises` go on with a time constant of `coil_s`.
    pub(crate) fn balanced(self, params: &Params, rises: &mut Rises, coil_s: f64) -> State {
        let Self {
            outdoor_air,
            gains,
            water,
            fan,
            positions,
            temperatures,
        } = self;
        let airflows =
            each_zone(|i| params.zones[i].design_airflow * positions.box_dampers[i] * fan);
        let mut airflow = 0.0;
        for of_a_box in airflows {
            airflow += of_a_box;
        }
        let return_air = return_air(&params.zones, &positions.box_dampers, &temperatures);
        let mixed_air = return_air + positions.outdoor_damper * (outdoor_air - return_air);

        let carries = params.air_heat * airflow;
        let to_heating = Through {
            air: mixed_air,
            carries,
            valve: positions.heating_valve,
            water: water.hot,
        };
        let heating = params.heating.pass(&mut rises.heating, coil_s, &to_heating);
        let to_cooling = Through {
            air: heating.leaving_air,
            carries,
            valve: positions.cooling_valve,
            water: water.chilled,
        };
        let cooling = params.cooling.pass(&mut rises.cooling, coil_s, &to_cooling);
        let fan_rise = params.fan_rise * fan;
        let supply_air = cooling.leaving_air + fan_rise;

        let zones = each_zone(|i| {
            let to_reheat = Through {
                air: supply_air,
                carries: params.air_heat * airflows[i],
                valve: positions.reheat_valves[i],
                water: water.hot,
            };
            Zone {
                temperature: temperatures[i],
                airflow: airflows[i],
                gains: gains * params.zones[i].gains_factor,
                reheat: params.reheat.pass(&mut rises.reheat[i], coil_s, &to_reheat),
            }
        });
        State {
            outdoor_air,
            return_air,
            mixed_air,
            heating,
            cooling,
            supply_air,
            airflow,
            fan,
            fan_heat: carries * fan_rise,
            positions,
            zones,
        }
    }
}

/// The mean of the zones, weighted by the airflow that each damper lets through while the fan runs, plus [`LEAK`].
///
/// The leak is the same for every box, a part of the mean of the five when they are fully open. So while all of them
/// close, this goes over into the plain mean of the zones without a jump, and it never divides by 0.
fn return_air(
    zones: &[ZoneParams; ZONES],
    dampers: &[f64; ZONES],
    temperatures: &[f64; ZONES],
) -> f64 {
    let mut fully_open = 0.0;
    for zone in zones {
        fully_open += zone.design_airflow;
    }
    let leak = LEAK * (fully_open / ZONES as f64);
    let (mut weights, mut weighted) = (0.0, 0.0);
    for ((zone, damper), temperature) in zones.iter().zip(dampers).zip(temperatures) {
        let weight = zone.design_airflow * damper + leak;
        weights += weight;
        weighted += weight * temperature;
    }
    weighted / weights
}

impl ZoneParams {
    /// The temperature of the zone at the end of an inner step, °C. `zone` and the outdoor air are as they were at
    /// its beginning.
    ///
    /// What the envelope loses and what the supply air brings goes by the temperature at the end of the step, so the
    /// zone never swings past the point where its heat is balanced.
    pub(crate) fn after_a_step(&self, zone: &Zone, outdoor_air: f64, air_heat: f64) -> f64 {
        let carries = air_heat * zone.airflow;
        let heat = zone.gains
            + self.envelope * (outdoor_air - zone.temperature)
            + carries * (zone.reheat.leaving_air - zone.temperature);
        zone.temperature + STEP_S * heat / (self.heat_capacity + STEP_S * (self.envelope + carries))
    }
}
