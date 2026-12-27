//! Civil time as a person reads it.

use std::time::{SystemTime, UNIX_EPOCH};

const SECOND: i128 = 1_000_000_000;
const DAY: i128 = 24 * 3600;

/// Days from 1 March of the year 0 to 1 January 1970.
const TO_1970: i128 = 719_468;

/// The days of 400 years, which are the same number wherever they begin.
const ERA: i128 = 146_097;

/// The civil `time` as a person reads it, such as `2027-01-15T08:00:05Z`, with nine digits of a second when it is not a
/// whole one.
#[must_use]
pub fn utc_text(time: SystemTime) -> String {
    let nanos = match time.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_nanos() as i128,
        Err(before) => -(before.duration().as_nanos() as i128),
    };
    let (seconds, nanos) = (nanos.div_euclid(SECOND), nanos.rem_euclid(SECOND));
    let (year, month, day) = date(seconds.div_euclid(DAY));
    let second = seconds.rem_euclid(DAY);
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    let fraction = match nanos {
        0 => String::new(),
        nanos => format!(".{nanos:09}"),
    };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}{fraction}Z")
}

/// The year, month and day this many days after 1 January 1970, in the Gregorian calendar.
///
/// It counts years from 1 March, so that a leap day is the last day of its year. This is the well-known
/// `civil_from_days` of Howard Hinnant.
fn date(days: i128) -> (i128, i128, i128) {
    let days = days + TO_1970;
    let (era, day) = (days.div_euclid(ERA), days.rem_euclid(ERA));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    // From March, which is 0. The lengths of the months repeat every 153 days.
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let year = year + era * 400;
    if month < 10 {
        (year, month + 3, day)
    } else {
        (year + 1, month - 9, day)
    }
}
