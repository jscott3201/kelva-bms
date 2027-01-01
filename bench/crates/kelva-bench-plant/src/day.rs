//! The day around the plant: outdoor air and gains.

use crate::params::MOST;
use crate::refusal::{OutOfRange, in_range, temperature};

/// The length of a day, in milliseconds.
pub const DAY_MS: u64 = 24 * HOUR_MS;

const HOUR_MS: u64 = 3_600_000;

/// What changes around the plant in a day: two tables with a value for each full hour, from midnight on.
///
/// Between two hours the value goes in a straight line, and from 23:00 to that of midnight. Every day is the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    /// The temperature of the outdoor air, °C, from -273.15 to 1,000.
    pub outdoor_air: [f64; 24],
    /// The gains of a zone, kW: the heat of people, light and equipment. Each zone takes them times its own
    /// [`crate::ZoneParams::gains_factor`]. Below 0 they take heat out.
    pub gains: [f64; 24],
}

impl Day {
    pub(crate) fn check(&self) -> Result<(), OutOfRange> {
        for (hour, &value) in self.outdoor_air.iter().enumerate() {
            temperature("outdoor air at hour", Some(hour), value)?;
        }
        for (hour, &value) in self.gains.iter().enumerate() {
            in_range("gains at hour", Some(hour), value, (-MOST, MOST))?;
        }
        Ok(())
    }
}

/// The value of a table at a time of day.
pub(crate) fn at(table: &[f64; 24], time_of_day_ms: u64) -> f64 {
    let hour = (time_of_day_ms / HOUR_MS) as usize;
    let into = (time_of_day_ms % HOUR_MS) as f64 / HOUR_MS as f64;
    // The remainder keeps both places inside the table, whatever the time is.
    let (from, to) = (table[hour % 24], table[(hour + 1) % 24]);
    from + into * (to - from)
}
