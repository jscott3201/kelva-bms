//! The input gate: what stands between a point and the program.
//!
//! It is the one place that decides whether a value may go into a frame. Only a value that passes
//! every check does, and nothing is ever put in the place of one that does not.

use kelva_base::clock::MonotonicTime;
use kelva_points::point::{Kind, PointUnit};
use kelva_points::sample::Value;
use kelva_points::table::{PointState, Reading, UnknownPoint};

use crate::binding::{BoundInput, DeviceFault, OutOfService};
use crate::frame::{HoldCause, InputRecord};

impl BoundInput {
    /// The value for the program, or the first reason why there is none. `lost_at` is when the last
    /// [loss](crate::losses) that concerns the input was told, on the boot clock.
    pub(crate) fn check(
        &self,
        reading: &Result<Reading, UnknownPoint>,
        lost_at: Option<MonotonicTime>,
    ) -> Result<oce_api::Value, HoldCause> {
        let reading = reading.as_ref().map_err(|_| HoldCause::NoSuchPoint)?;
        // What arrived at that very moment may have been read before it. It is the arrival itself that is compared, and
        // not the time that the tracker of the input is told, which can be earlier.
        let is_from_before = lost_at.is_some_and(|lost_at| {
            let arrival = reading.arrival();
            arrival.is_none_or(|arrival| arrival.received <= lost_at)
        });
        // The states that are not ok may hold a last value. It is there to be shown.
        let (value, age) = match reading.state() {
            PointState::Ok { .. } | PointState::Bad { .. } if is_from_before => {
                return Err(HoldCause::Stale);
            }
            PointState::Ok { value, age } => (value, age),
            PointState::Disabled => return Err(HoldCause::Disabled),
            PointState::Down { .. } => return Err(HoldCause::Down),
            PointState::NeverRead => return Err(HoldCause::NeverRead),
            PointState::Stale { .. } => return Err(HoldCause::Stale),
            PointState::Bad { .. } => return Err(HoldCause::Bad),
        };
        if self.binding.max_age.is_some_and(|max_age| age >= max_age) {
            return Err(HoldCause::TooOld);
        }
        // The quality is ok, so the last sample is the one that brought the value. A device that said
        // nothing reports no fault.
        let flags = reading
            .arrival()
            .and_then(|arrival| arrival.flags)
            .unwrap_or_default();
        if flags.fault && self.binding.device_fault == DeviceFault::Hold {
            return Err(HoldCause::DeviceFault);
        }
        if flags.out_of_service && self.binding.out_of_service == OutOfService::Hold {
            return Err(HoldCause::OutOfService);
        }
        self.admit(value, reading.point().unit())
    }

    /// The checks of the value itself, which goes to the program in the unit that it takes.
    fn admit(&self, value: &Value, unit: Option<PointUnit>) -> Result<oce_api::Value, HoldCause> {
        let admitted = match (self.kind, value) {
            (Kind::Number, &Value::Number(number)) => oce_api::Value::Real(number),
            (Kind::Boolean, &Value::Boolean(on)) => oce_api::Value::Boolean(on),
            _ => return Err(HoldCause::WrongKind),
        };
        // The point may have been given another unit since it was bound.
        if unit != self.binding.point_unit {
            return Err(HoldCause::WrongUnit);
        }
        let oce_api::Value::Real(number) = admitted else {
            return Ok(admitted);
        };
        let number = match self.conversion {
            Some(conversion) => conversion.apply(number),
            None => Ok(number),
        };
        // One that is too large in the unit of the program is no finite number there.
        let number = number.ok().filter(|number| number.is_finite());
        let number = number.ok_or(HoldCause::NotFinite)?;
        let range = self.range.as_ref();
        if range.is_some_and(|range| !range.contains(&number)) {
            return Err(HoldCause::OutOfRange);
        }
        Ok(oce_api::Value::Real(number))
    }

    /// What the frame's record says of this input, whether it passes or not. The value is as the point has it.
    pub(crate) fn record(&self, reading: &Result<Reading, UnknownPoint>) -> InputRecord {
        let reading = reading.as_ref().ok();
        InputRecord {
            name: self.name.clone(),
            value: reading.and_then(|reading| match reading.state() {
                PointState::Ok { value, .. } => Some(value.clone()),
                _ => None,
            }),
            quality: reading.map(Reading::quality),
            flags: reading
                .and_then(Reading::arrival)
                .and_then(|arrival| arrival.flags),
        }
    }
}

#[cfg(test)]
mod tests;
