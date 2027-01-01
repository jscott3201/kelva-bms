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
    pub(crate) heating: f64,
    /// How far the outdoor air damper is between its least opening and fully open.
    pub(crate) outdoor_air: f64,
    pub(crate) cooling: f64,
}

/// The scale that the output runs over.
#[derive(Clone, Copy)]
pub(crate) struct Scale {
    /// Half of an idle band.
    half: f64,
    /// Whether the part of the outdoor air is in it.
    economizer: bool,
}

impl Scale {
    pub(crate) fn new(idle_band: f64, economizer: bool) -> Self {
        Self {
            half: idle_band / 2.0,
            economizer,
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
        let part = |from: f64, to: f64| within((output - from) / (to - from), (0.0, 1.0));
        let cooling = self.cooling();
        Opened {
            heating: part(-half, -1.0),
            outdoor_air: if self.economizer {
                part(half, 1.0 - half)
            } else {
                0.0
            },
            cooling: part(cooling.0, cooling.1),
        }
    }

    /// How far an output of this scale has to move to command the same cooling in `to`.
    ///
    /// Up to the end of the idle band around 0 it stays: what it opens is the same in both. From an open damper with
    /// the cooling shut it goes to where cooling begins.
    fn moved_to(&self, to: &Self, output: f64) -> f64 {
        if self.economizer == to.economizer || output <= self.half {
            return 0.0;
        }
        let (from, begins) = (self.cooling().0, to.cooling().0);
        if output > from {
            begins - from
        } else {
            begins - output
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
