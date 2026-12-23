//! The site's time zone: which zone data it comes from, and what the local time is at an instant.
//!
//! The node records instants in UTC, which the [clock port](crate::clock) tells. Local time is worked out from them
//! where a person, a report or a schedule needs it, by the rules of the site's zone. Governments change these rules at
//! days' notice, so there are two copies of the zone data, the operating system's and one that is a part of the node,
//! and [`choose`] takes the newer one when the node starts. A [`TimeZone`] says which one it comes from.
//!
//! ```
//! use kelva_base::time_zone::{Instants, LocalDateTime, SystemZones, ZoneName, choose};
//!
//! let name = ZoneName::new("America/Chicago")?;
//! let zone = choose(&name, &SystemZones::installed())?;
//! println!("{name} by release {}", zone.data().release());
//!
//! // On 8 March 2026 the clocks there went from 02:00 to 03:00.
//! let half_past_two = LocalDateTime::new((2026, 3, 8), (2, 30, 0))?;
//! let Instants::Skipped { first_after, .. } = zone.instants(half_past_two)? else {
//!     panic!("no clock there has shown this time");
//! };
//! let shown = zone.local_time(first_after)?;
//! assert_eq!(shown.date_time.to_string(), "2026-03-08T03:00:00");
//! assert_eq!(shown.offset_seconds, -5 * 3600);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # One copy for every zone
//!
//! Two zones by the rules of two releases could disagree about one instant. So the choice is made once, for the site's
//! own zone, and whoever needs another zone asks [`ZoneData::zone`] of the copy that was chosen.
//!
//! # What is read
//!
//! [`choose`] and [`ZoneData::zone`] read the zone files of the operating system, and nothing here reads anything else:
//! not the operating system's own zone, not `TZ` and not `TZDIR`. The crate behind this, `jiff`, reads them when some
//! of its features are on. They are off, a test holds that for every crate of the workspace, and no type of `jiff` is
//! seen outside.
//!
//! The module is there with the feature `time-zone`. The command line tool does not turn it on, so that it does not
//! carry the bundled copy.
//!
//! The design is the units, locale and time note, `docs/design/units-locale-time.md` (AIO-408), "Zone rules".

mod data;
mod local;
mod name;
mod system;

use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use jiff::tz::{AmbiguousOffset, Offset, TimeZone as Rules};

pub use data::{NoSuchZone, Reason, Release, Source, ZoneData, choose, choose_utc};
pub use local::{Instants, LocalDateTime, LocalTime, NoSuchDateTime, OutOfRange};
pub use name::{LONGEST_NAME, NotAZoneName, ZoneName};
pub use system::SystemZones;

/// A time zone with its rules, and the zone data that they come from. Only [`choose`], [`choose_utc`] and
/// [`ZoneData::zone`] give one.
#[derive(Clone, Debug)]
pub struct TimeZone {
    name: ZoneName,
    data: ZoneData,
    rules: Rules,
}

impl TimeZone {
    /// Its name, as it was asked for.
    #[must_use]
    pub const fn name(&self) -> &ZoneName {
        &self.name
    }

    /// The zone data that its rules come from.
    #[must_use]
    pub const fn data(&self) -> &ZoneData {
        &self.data
    }

    /// What the clocks in this zone show at `instant`.
    ///
    /// # Errors
    ///
    /// [`OutOfRange`] when `instant` is not in the range that it names.
    pub fn local_time(&self, instant: SystemTime) -> Result<LocalTime, OutOfRange> {
        let instant = Timestamp::try_from(instant).map_err(|_| OutOfRange)?;
        let offset = self.rules.to_offset(instant);
        Ok(LocalTime {
            date_time: LocalDateTime(offset.to_datetime(instant)),
            offset_seconds: offset.seconds(),
        })
    }

    /// When the clocks in this zone show `local`: once, never or twice.
    ///
    /// # Errors
    ///
    /// [`OutOfRange`] when the answer needs an instant that is not in the range that it names.
    pub fn instants(&self, local: LocalDateTime) -> Result<Instants, OutOfRange> {
        // The offsets that `jiff` gives are candidates, and one counts only when the clocks have it at its instant.
        // `jiff` asks the rule for the time after the last recorded change about instants before that change too, and of
        // two changes that are closer together than they move the clocks it looks at one alone.
        let [larger, smaller] = match self.rules.to_ambiguous_timestamp(local.0).offset() {
            AmbiguousOffset::Unambiguous { offset } => [offset, offset],
            AmbiguousOffset::Fold { before, after } => [before, after],
            AmbiguousOffset::Gap { before, after } => [after, before],
        };
        let read_with = |offset: Offset| offset.to_timestamp(local.0).map_err(|_| OutOfRange);
        let [earlier, later] = [read_with(larger)?, read_with(smaller)?];
        let counts = |instant, offset| self.rules.to_offset(instant) == offset;
        match (counts(earlier, larger), counts(later, smaller)) {
            (true, true) if earlier != later => Ok(Instants::Twice {
                first: system_time(earlier)?,
                second: system_time(later)?,
            }),
            (true, _) => Ok(Instants::One(system_time(earlier)?)),
            (false, true) => Ok(Instants::One(system_time(later)?)),
            (false, false) => {
                // The larger offset is the one from the change on, so `earlier` is an instant before the change. There
                // can be another change between the two, which does not bring the clocks past the time.
                let mut changes = self.rules.following(earlier);
                let change = changes
                    .find(|change| change.offset().to_datetime(change.timestamp()) > local.0);
                let first_after = system_time(change.ok_or(OutOfRange)?.timestamp())?;
                let last_before = first_after.checked_sub(Duration::from_nanos(1));
                Ok(Instants::Skipped {
                    last_before: last_before.ok_or(OutOfRange)?,
                    first_after,
                })
            }
        }
    }
}

fn system_time(instant: Timestamp) -> Result<SystemTime, OutOfRange> {
    SystemTime::try_from(instant).map_err(|_| OutOfRange)
}

#[cfg(test)]
mod tests;
