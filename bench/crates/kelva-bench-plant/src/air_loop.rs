//! The loop of the supply air: one output that runs over heating, outdoor air and cooling.
//!
//! The output goes from -1 to 2, and each part is one long, with half an idle band taken from it at each end that
//! has a neighbour:
//!
//! | Output | What moves |
//! | --- | --- |
//! | -1 to -half | The heating valve, fully open at -1 |
//! | -half to half | Nothing: the idle band around 0, where the loop begins |
//! | half to 1 - half | The outdoor air damper, from its least opening to fully open |
//! | 1 - half to 1 + half | Nothing |
//! | 1 + half to 2 | The cooling valve, fully open at 2 |
//!
//! While the outdoor air is too warm to cool with, its part is not in the scale: cooling goes from half to 1.
//!
//! So the same output opens something else once the economizer changes over, or the least opening does when the occupancy
//! begins. The output then moves in that step, so that no valve jumps and the damper goes no further than it has to.

use crate::pi::{LoopState, within};
use crate::{Readings, Tuning};

/// The supply air setpoint at one temperature of the outdoor air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResetEnd {
    /// The outdoor air, °C.
    pub outdoor_air: f64,
    /// The setpoint of the supply air there, °C.
    pub supply_air: f64,
}

/// The setpoint at the outdoor air as it is read: on the straight line between two ends, and past an end as at it. A
/// reading that is no number says nothing about the weather, so the setpoint stays where it was `before`.
pub(crate) fn supply_air_setpoint(ends: &[ResetEnd; 2], outdoor_air: f64, before: f64) -> f64 {
    if outdoor_air.is_nan() {
        return before;
    }
    let [from, to] = ends;
    let part = (outdoor_air - from.outdoor_air) / (to.outdoor_air - from.outdoor_air);
    from.supply_air + within(part, (0.0, 1.0)) * (to.supply_air - from.supply_air)
}

/// Whether outdoor air may cool, when it might do so `before`. It may not while it reads warmer than the return air,
/// and may again once it reads colder by more than the hysteresis. While one of the two readings is no number neither
/// holds, so it stays as it was.
pub(crate) fn economizer(before: bool, readings: &Readings, hysteresis: f64) -> bool {
    if readings.outdoor_air > readings.return_air {
        false
    } else {
        before || readings.outdoor_air < readings.return_air - hysteresis
    }
}

/// What the output of the loop opens, each from 0 to 1.
#[derive(Clone, Copy)]
pub(crate) struct Opened {
    pub(crate) heating_valve: f64,
    pub(crate) outdoor_damper: f64,
    pub(crate) cooling_valve: f64,
}

/// The scale that the output runs over.
#[derive(Clone, Copy)]
pub(crate) struct Scale {
    /// Half of an idle band.
    half: f64,
    /// Whether the part of the outdoor air is in it.
    economizer: bool,
    /// The least opening of the outdoor air damper.
    least: f64,
}

/// How far `output` is on the way from one place of the scale to another, from 0 to 1.
fn part(output: f64, (from, to): (f64, f64)) -> f64 {
    within((output - from) / (to - from), (0.0, 1.0))
}

impl Scale {
    pub(crate) fn new(idle_band: f64, economizer: bool, least: f64) -> Self {
        Self {
            half: idle_band / 2.0,
            economizer,
            least,
        }
    }

    /// The output at which cooling begins, and at which it is fully open.
    fn cooling(&self) -> (f64, f64) {
        if self.economizer {
            (1.0 + self.half, 2.0)
        } else {
            (self.half, 1.0)
        }
    }

    pub(crate) fn opened(&self, output: f64) -> Opened {
        let half = self.half;
        let outdoor_air = if self.economizer {
            part(output, (half, 1.0 - half))
        } else {
            0.0
        };
        Opened {
            heating_valve: part(output, (-half, -1.0)),
            outdoor_damper: self.least + outdoor_air * (1.0 - self.least),
            cooling_valve: part(output, self.cooling()),
        }
    }

    /// The output at which the damper is commanded to `opening`, or where its part begins if the least opening is more.
    fn output_at(&self, opening: f64) -> f64 {
        if opening > self.least {
            let outdoor_air = (opening - self.least) / (1.0 - self.least);
            self.half + outdoor_air * (1.0 - 2.0 * self.half)
        } else {
            self.half
        }
    }

    /// How far an output of this scale has to move to go on in `to`. Up to the end of the idle band around 0 it stays.
    ///
    /// When the economizer changes over, it moves to where the same cooling is commanded: from an open damper with the
    /// cooling shut to where cooling begins.
    ///
    /// When only the least opening changes, an output in the part of the outdoor air moves to where the damper is
    /// commanded as before, or to its new least opening if it stood below that. Any other output stays.
    fn moved_to(&self, to: &Self, output: f64) -> f64 {
        if output <= self.half {
            return 0.0;
        }
        if self.economizer != to.economizer {
            let (from, begins) = (self.cooling().0, to.cooling().0);
            return if output > from {
                begins - from
            } else {
                begins - output
            };
        }
        if self.economizer && self.least != to.least && output < 1.0 - self.half {
            to.output_at(self.opened(output).outdoor_damper) - output
        } else {
            0.0
        }
    }

    /// A step of the loop from where it stood in the scale `before`.
    pub(crate) fn step(
        &self,
        before: &Self,
        stood: &LoopState,
        tuning: &Tuning,
        too_warm: f64,
    ) -> LoopState {
        let moved = before.moved_to(self, stood.output);
        let ends = (-1.0, self.cooling().1);
        tuning
            .supply_air
            .step(stood.integral + moved, too_warm, ends)
    }
}
