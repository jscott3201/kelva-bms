//! The three types of day: what is outdoors, what the gains are, and where a day begins.

use crate::{Day, Openings, Start, Water};

/// A type of day of the gate plant. Every day of a type is the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayType {
    /// Frost in the night and a little above it in the afternoon, with little sun: the zones are heated, and the
    /// supply air in the morning.
    Winter,
    /// A cool night and a mild afternoon: most of the cooling comes from outdoors.
    Shoulder,
    /// A warm night and a hot afternoon with much sun: the cooling coil works all day.
    Summer,
}

impl DayType {
    /// Every type, in the order of the year.
    pub const ALL: [Self; 3] = [Self::Winter, Self::Shoulder, Self::Summer];

    /// The outdoor air, °C, and the gains of a zone, kW, by the hour from midnight on.
    ///
    /// The outdoor air is coldest about sunrise and warmest in the middle of the afternoon. The gains are what runs in
    /// an empty office, and from 07:00 to 18:00 people, light and equipment, with the sun on top: little of it in
    /// winter and much in summer.
    pub fn day(self) -> Day {
        match self {
            Self::Winter => Day {
                outdoor_air: [
                    -3.5, -4.0, -4.5, -5.0, -5.5, -6.0, -6.0, -6.0, -5.0, -3.5, -2.0, -0.5, 0.5,
                    1.5, 2.0, 2.0, 1.5, 0.5, -0.5, -1.0, -1.5, -2.0, -2.5, -3.0,
                ],
                gains: [
                    0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 1.0, 1.7, 2.2, 2.4, 2.5, 2.4, 2.5, 2.5, 2.4,
                    2.2, 1.8, 1.2, 0.9, 0.8, 0.8, 0.8, 0.8,
                ],
            },
            Self::Shoulder => Day {
                outdoor_air: [
                    9.0, 8.5, 8.0, 7.5, 7.0, 6.5, 6.5, 7.0, 8.5, 10.5, 12.5, 14.0, 15.5, 16.5,
                    17.0, 17.0, 16.5, 15.5, 14.0, 12.5, 11.5, 10.5, 10.0, 9.5,
                ],
                gains: [
                    0.6, 0.6, 0.6, 0.6, 0.6, 0.6, 0.6, 1.0, 1.9, 2.5, 2.8, 2.9, 2.8, 3.0, 3.0, 2.9,
                    2.6, 2.1, 1.2, 0.8, 0.6, 0.6, 0.6, 0.6,
                ],
            },
            Self::Summer => Day {
                outdoor_air: [
                    21.5, 21.0, 20.5, 20.0, 19.5, 19.5, 20.0, 21.0, 22.5, 24.5, 26.5, 28.5, 30.0,
                    31.0, 32.0, 32.0, 31.5, 30.5, 29.0, 27.0, 25.0, 24.0, 23.0, 22.0,
                ],
                gains: [
                    0.6, 0.6, 0.6, 0.6, 0.6, 0.7, 0.8, 1.2, 2.2, 2.8, 3.1, 3.2, 3.1, 3.3, 3.3, 3.2,
                    2.9, 2.4, 1.4, 0.9, 0.7, 0.6, 0.6, 0.6,
                ],
            },
        }
    }

    /// Midnight in a building that is empty since the evening, with the fan off and everything shut: the temperatures
    /// to which the zones come back after each day of the type.
    pub fn start(self, water: Water) -> Start {
        Start {
            time_of_day_ms: 0,
            fan: 0.0,
            positions: Openings::CLOSED,
            water,
            zone_temperatures: match self {
                Self::Winter => [17.4, 15.7, 19.3, 14.7, 20.3],
                Self::Shoulder => [22.1, 20.8, 23.1, 19.7, 23.5],
                Self::Summer => [25.6, 25.5, 25.7, 25.3, 25.8],
            },
        }
    }
}
