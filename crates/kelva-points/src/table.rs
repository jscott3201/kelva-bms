//! The latest-value table: the last sample of every point, in memory.
//!
//! Two handles share one table. [`Intake`] is the only way in, for whoever runs the drivers.
//! [`LatestValues`] is the way out, for everyone else, and nothing can be written through it.
//!
//! ```
//! use std::time::{Duration, UNIX_EPOCH};
//!
//! use kelva_base::clock::Clock;
//! use kelva_base::id::PointId;
//! use kelva_points::point::{Accepts, Point, Unit};
//! use kelva_points::sample::{Observation, Value, Via};
//! use kelva_points::table::{Intake, PointState, Quality};
//! use kelva_points::text::FieldText;
//!
//! let id = PointId::mint(UNIX_EPOCH, [7; 10])?;
//! let supply_air = Point {
//!     id,
//!     name: FieldText::new("Supply air temperature"),
//!     accepts: Accepts::Number {
//!         unit: Some(Unit::DegreesCelsius),
//!         range: Some(-40.0..=80.0),
//!     },
//!     stale_after: Duration::from_secs(15),
//!     enabled: true,
//! };
//!
//! let intake = Intake::new([supply_air], Clock::system(), 1)?;
//! let latest = intake.latest_values();
//! assert_eq!(latest.read(id)?.quality(), Quality::NeverRead);
//!
//! intake.take(id, Observation {
//!     value: Ok(Value::Number(13.0)),
//!     flags: None,
//!     via: Via::FirstRead,
//! })?;
//!
//! match latest.read(id)?.state() {
//!     PointState::Ok { value, age } => {
//!         assert_eq!(value, &Value::Number(13.0));
//!         assert!(age < Duration::from_secs(15));
//!     }
//!     not_usable => panic!("{not_usable:?}"),
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A reader cannot write:
//!
//! ```compile_fail,E0599
//! use kelva_base::id::PointId;
//! use kelva_points::sample::Observation;
//! use kelva_points::table::LatestValues;
//!
//! fn write(latest: &LatestValues, id: PointId, observation: Observation) {
//!     latest.take(id, observation);
//! }
//! ```
//!
//! # How readers and writers share it
//!
//! Each point has one entry, which is never changed. A writer makes a new entry and puts it in the
//! place of the old one; a reader takes a reference to the entry that is there.
//!
//! - **A reader gets one whole sample.** Until a write puts its new entry in place a reader gets the
//!   old one, and from then on the new one. There is nothing in between.
//! - **A slow reader does not hold up a writer.** The two meet only in the lock of one point, which
//!   a reader holds while it copies one pointer. It has let go before it reads the clock, judges the
//!   sample and returns, and a [`Reading`] holds no lock: however long a caller keeps one, or
//!   whatever it does with it, the next write goes on. The longest that a writer can wait is for the
//!   operating system to run a thread again that it put aside during that copy.
//! - **A slow writer does not hold up a reader.** A writer checks, stamps and builds the entry
//!   before it takes the lock of the point, and swaps one pointer under it.
//! - **Writers take turns** under a lock of their own, which no reader takes. So sequence numbers
//!   rise in the order in which entries appear, and a reader never sees the sequence number or the
//!   receive time of a point go back. Nothing waits for a device or runs a caller's code under
//!   that lock.
//!
//! A read is a search for the id, a pointer copied under a free lock and a reading of the clock; it
//! allocates nothing. A read of many points reads the clock once. A write allocates one entry.
//!
//! # What the table does not promise
//!
//! Points are read one after another, so [`LatestValues::read_many`] is not one instant of the
//! building. Each value carries its own age instead.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::id::PointId;

use crate::point::{Accepts, Point};
use crate::sample::{Arrival, BadCause, Observation, ReceiveStamp, Value};
use crate::text::FieldText;

/// The one way into the table. Every value of every point goes through here, whatever its source.
///
/// Give it to what collects values and to nothing else; a service that uses values gets a
/// [`LatestValues`]. Clones share one table.
#[derive(Clone, Debug)]
pub struct Intake(Arc<Table>);

/// The latest sample of every point, for any reader on any thread. Clones share one table.
#[derive(Clone, Debug)]
pub struct LatestValues(Arc<Table>);

#[derive(Debug)]
struct Table {
    clock: Clock,
    boot: u64,
    /// The sequence number given last. A writer holds it through its whole change; a reader never
    /// takes it.
    sequence: Mutex<u64>,
    /// The points do not change after the table is made, so finding one takes no lock.
    slots: BTreeMap<PointId, Slot>,
}

/// The place of one point's latest entry.
///
/// Its lock is held for one copy or one swap of a pointer and never leaves this type, so that nothing
/// else can happen under it.
///
/// It is the standard library's lock and not a lock-free pointer, which needs unsafe code that is
/// hard to prove right: a mistake there can hand a reader the sample of another point.
#[derive(Debug)]
struct Slot(Mutex<Arc<Entry>>);

impl Slot {
    fn new(entry: Entry) -> Self {
        Self(Mutex::new(Arc::new(entry)))
    }

    fn latest(&self) -> Arc<Entry> {
        Arc::clone(&self.lock())
    }

    /// Only a writer whose turn it is calls this.
    fn replace(&self, entry: Entry) {
        let entry = Arc::new(entry);
        let before = mem::replace(&mut *self.lock(), entry);
        // The lock is free again before the old entry is.
        drop(before);
    }

    fn lock(&self) -> MutexGuard<'_, Arc<Entry>> {
        // Nothing under the lock can panic, and a pointer is always whole.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// All that the table knows of one point. It is replaced whole and never changed.
#[derive(Debug)]
struct Entry {
    point: Arc<Point>,
    /// Why the point is down, when its driver said so after the last sample.
    down: Option<FieldText>,
    /// The last sample taken in since the point was enabled.
    last: Option<Sample>,
}

#[derive(Clone, Debug)]
struct Sample {
    value: Result<Value, BadCause>,
    arrival: Arrival,
}

impl Intake {
    /// Makes the table for `points`. An enabled point starts as never read and a disabled one as
    /// disabled; nothing is carried over from an earlier run.
    ///
    /// `boot` is the count of the node's starts, and goes into every [`ReceiveStamp`]. It must be a
    /// new number at every start, because the sequence numbers begin again.
    ///
    /// # Errors
    ///
    /// [`InvalidPoint`] for the first record that the table refuses.
    pub fn new(
        points: impl IntoIterator<Item = Point>,
        clock: Clock,
        boot: u64,
    ) -> Result<Self, InvalidPoint> {
        let mut slots = BTreeMap::new();
        for point in points {
            let id = point.id;
            if point.stale_after.is_zero() {
                return Err(InvalidPoint::NeverUsable(id));
            }
            if !has_usable_range(&point.accepts) {
                return Err(InvalidPoint::UnusableRange(id));
            }
            let slot = Slot::new(Entry::without_sample(point));
            if slots.insert(id, slot).is_some() {
                return Err(InvalidPoint::DuplicateId(id));
            }
        }
        Ok(Self(Arc::new(Table {
            clock,
            boot,
            sequence: Mutex::new(0),
            slots,
        })))
    }

    /// The reading side of this table.
    #[must_use]
    pub fn latest_values(&self) -> LatestValues {
        LatestValues(Arc::clone(&self.0))
    }

    /// Takes in one observation: checks it against the point's record, stamps it, and puts it in
    /// the place of the sample before it. The point is no longer down.
    ///
    /// A value that fails a check makes the point [`Quality::Bad`]. The value is dropped, and so is
    /// the good one before it. That is not an error here: the driver did its part.
    ///
    /// The receive time is the time of this call, so call it as soon as the answer is there.
    ///
    /// # Errors
    ///
    /// [`NotTaken`] when the table has no such point, or the point is disabled. Nothing changes
    /// then, and no sequence number is used.
    pub fn take(&self, point: PointId, observation: Observation) -> Result<(), NotTaken> {
        let slot = self.0.slot(point)?;
        let mut sequence = self.0.writing();
        let entry = enabled_entry(slot, point)?;
        let value = observation
            .value
            .map_err(BadCause::Unreadable)
            .and_then(|value| entry.point.check(value));
        // Read under the lock, so that receive times rise as sequence numbers do.
        let now = self.0.clock.now();
        *sequence += 1;
        let arrival = Arrival {
            stamp: ReceiveStamp {
                time: now.civil(),
                boot: self.0.boot,
                sequence: *sequence,
            },
            received: now.monotonic(),
            via: observation.via,
            flags: observation.flags,
        };
        slot.replace(Entry {
            point: Arc::clone(&entry.point),
            down: None,
            last: Some(Sample { value, arrival }),
        });
        Ok(())
    }

    /// Marks a point down because its device stopped answering. `reason` is the driver's, and may
    /// hold the device's words.
    ///
    /// The last value stays beside it, marked. The next observation that is taken in ends it.
    ///
    /// # Errors
    ///
    /// [`NotTaken`] when the table has no such point, or the point is disabled.
    pub fn mark_down(&self, point: PointId, reason: FieldText) -> Result<(), NotTaken> {
        let slot = self.0.slot(point)?;
        let _writing = self.0.writing();
        let entry = enabled_entry(slot, point)?;
        slot.replace(Entry {
            point: Arc::clone(&entry.point),
            down: Some(reason),
            last: entry.last.clone(),
        });
        Ok(())
    }

    /// Enables or disables a point. A point that changes loses its sample: an enabled one is never
    /// read until its next sample, however fresh the value was when it was disabled. A point that is
    /// as asked already stays as it is.
    ///
    /// # Errors
    ///
    /// [`UnknownPoint`] when the table has no such point.
    pub fn set_enabled(&self, point: PointId, enabled: bool) -> Result<(), UnknownPoint> {
        let slot = self.0.slot(point)?;
        let _writing = self.0.writing();
        let entry = slot.latest();
        if entry.point.enabled != enabled {
            slot.replace(Entry::without_sample(Point {
                enabled,
                ..Point::clone(&entry.point)
            }));
        }
        Ok(())
    }
}

/// The entry of a point that may take something in.
fn enabled_entry(slot: &Slot, point: PointId) -> Result<Arc<Entry>, NotTaken> {
    let entry = slot.latest();
    if entry.point.enabled {
        Ok(entry)
    } else {
        Err(NotTaken::Disabled(point))
    }
}

impl LatestValues {
    /// Reads one point, judged now.
    ///
    /// # Errors
    ///
    /// [`UnknownPoint`] when the table has no such point.
    pub fn read(&self, point: PointId) -> Result<Reading, UnknownPoint> {
        let entry = self.0.slot(point)?.latest();
        // The clock comes after the sample, so that no sample is from the future.
        Ok(Reading::at(entry, self.0.clock.now().monotonic()))
    }

    /// Reads many points, in the order asked, and judges all of them at one moment after the last
    /// was read. A point that the table does not have is an answer of its own and spoils no other.
    #[must_use]
    pub fn read_many(
        &self,
        points: impl IntoIterator<Item = PointId>,
    ) -> Vec<Result<Reading, UnknownPoint>> {
        let entries: Vec<_> = points
            .into_iter()
            .map(|point| Ok(self.0.slot(point)?.latest()))
            .collect();
        // The clock comes after every sample, so that no sample is from the future.
        let now = self.0.clock.now().monotonic();
        entries
            .into_iter()
            .map(|entry| Ok(Reading::at(entry?, now)))
            .collect()
    }

    /// The id of every point in the table, enabled or not, in the order of the ids.
    pub fn points(&self) -> impl Iterator<Item = PointId> {
        self.0.slots.keys().copied()
    }
}

impl Table {
    fn slot(&self, point: PointId) -> Result<&Slot, UnknownPoint> {
        self.slots.get(&point).ok_or(UnknownPoint(point))
    }

    /// Waits for this writer's turn.
    fn writing(&self) -> MutexGuard<'_, u64> {
        // A writer that panicked swapped nothing in, so every entry is whole. At worst it used up a
        // sequence number.
        self.sequence.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Entry {
    fn without_sample(point: Point) -> Self {
        Self {
            point: Arc::new(point),
            down: None,
            last: None,
        }
    }
}

/// Whether a value can be in the declared range at all, and the range has two real ends.
fn has_usable_range(accepts: &Accepts) -> bool {
    match accepts {
        Accepts::Number { range, .. } => range.as_ref().is_none_or(|range| {
            range.start().is_finite() && range.end().is_finite() && !range.is_empty()
        }),
        Accepts::Multistate { range } => range.as_ref().is_none_or(|range| !range.is_empty()),
        Accepts::Boolean | Accepts::Text => true,
    }
}

/// One point as it stood at one moment.
///
/// It does not age: read the point again to learn how it stands later. Its value is only in
/// [`state`](Self::state), where the quality comes with it.
#[derive(Clone, Debug)]
pub struct Reading {
    entry: Arc<Entry>,
    /// How old the last sample was. `None` when there is none, or when its age is unknown.
    age: Option<Duration>,
}

impl Reading {
    fn at(entry: Arc<Entry>, now: MonotonicTime) -> Self {
        let age = entry
            .last
            .as_ref()
            .and_then(|sample| now.checked_duration_since(sample.arrival.received));
        Self { entry, age }
    }

    /// The point's record, with its unit and its kind.
    #[must_use]
    pub fn point(&self) -> &Point {
        &self.entry.point
    }

    /// How the point stood, with its value where there is one.
    #[must_use]
    pub fn state(&self) -> PointState<'_> {
        let Entry { point, down, last } = &*self.entry;
        if !point.enabled {
            return PointState::Disabled;
        }
        let last_value = last.as_ref().and_then(|sample| sample.value.as_ref().ok());
        if let Some(reason) = down {
            return PointState::Down {
                reason,
                last: last_value,
            };
        }
        let Some(sample) = last else {
            return PointState::NeverRead;
        };
        match self.age {
            Some(age) if age < point.stale_after => match &sample.value {
                Ok(value) => PointState::Ok { value, age },
                Err(cause) => PointState::Bad(cause),
            },
            // Too old, or of unknown age.
            _ => PointState::Stale { last: last_value },
        }
    }

    /// The quality alone, to record or to compare.
    #[must_use]
    pub fn quality(&self) -> Quality {
        match self.state() {
            PointState::Ok { .. } => Quality::Ok,
            PointState::Stale { .. } => Quality::Stale,
            PointState::Bad(_) => Quality::Bad,
            PointState::Down { .. } => Quality::Down,
            PointState::Disabled => Quality::Disabled,
            PointState::NeverRead => Quality::NeverRead,
        }
    }

    /// How old the last sample was, whatever its quality, for a person to see. `None` when there is
    /// no sample, or when its age is unknown.
    ///
    /// To hold a value to a limit of your own, use the age in [`PointState::Ok`], which is always
    /// known.
    #[must_use]
    pub const fn age(&self) -> Option<Duration> {
        self.age
    }

    /// How and when the last sample came in, whatever its quality. `None` when there is none.
    #[must_use]
    pub fn arrival(&self) -> Option<&Arrival> {
        self.entry.last.as_ref().map(|sample| &sample.arrival)
    }
}

/// How a point stood when it was read: its quality, the reason for it, and the value, in one.
///
/// Only [`Ok`](Self::Ok) holds a value to act on. The last value in [`Stale`](Self::Stale) and
/// [`Down`](Self::Down) is for a person to look at, beside the quality.
///
/// When several apply, the first of these counts: disabled, down, never read, stale, bad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointState<'a> {
    /// The value passed every check and is younger than the point's stale-after.
    ///
    /// The quality ends with the next sample that fails a check, when the value grows too old, or
    /// when the point is marked down or disabled.
    Ok {
        /// The value, in the point's unit.
        value: &'a Value,
        /// How old it was when it was read.
        age: Duration,
    },
    /// No sample came for the point's stale-after, or the age of the last one is unknown. Ends with
    /// the next sample.
    ///
    /// It needs no word from the driver, so it shows a driver that died too.
    Stale {
        /// The value of the last sample. `None` when that sample was bad.
        last: Option<&'a Value>,
    },
    /// The last sample failed a check. Its value is gone. Ends with the next sample that passes, or
    /// with stale when none comes.
    Bad(&'a BadCause),
    /// The driver said that the device does not answer. Ends with the next sample, and never by
    /// itself.
    Down {
        /// Why, in the driver's words. It may hold the device's words.
        reason: &'a FieldText,
        /// The value of the last sample. `None` when that sample was bad or there was none.
        last: Option<&'a Value>,
    },
    /// The point is not collected. Ends when it is enabled, as never read.
    Disabled,
    /// No sample has come since the node started or the point was enabled. Ends with the first
    /// sample, or with down.
    NeverRead,
}

/// The node's judgement of a point's value, without the value and the reason.
///
/// "Fault" is not one: it is what a device says of its point, in
/// [`DeviceFlags`](crate::sample::DeviceFlags), or what a fault rule answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quality {
    /// See [`PointState::Ok`].
    Ok,
    /// See [`PointState::Stale`].
    Stale,
    /// See [`PointState::Bad`].
    Bad,
    /// See [`PointState::Down`].
    Down,
    /// See [`PointState::Disabled`].
    Disabled,
    /// See [`PointState::NeverRead`].
    NeverRead,
}

/// The table has no point with this id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownPoint(
    /// The id that was asked for.
    pub PointId,
);

impl fmt::Display for UnknownPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the table has no point {}", self.0)
    }
}

impl Error for UnknownPoint {}

/// Why the intake did not take something in. Nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// The table has no point with this id.
    UnknownPoint(PointId),
    /// The point is disabled, so nothing may be collected for it.
    Disabled(PointId),
}

impl From<UnknownPoint> for NotTaken {
    fn from(UnknownPoint(point): UnknownPoint) -> Self {
        Self::UnknownPoint(point)
    }
}

impl fmt::Display for NotTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::UnknownPoint(point) => UnknownPoint(point).fmt(f),
            Self::Disabled(point) => write!(f, "the point {point} is disabled"),
        }
    }
}

impl Error for NotTaken {}

/// Why a point's record cannot be in the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidPoint {
    /// Another record has the same id.
    DuplicateId(PointId),
    /// The declared range is empty, or an end of it is infinite or not a number.
    UnusableRange(PointId),
    /// The stale-after time is zero, so that no value would ever be fresh.
    NeverUsable(PointId),
}

impl fmt::Display for InvalidPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(point) => write!(f, "two points have the id {point}"),
            Self::UnusableRange(point) => write!(
                f,
                "the declared range of the point {point} is empty or has an end that is not a \
                 finite number"
            ),
            Self::NeverUsable(point) => {
                write!(f, "the stale-after time of the point {point} is zero")
            }
        }
    }
}

impl Error for InvalidPoint {}

#[cfg(test)]
mod tests;
