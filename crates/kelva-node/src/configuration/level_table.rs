//! The level table of the file.
//!
//! The shape of the section is checked here: the seven names, a number that is a BACnet priority for each,
//! and the three fields of the confirmation. The rules of the table, such as the order of the levels and the
//! priorities that nobody may use, belong to [`LevelTable`], which is made here. So a table that the command
//! path would not take does not pass the check.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_points::command::{Level, LevelTable, PersonName, TableRefused};
use toml::value::{Datetime, Offset};

use super::finding::{Place, Problem};
use super::section::{Found, Section};

/// That a person confirmed the level table for the site. Nobody checked who wrote it.
struct Confirmation {
    by: PersonName,
    at: SystemTime,
}

/// Reads the section.
pub(super) fn read(section: &Section<'_>) -> Option<LevelTable> {
    let table = section
        .required("priorities")
        .and_then(|field| field.table(priorities));
    let confirmation = confirmation(section);
    let table = table??;
    Some(match confirmation? {
        Some(Confirmation { by, at }) => table.confirmed(by, at),
        None => table,
    })
}

/// The table with the priorities of the file. It names the first rule that they break, at the level that
/// breaks it.
fn priorities(section: &Section<'_>) -> Option<LevelTable> {
    // Every level is read before the first one that is missing ends this.
    let levels = Level::ALL.map(|level| {
        let Found { value, place } = section.required(level.code())?.integer(1..=16)?;
        Some((u8::try_from(value).ok()?, place))
    });
    let levels: Vec<(u8, Place)> = levels.into_iter().collect::<Option<_>>()?;
    let mut slots = [0; Level::ALL.len()];
    for (slot, (priority, _)) in slots.iter_mut().zip(&levels) {
        *slot = *priority;
    }
    LevelTable::new(slots)
        .map_err(|refused| {
            let (TableRefused::SlotNotAssignable { level, .. }
            | TableRefused::SharedSlot { weaker: level, .. }
            | TableRefused::OutOfOrder { weaker: level, .. }) = refused;
            let (_, place) = &levels[level as usize];
            section
                .context
                .findings
                .add(place, Problem::LevelTable(refused));
        })
        .ok()
}

/// `None` is a mistake, and `Some(None)` a table that nobody confirmed.
fn confirmation(section: &Section<'_>) -> Option<Option<Confirmation>> {
    const CONFIRMED: &str = "`confirmed = true`";
    const NOT_CONFIRMED: &str = "`confirmed = false`";
    let confirmed = section.required("confirmed").and_then(|it| it.boolean());
    match confirmed.map(|found| found.value) {
        Some(true) => {
            let by = section.needed("confirmed_by", CONFIRMED);
            let by = by.and_then(|field| {
                let name = PersonName::new(field.words()?.value.as_str()).ok();
                if name.is_none() {
                    field.refuse(Problem::UnusableText);
                }
                name
            });
            let at = section.needed("confirmed_at", CONFIRMED);
            let at = at.and_then(|field| {
                let instant = instant(field.datetime()?.value);
                if instant.is_none() {
                    field.refuse(Problem::NotAnInstant);
                }
                instant
            });
            Some(Some(Confirmation { by: by?, at: at? }))
        }
        Some(false) => {
            section.forbid("confirmed_by", NOT_CONFIRMED);
            section.forbid("confirmed_at", NOT_CONFIRMED);
            Some(None)
        }
        None => {
            // They are keys of this table all the same.
            section.optional("confirmed_by");
            section.optional("confirmed_at");
            None
        }
    }
}

/// The moment that a date and time with an offset names, from 1970 on. Without an offset it names none.
fn instant(given: &Datetime) -> Option<SystemTime> {
    let (date, time, offset) = (given.date?, given.time?, given.offset?);
    let offset = match offset {
        Offset::Z => 0,
        Offset::Custom { minutes } => i64::from(minutes),
    };
    let days = days_since_1970(date.year.into(), date.month.into(), date.day.into());
    let minutes = (days * 24 + i64::from(time.hour)) * 60 + i64::from(time.minute) - offset;
    // A leap second is the first second of the next minute, as in every other time of the system.
    let seconds = minutes * 60 + i64::from(time.second.unwrap_or(0));
    let since = Duration::new(u64::try_from(seconds).ok()?, time.nanosecond.unwrap_or(0));
    UNIX_EPOCH.checked_add(since)
}

/// The days from 1 January 1970 to a date of the Gregorian calendar. `month` is from 1 to 12.
///
/// It counts in years that begin in March, so that a leap day is the last of its year.
const fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let month = (month + 9) % 12;
    let leap_days = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    // 719,468 days lie between 1 March of the year 0 and 1 January 1970.
    year * 365 + leap_days + (153 * month + 2) / 5 + (day - 1) - 719_468
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use super::*;

    fn seconds(text: &str) -> Option<u64> {
        let instant = instant(&text.parse().unwrap())?;
        Some(instant.duration_since(UNIX_EPOCH).unwrap().as_secs())
    }

    #[test]
    fn a_date_and_time_with_an_offset_is_one_moment_on_leap_days_and_across_midnight() {
        for (text, expected) in [
            ("1970-01-01T00:00:00Z", 0),
            ("1970-01-01T01:00:00+01:00", 0),
            ("2000-02-29T12:00:00Z", 951_825_600),
            ("2000-03-01T00:00:00Z", 951_868_800),
            ("2024-12-31T23:59:59Z", 1_735_689_599),
            ("2026-12-19T14:30:00Z", 1_797_690_600),
            ("2026-12-19T09:30:00-05:00", 1_797_690_600),
            ("2026-12-20T00:15:00+09:45", 1_797_690_600),
            ("2016-12-31T23:59:60Z", 1_483_228_800),
            ("2100-03-01T00:00:00Z", 4_107_542_400),
        ] {
            assert_eq!(seconds(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn every_day_of_four_hundred_years_follows_the_one_before() {
        let mut expected = 0;
        for year in 1970..2370 {
            let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let february = if is_leap { 29 } else { 28 };
            let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
            for (month, days) in (1..).zip(months) {
                for day in 1..=days {
                    assert_eq!(days_since_1970(year, month, day), expected);
                    expected += 1;
                }
            }
        }
    }

    #[test]
    fn a_time_without_an_offset_or_before_1970_names_no_moment() {
        for text in [
            "2026-12-19T14:30:00",
            "2026-12-19",
            "14:30:00",
            "1969-12-31T23:59:59Z",
            "1970-01-01T00:00:00+01:00",
            "0000-01-01T00:00:00Z",
        ] {
            assert_eq!(seconds(text), None, "{text}");
        }
        assert!(seconds("9999-12-31T23:59:59Z").is_some());
    }
}
