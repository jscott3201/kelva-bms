//! The numbers of the loops and their sensors, each with its unit and its reason.

use crate::params::{ABOVE_ZERO, FROM_ZERO};
use crate::refusal::{OutOfRange, TuningError, in_range, opening, temperature};
use crate::{DAY_MS, Hours, NoiseSizes, Pi, ResetEnd, Setpoints, Water};

const HOUR_MS: u64 = 3_600_000;

/// The numbers that the loops are made from. Those of the building that they run are in [`crate::Params`], and those
/// of the days in [`crate::DayType`].
///
/// The defaults keep [`crate::Params::default`] well controlled on each of the three types of day. None comes from a
/// fault rule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// When the fan runs and when people are there.
    ///
    /// Default: occupied from 07:00 to 18:00, as an office is, and a morning start at 03:00. The slowest zone needs
    /// three hours on a winter morning, so there is one in hand.
    pub hours: Hours,
    /// The zone setpoints from the morning start until the occupancy ends, °C.
    ///
    /// Default: 21 and 24, an ordinary office.
    pub occupied: Setpoints,
    /// The zone setpoints at night, °C, one outside each of the occupied ones. They can be read, and no loop acts on
    /// them, because the fan is off.
    ///
    /// Default: 10 and 30. No zone gets there in a night of any type of day, so the fan has no reason to start.
    pub night: Setpoints,
    /// The supply air setpoint at two temperatures of the outdoor air, which differ.
    ///
    /// Default: 16 °C at 0 °C and below, because colder air would have to be heated again in most zones, and 13 °C at
    /// 18 °C and above, which takes 5.3 kW out of a zone of 24 °C with an airflow of 400 L/s.
    pub supply_air_reset: [ResetEnd; 2],
    /// The loop of the supply air, whose output goes from -1 to 2 (1/K and s).
    ///
    /// Default 0.015 and 120: a fully open heating valve is worth about 30 K, so a little less than half of an error
    /// goes back at once, and a valve and its coil follow in about 90 s together. With more gain the noise moves the
    /// outdoor air damper more often at its least opening.
    pub supply_air: Pi,
    /// The heating loop of a zone (1/K and s).
    ///
    /// Default 0.6 and 3,600: a zone takes hours, so the gain does most of it, with the valve half open 0.8 K below
    /// the setpoint. With more gain the noise would move the valve more.
    pub zone_heating: Pi,
    /// The cooling loop of a zone (1/K and s).
    ///
    /// Default 1 and 3,600: more gain than for heating, because a summer afternoon asks for up to nine tenths of the
    /// airflow, and the zone gets that much warmer than its setpoint until the integral has followed.
    pub zone_cooling: Pi,
    /// The flow loop of a box, by parts of its design airflow (no unit, and s).
    ///
    /// Default 0.3 and 120: the opening that belongs to the setpoint does most of it, so the loop only has to be
    /// slower than the damper with its 30 s.
    pub flow: Pi,
    /// How far the output of the supply air loop goes between two of its parts without moving anything, below 1.
    ///
    /// Default 0.1: the noise of the supply air moves the output by less than a hundredth of that.
    pub idle_band: f64,
    /// How much colder than the return air the outdoor air has to read until it may cool again, K.
    ///
    /// Default 1: fourteen times the noise of the difference of the two.
    pub economizer_hysteresis: f64,
    /// The least opening of the outdoor air damper while the building is occupied, from 0 to 1.
    ///
    /// Default 0.3: the part of outdoor air that the cooling coil of [`crate::Params::cooling`] is sized for.
    pub least_outdoor_air: f64,
    /// The least airflow of a box while the loops run, as a part of its design airflow.
    ///
    /// Default 0.3: an ordinary turn-down, below which cold air falls out of a diffuser unmixed.
    pub least_airflow: f64,
    /// The airflow of a box with its heating loop at the end, as a part of its design airflow, not below
    /// `least_airflow`. With the cooling loop at the end it is the whole of it.
    ///
    /// Default 0.7: the slowest zone then gets more than 2 K warmer in an hour of a winter morning.
    pub heating_airflow: f64,
    /// The sizes of the noise.
    ///
    /// Default: 0.05 K in the air, 0.03 K in the zones and 4 L/s, a hundredth of a design airflow: good sensors that
    /// average a little.
    pub noise: NoiseSizes,
    /// The water of every step, °C.
    ///
    /// Default: 70 and 7, ordinary for a boiler in winter and for a chiller.
    pub water: Water,
}

impl Default for Tuning {
    fn default() -> Self {
        let pi = |gain, integral_s| Pi { gain, integral_s };
        let pair = |heating, cooling| Setpoints { heating, cooling };
        let reset_end = |outdoor_air, supply_air| ResetEnd {
            outdoor_air,
            supply_air,
        };
        Self {
            hours: Hours {
                morning_start_ms: 3 * HOUR_MS,
                occupied_from_ms: 7 * HOUR_MS,
                occupied_until_ms: 18 * HOUR_MS,
            },
            occupied: pair(21.0, 24.0),
            night: pair(10.0, 30.0),
            supply_air_reset: [reset_end(0.0, 16.0), reset_end(18.0, 13.0)],
            supply_air: pi(0.015, 120.0),
            zone_heating: pi(0.6, 3_600.0),
            zone_cooling: pi(1.0, 3_600.0),
            flow: pi(0.3, 120.0),
            idle_band: 0.1,
            economizer_hysteresis: 1.0,
            least_outdoor_air: 0.3,
            least_airflow: 0.3,
            heating_airflow: 0.7,
            noise: NoiseSizes {
                air: 0.05,
                zone: 0.03,
                airflow: 4.0,
            },
            water: Water {
                hot: 70.0,
                chilled: 7.0,
            },
        }
    }
}

impl Tuning {
    /// Refuses what no loop can run with: each number by itself, and then what two of them may not be together.
    pub(crate) fn check(&self) -> Result<(), TuningError> {
        if self.idle_band >= 1.0 {
            return Err(TuningError::NoRoomBetweenIdleBands(self.idle_band));
        }
        self.ranges().map_err(TuningError::Number)?;
        let Hours {
            morning_start_ms,
            occupied_from_ms,
            occupied_until_ms,
        } = self.hours;
        if morning_start_ms > occupied_from_ms {
            return Err(TuningError::MorningStartAfterOccupancy {
                morning_start_ms,
                occupied_from_ms,
            });
        }
        if occupied_until_ms < occupied_from_ms || occupied_until_ms > DAY_MS {
            return Err(TuningError::EndOfOccupancy {
                occupied_from_ms,
                occupied_until_ms,
            });
        }
        let (occupied, night) = (self.occupied, self.night);
        for pair in [occupied, night] {
            if pair.heating >= pair.cooling {
                return Err(TuningError::HeatingNotBelowCooling(pair));
            }
        }
        if night.heating >= occupied.heating || night.cooling <= occupied.cooling {
            return Err(TuningError::NightInsideOccupied { night, occupied });
        }
        if self.least_airflow > self.heating_airflow {
            return Err(TuningError::LeastAirflowAboveHeating {
                least: self.least_airflow,
                heating: self.heating_airflow,
            });
        }
        let [from, to] = self.supply_air_reset.map(|end| end.outdoor_air);
        if from == to {
            return Err(TuningError::ResetWithoutLength { outdoor_air: from });
        }
        Ok(())
    }

    fn ranges(&self) -> Result<(), OutOfRange> {
        let pairs = [
            (
                "heating setpoint of the occupancy",
                "cooling setpoint of the occupancy",
                self.occupied,
            ),
            (
                "heating setpoint of the night",
                "cooling setpoint of the night",
                self.night,
            ),
        ];
        for (heating, cooling, pair) in pairs {
            temperature(heating, None, pair.heating)?;
            temperature(cooling, None, pair.cooling)?;
        }
        for (i, end) in self.supply_air_reset.iter().enumerate() {
            temperature("outdoor air of reset end", Some(i), end.outdoor_air)?;
            temperature("supply air of reset end", Some(i), end.supply_air)?;
        }
        let loops = [
            (
                "gain of the supply air loop",
                "integral time of the supply air loop",
                self.supply_air,
            ),
            (
                "gain of the heating loops",
                "integral time of the heating loops",
                self.zone_heating,
            ),
            (
                "gain of the cooling loops",
                "integral time of the cooling loops",
                self.zone_cooling,
            ),
            (
                "gain of the flow loops",
                "integral time of the flow loops",
                self.flow,
            ),
        ];
        for (gain, integral, pi) in loops {
            in_range(gain, None, pi.gain, ABOVE_ZERO)?;
            in_range(integral, None, pi.integral_s, ABOVE_ZERO)?;
        }
        opening("idle band", None, self.idle_band)?;
        opening(
            "least opening for outdoor air",
            None,
            self.least_outdoor_air,
        )?;
        opening("least airflow", None, self.least_airflow)?;
        opening("airflow for heating", None, self.heating_airflow)?;
        for (what, value) in [
            ("hysteresis of the economizer", self.economizer_hysteresis),
            ("noise of the air temperatures", self.noise.air),
            ("noise of the zone temperatures", self.noise.zone),
            ("noise of the airflows", self.noise.airflow),
        ] {
            in_range(what, None, value, FROM_ZERO)?;
        }
        self.water.check()
    }
}
