//! The hours of a building: when the fan runs, and which setpoints stand.

/// When the fan runs and when people are there, in whole milliseconds since midnight. Every day has the same hours.
///
/// The fan runs from the morning start until the occupancy ends, and is off at night, however cold a zone gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hours {
    /// When the fan starts. At the same time as the occupancy there is no morning start.
    pub morning_start_ms: u64,
    /// When the occupancy begins. Nothing else ends the morning start.
    pub occupied_from_ms: u64,
    /// When the occupancy ends, and with it the day of the fan. At most the length of a day.
    pub occupied_until_ms: u64,
}

/// Which part of the day it is for the controllers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    /// The fan is off.
    Night,
    /// The fan runs with the setpoints of the occupancy, and no outdoor air has to come in.
    MorningStart,
    /// The building is occupied.
    Occupied,
}

impl Hours {
    /// The period that a time of day is in. Each begins with its first millisecond.
    pub fn period(&self, time_of_day_ms: u64) -> Period {
        if time_of_day_ms < self.morning_start_ms || time_of_day_ms >= self.occupied_until_ms {
            Period::Night
        } else if time_of_day_ms < self.occupied_from_ms {
            Period::MorningStart
        } else {
            Period::Occupied
        }
    }
}

/// A pair of zone setpoints, °C. In between no loop of the zone has to act.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setpoints {
    /// Below it the zone is heated.
    pub heating: f64,
    /// Above it the zone is cooled. It is above `heating`.
    pub cooling: f64,
}
