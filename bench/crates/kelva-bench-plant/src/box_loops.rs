//! The loops of a zone and its box: heating, cooling, and the airflow that they ask for.

use crate::pi::{LoopState, within};
use crate::{Setpoints, Tuning, ZoneReadings};

/// Where the loops of one zone and its box stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneControl {
    /// The heating loop, from 0 to 1. Its output is the command of the reheat valve, and nothing else opens that.
    pub heating: LoopState,
    /// The cooling loop, from 0 to 1. It asks for air alone.
    pub cooling: LoopState,
    /// The airflow that the box is asked for, L/s.
    pub airflow_setpoint: f64,
    /// The flow loop: how far the damper is commanded past the opening that belongs to the setpoint.
    pub flow: LoopState,
    /// The command of the damper of the box.
    pub damper: f64,
}

impl ZoneControl {
    /// Nothing runs: no air is asked for, and the damper and the reheat valve are shut.
    pub(crate) const AT_REST: Self = Self {
        heating: LoopState::AT_REST,
        cooling: LoopState::AT_REST,
        airflow_setpoint: 0.0,
        flow: LoopState::AT_REST,
        damper: 0.0,
    };

    /// A step of the zone loops, then the airflow setpoint, then the flow loop. `design_airflow` is that of the box.
    pub(crate) fn after(
        &self,
        tuning: &Tuning,
        setpoints: &Setpoints,
        readings: &ZoneReadings,
        design_airflow: f64,
    ) -> Self {
        let too_cold = setpoints.heating - readings.temperature;
        let too_warm = readings.temperature - setpoints.cooling;
        let (heating, cooling) = (
            tuning
                .zone_heating
                .step(self.heating.integral, too_cold, (0.0, 1.0)),
            tuning
                .zone_cooling
                .step(self.cooling.integral, too_warm, (0.0, 1.0)),
        );

        // Both as parts of the design airflow. The two loops work at the same time only while one of them still falls.
        let least = tuning.least_airflow;
        let for_heating = least + heating.output * (tuning.heating_airflow - least);
        let for_cooling = least + cooling.output * (1.0 - least);
        let opening = if for_heating > for_cooling {
            for_heating
        } else {
            for_cooling
        };

        // With the fan at full speed a damper lets through the part of the design airflow that it is open. So the
        // loop has little to do, and its ends are those of the damper.
        let too_little = opening - readings.airflow / design_airflow;
        let flow = tuning
            .flow
            .step(self.flow.integral, too_little, (-opening, 1.0 - opening));
        Self {
            heating,
            cooling,
            airflow_setpoint: opening * design_airflow,
            flow,
            damper: within(opening + flow.output, (0.0, 1.0)),
        }
    }
}
