//! The numbers of the plant, each with its unit and its reason.

use crate::ZONES;
use crate::refusal::{OutOfRange, SetupError, in_range};

/// The longest time constant that the fan may have, s. Up to here its status follows a command within the second
/// inner step, on and off: after two steps its state has gone 5/9 of the way, and the status changes at half.
pub const FAN_MOST_S: f64 = 20.0;

/// The largest number that any parameter may be, in its unit. It is far above every building, and keeps the balances
/// from growing past the largest number there is.
pub(crate) const MOST: f64 = 1e9;

/// The range of what a balance divides by, or what makes no sense at 0.
pub(crate) const ABOVE_ZERO: (f64, f64) = (1e-9, MOST);

/// The range of what may be 0.
pub(crate) const FROM_ZERO: (f64, f64) = (0.0, MOST);

/// The numbers that the plant is built from.
///
/// The defaults are those of a small office floor with about 2 m³/s of air. They come from the sizing that each field
/// gives as its reason and from a trial of the design, and none comes from a fault rule. They are a start: a plant
/// whose days without a fault are poorly controlled gets others here.
///
/// Each number may be from 0 to 1e9, and one that is "above 0" from 1e-9 on, when its field says nothing else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// The heat that a litre of air takes for each kelvin, kJ/(L·K). Above 0.
    ///
    /// Default 0.001206: 1.2 kg/m³ times 1.005 kJ/(kg·K), dry air at about 20 °C. It does not change with the
    /// temperature.
    pub air_heat: f64,
    /// The rise of temperature that the fan gives to the air at full speed, K. It goes with the state of the fan.
    ///
    /// Default 1: about what a fan with its motor in the air stream gives.
    pub fan_rise: f64,
    /// The time constant of the fan, s, at most [`FAN_MOST_S`].
    ///
    /// Default 15: a soft start, which is nine tenths of the way after 50 s.
    pub fan_s: f64,
    /// The time constant of the outdoor air damper, s.
    ///
    /// Default 30: it is nine tenths of the way after 90 s, the time that a common damper motor takes from end to end.
    pub outdoor_damper_s: f64,
    /// The time constant of the damper of each box, s.
    ///
    /// Default 30: the same kind of motor.
    pub box_damper_s: f64,
    /// The time constant of the valves of the heating, the cooling and the reheat coils, s.
    ///
    /// Default 30: a common valve motor takes 60 to 120 s from end to end.
    pub valve_s: f64,
    /// The time constant of the rise of temperature in each coil, s.
    ///
    /// Default 60: about a minute until the metal and the water in the coil have followed.
    pub coil_s: f64,
    /// The heating coil.
    ///
    /// Default: 60 % of the way to the water at a fully open valve, and 40 kW, which warms the full airflow by 16.6
    /// K: from the 5.5 °C that half outdoor air of -10 °C gives to the temperature of a zone.
    pub heating: CoilParams,
    /// The cooling coil.
    ///
    /// Default: 85 % of the way to the water, and 45 kW, which cools the full airflow by 18.7 K. At 35 °C outdoors
    /// and 30 % outdoor air the mixed air has about 27 °C, so a fifth of it is in hand at a supply air of 13 °C.
    pub cooling: CoilParams,
    /// The reheat coil of each box.
    ///
    /// Default: 60 % of the way to the water, and 10 kW: about twice what the zone with the largest envelope loses at
    /// -10 °C outdoors, with what a third of its airflow takes when the supply air has 14 °C.
    pub reheat: CoilParams,
    /// The zones, each with its box.
    ///
    /// The defaults differ from zone to zone: with equal zones, return air that is weighted wrongly could not be
    /// seen. They are 15 % to 30 % around a heat capacity of 8,000 kJ/K and an envelope of 0.1 kW/K, which gave well
    /// controlled days in the trial, and around 400 L/s, which takes 5.3 kW out of a zone at 24 °C with supply air of
    /// 13 °C.
    pub zones: [ZoneParams; ZONES],
}

/// The numbers of a coil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoilParams {
    /// How far a fully open valve brings the entering air toward the water, as a part from 0 to 1. Half open brings
    /// it half as far, at every airflow.
    pub effectiveness: f64,
    /// The most heat that the coil gives or takes, kW.
    pub capacity: f64,
}

/// The numbers of a zone and its box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneParams {
    /// The heat that the zone takes for each kelvin, kJ/K, with its walls and furniture. Above 0.
    pub heat_capacity: f64,
    /// The heat that the envelope lets through for each kelvin to the outdoor air, kW/K. An inner zone has 0.
    pub envelope: f64,
    /// The airflow of the box with its damper fully open and the fan at full speed, L/s. Above 0.
    pub design_airflow: f64,
    /// What the gains of [`crate::Day::gains`] are multiplied by in this zone.
    pub gains_factor: f64,
}

impl Default for Params {
    fn default() -> Self {
        let zone = |heat_capacity, envelope, design_airflow, gains_factor| ZoneParams {
            heat_capacity,
            envelope,
            design_airflow,
            gains_factor,
        };
        let coil = |effectiveness, capacity| CoilParams {
            effectiveness,
            capacity,
        };
        Self {
            air_heat: 0.001_206,
            fan_rise: 1.0,
            fan_s: 15.0,
            outdoor_damper_s: 30.0,
            box_damper_s: 30.0,
            valve_s: 30.0,
            coil_s: 60.0,
            heating: coil(0.6, 40.0),
            cooling: coil(0.85, 45.0),
            reheat: coil(0.6, 10.0),
            zones: [
                zone(8_000.0, 0.10, 400.0, 1.0),
                zone(7_000.0, 0.12, 350.0, 0.9),
                zone(9_200.0, 0.08, 460.0, 1.15),
                zone(6_800.0, 0.13, 290.0, 0.75),
                zone(9_000.0, 0.07, 500.0, 1.2),
            ],
        }
    }
}

impl Params {
    /// Refuses a number that breaks a balance, the first in the order of the fields.
    pub(crate) fn check(&self) -> Result<(), SetupError> {
        if self.fan_s > FAN_MOST_S {
            return Err(SetupError::FanTooSlow {
                seconds: self.fan_s,
            });
        }
        self.ranges().map_err(SetupError::Parameter)
    }

    fn ranges(&self) -> Result<(), OutOfRange> {
        in_range("heat of the air", None, self.air_heat, ABOVE_ZERO)?;
        in_range("rise of the fan", None, self.fan_rise, FROM_ZERO)?;
        in_range("lag of the fan", None, self.fan_s, (0.0, FAN_MOST_S))?;
        let lags = [
            ("lag of the outdoor air damper", self.outdoor_damper_s),
            ("lag of the box dampers", self.box_damper_s),
            ("lag of the valves", self.valve_s),
            ("lag of the coils", self.coil_s),
        ];
        for (what, seconds) in lags {
            in_range(what, None, seconds, FROM_ZERO)?;
        }
        self.heating.check(
            "effectiveness of the heating coil",
            "capacity of the heating coil",
        )?;
        self.cooling.check(
            "effectiveness of the cooling coil",
            "capacity of the cooling coil",
        )?;
        self.reheat.check(
            "effectiveness of the reheat coils",
            "capacity of the reheat coils",
        )?;
        for (i, zone) in self.zones.iter().enumerate() {
            let of_zone = |what, value, range| in_range(what, Some(i), value, range);
            of_zone("heat capacity of zone", zone.heat_capacity, ABOVE_ZERO)?;
            of_zone("envelope of zone", zone.envelope, FROM_ZERO)?;
            of_zone("design airflow of zone", zone.design_airflow, ABOVE_ZERO)?;
            of_zone("gains factor of zone", zone.gains_factor, FROM_ZERO)?;
        }
        Ok(())
    }
}

impl CoilParams {
    fn check(&self, effectiveness: &'static str, capacity: &'static str) -> Result<(), OutOfRange> {
        in_range(effectiveness, None, self.effectiveness, (0.0, 1.0))?;
        in_range(capacity, None, self.capacity, FROM_ZERO)
    }
}
