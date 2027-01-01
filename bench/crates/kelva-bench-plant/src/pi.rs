//! One loop: a part that goes with the error, and one that adds it up.

use crate::STEP_S;

/// The tuning of a loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pi {
    /// How far the output moves for an error of 1. Above 0.
    pub gain: f64,
    /// How long an error has to stand until its sum moves the output as far as `gain` does at once, s. Above 0.
    pub integral_s: f64,
}

/// Where a loop stands after a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopState {
    /// What the loop gives.
    pub output: f64,
    /// The part of it that adds up. It is always between the ends of the output.
    pub integral: f64,
}

impl LoopState {
    /// A loop that does not run, and that keeps nothing from when it did.
    pub(crate) const AT_REST: Self = Self {
        output: 0.0,
        integral: 0.0,
    };
}

impl Pi {
    /// A step from `integral` with `error`, which is above 0 when the output has to rise. `ends` are the least and the
    /// most of the output.
    ///
    /// The integral is kept between the same ends. So when the error turns, the output leaves its end in that step,
    /// however long it was there.
    ///
    /// An error that is no number, or has no end, counts as none: the loop holds.
    pub(crate) fn step(&self, integral: f64, error: f64, ends: (f64, f64)) -> LoopState {
        let error = if error.is_finite() { error } else { 0.0 };
        let proportional = self.gain * error;
        let integral = within(integral + proportional * (STEP_S / self.integral_s), ends);
        LoopState {
            output: within(proportional + integral, ends),
            integral,
        }
    }
}

/// `value`, or the end that it is past. What is no number is the least.
pub(crate) fn within(value: f64, (least, most): (f64, f64)) -> f64 {
    if value >= most {
        most
    } else if value > least {
        value
    } else {
        least
    }
}
