//! `source` and `clock`: what a case is for, and when it is.

use std::time::SystemTime;

use kelva_base::time_zone::{Instants, LocalDateTime, SystemZones, TimeZone, ZoneName, choose};

use super::fields::{Field, LONGEST_NAME, LONGEST_TEXT};
use super::words;
use crate::ErrorName::{self, BadValue, TooMany};
use crate::{CaseError, Clock, PlantIdentity, Recorded, Simulated, Source};

/// The longest case, and the longest time before it: 366 days.
const LONGEST_S: i64 = 366 * 86_400;
const LONGEST_STEP_S: i64 = 3_600;
const MOST_FRAMES: i64 = 600_000;

/// The first and the last day on which a case can begin, so that every time within 3,650 days of it is in the years 1 to
/// 9999.
const FIRST_DAY: (i16, u8, u8) = (10, 12, 30);
const LAST_DAY: (i16, u8, u8) = (9990, 1, 2);

/// The fields of every source, whatever its kind.
const EVERY: &str = "plant weather plant_digest plant_version weather_digest warmup_s seed \
                     dataset version file_digest licence measured";

pub fn source(field: Field<'_>) -> Result<Source, CaseError> {
    let source = field.object()?;
    source.has_only("kind", EVERY, "")?;
    let line = field.at.line;
    let kinds = [("simulated", true), ("recorded", false)];
    if !source.need("kind")?.choice(&kinds)? {
        source.has_only(
            "kind dataset version file_digest licence measured",
            "",
            EVERY,
        )?;
        let dataset = source.need("dataset")?;
        dataset.formed(LONGEST_TEXT, words::is_dataset, "a DOI or a web address")?;
        return Ok(Source::Recorded(Recorded {
            line,
            dataset: dataset.text(LONGEST_TEXT)?,
            version: source.need("version")?.text(LONGEST_TEXT)?,
            file_digest: digest(source.need("file_digest")?)?,
            licence: source.need("licence")?.text(LONGEST_TEXT)?,
            measured: source.need("measured")?.flag()?,
        }));
    }
    let optional = "plant_digest plant_version weather_digest warmup_s seed";
    source.has_only("kind plant weather", optional, EVERY)?;
    let plant = name(source.need("plant")?)?;
    let identity = match (source.get("plant_digest"), source.get("plant_version")) {
        (Some(its), None) => PlantIdentity::Digest(digest(its)?),
        (None, Some(its)) => PlantIdentity::Version(its.text(LONGEST_TEXT)?),
        _ => {
            let expected = "exactly one of plant_digest and plant_version";
            return field.refuse(ErrorName::PlantIdentity, expected);
        }
    };
    let warmup = |field: Field<'_>| field.whole(0..=LONGEST_S);
    Ok(Source::Simulated(Simulated {
        line,
        plant,
        identity,
        weather: name(source.need("weather")?)?,
        weather_digest: source.maybe("weather_digest", digest)?,
        warmup_s: source.maybe("warmup_s", warmup)?.unwrap_or(0),
        seed: source.maybe("seed", Field::seed)?,
    }))
}

fn digest(field: Field<'_>) -> Result<String, CaseError> {
    field.formed(71, words::is_digest, "sha256: and 64 lower-case hex digits")
}

fn name(field: Field<'_>) -> Result<String, CaseError> {
    let name = field.text(LONGEST_NAME)?;
    match words::is_path(&name) {
        true => field.refuse(BadValue, "a name, never a path"),
        false => Ok(name),
    }
}

pub fn clock(field: Field<'_>) -> Result<Clock, CaseError> {
    let clock = field.object()?;
    clock.has_only("start timezone duration_s step_s", "", "")?;
    let zone = clock.need("timezone")?;
    let Some(its_zone) = zone.raw_text().and_then(time_zone) else {
        return zone.refuse(BadValue, "a time zone, such as America/Chicago");
    };
    let start = clock.need("start")?;
    let its_start = start.raw_text().and_then(local_time);
    let Some((its_start, instant)) = its_start.and_then(|it| shown_once(it, &its_zone)) else {
        let expected = "YYYY-MM-DDTHH:MM:SS, which clocks in the zone show exactly once";
        return start.refuse(BadValue, expected);
    };
    let step_s = clock.need("step_s")?.whole(1..=LONGEST_STEP_S)?;
    let duration = clock.need("duration_s")?;
    let duration_s = duration.whole(1..=LONGEST_S)?;
    if duration_s % step_s != 0 {
        return duration.refuse(BadValue, format!("a multiple of step_s, {step_s}"));
    }
    if duration_s / step_s > MOST_FRAMES {
        return duration.refuse(TooMany, format!("at most {MOST_FRAMES} frames of step_s"));
    }
    Ok(Clock {
        line: field.at.line,
        start: its_start,
        instant,
        zone: its_zone,
        duration_s,
        step_s,
    })
}

/// The zone by the data that is bundled with this build: in a folder without a name no machine has a copy of its own.
fn time_zone(name: &str) -> Option<TimeZone> {
    let name = ZoneName::new(name).ok()?;
    choose(&name, &SystemZones::at("")).ok()
}

/// The local time that `text` writes as `YYYY-MM-DDTHH:MM:SS`, if a calendar has it.
fn local_time(text: &str) -> Option<LocalDateTime> {
    let form = "0000-00-00T00:00:00";
    let is_as = |(byte, its): (u8, u8)| match its {
        b'0' => byte.is_ascii_digit(),
        _ => byte == its,
    };
    if text.len() != form.len() || !text.bytes().zip(form.bytes()).all(is_as) {
        return None;
    }
    let number = |from: usize| text.get(from..from + 2)?.parse().ok();
    let date = (text.get(..4)?.parse().ok()?, number(5)?, number(8)?);
    LocalDateTime::new(date, (number(11)?, number(14)?, number(17)?)).ok()
}

/// `start` with its instant, when clocks in the `zone` show it exactly once and every time of the case is a date.
fn shown_once(start: LocalDateTime, zone: &TimeZone) -> Option<(LocalDateTime, SystemTime)> {
    match zone.instants(start) {
        Ok(Instants::One(instant)) if (FIRST_DAY..=LAST_DAY).contains(&start.date()) => {
            Some((start, instant))
        }
        _ => None,
    }
}
