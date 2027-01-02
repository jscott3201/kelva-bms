//! The latest-value table: the last sample of every point, in memory.
//!
//! Three handles share one table. [`Intake`] is the way in for what drivers bring, for whoever runs them.
//! [`PublisherHandle`](publishing::PublisherHandle) is the way in for the points that no device has, for the one
//! service that writes them: [`publishing`] has all about those. [`LatestValues`] is the way out, for everyone else, and
//! nothing can be written through it.
//!
//! ```
//! use std::time::{Duration, UNIX_EPOCH};
//!
//! use kelva_base::clock::Clock;
//! use kelva_base::id::PointId;
//! use kelva_points::point::{Accepts, Point, PointUnit, Scale, Unit};
//! use kelva_points::sample::{Observation, Value, Via};
//! use kelva_points::table::{Intake, PointState, Quality};
//! use kelva_points::text::FieldText;
//!
//! let id = PointId::mint(UNIX_EPOCH, [7; 10])?;
//! let supply_air = Point {
//!     id,
//!     name: FieldText::new("Supply air temperature"),
//!     accepts: Accepts::Number {
//!         unit: Some(PointUnit {
//!             unit: Unit::DegreesCelsius,
//!             scale: Scale::Absolute,
//!         }),
//!         unit_is_stated: false,
//!         range: Some(-40.0..=80.0),
//!     },
//!     stale_after: Duration::from_secs(15),
//!     enabled: true,
//! };
//!
//! let clock = Clock::system();
//! let intake = Intake::new([supply_air], clock.clone(), 1)?;
//! let latest = intake.latest_values();
//! assert_eq!(latest.read(id)?.quality(), Quality::NeverRead);
//!
//! intake.take(id, Observation {
//!     value: Ok(Value::Number(13.0)),
//!     unit_stated: false,
//!     flags: None,
//!     via: Via::FirstRead,
//!     arrived: clock.now(),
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
//! - **What a reader does with a sample holds up no writer.** The two meet only in the lock of one
//!   point, which a reader holds while it copies one pointer. It has let go before it reads the
//!   clock, judges the sample and returns, and a [`Reading`] holds no lock. However long a caller
//!   keeps one, or if it stops for good, the next write goes on.
//! - **A slow writer holds up no reader.** A writer checks, stamps and builds the entry before it
//!   takes the lock of the point, and swaps one pointer under it.
//! - **Writers take turns** under a lock of their own, which no reader takes. So sequence numbers
//!   rise in the order in which entries appear. Nothing waits for a device or runs a caller's code
//!   under that lock.
//!
//! A read is a search for the id, a pointer copied under a free lock and a reading of the clock; it
//! allocates nothing. A read of many points reads the clock once. A write allocates one entry.
//!
//! A writer can still wait for the lock of a point. Other readers of that point may go first, and the
//! operating system may put a thread aside during its copy. Every other writer waits as long, because
//! this one has the turn. With readers that did nothing but read one point, the longest wait measured
//! was 8 ms in a Linux virtual machine and 0.15 ms on macOS.
//!
//! # Time
//!
//! A value ages from the [`Moment`] at which its answer arrived, and not from when it was taken in.
//! One that waited in a queue for an hour is an hour old, and may be stale from the start.
//!
//! What is known of a point never goes back in time. An observation from before the sample, the
//! down mark or the enabling that is there is refused. A down mark from before the newest word of the
//! device is refused: an answer that was handed over for the point, taken in or not, or another mark.
//! Nothing from before the table was made is taken in. So the receive time of a point, and the time of
//! its down mark, never go back for a reader either.
//!
//! The enabling bounds the value and not the down mark. A value read before the enabling is not one
//! read since, but a loss found before it is still the newest that is known of the device.
//!
//! # A point that is disabled and enabled again
//!
//! A disabled point holds no sample, and one that is enabled again has no value until an answer comes
//! that arrived since. What it keeps is its down mark. A driver tells the loss of a device once, and
//! not again when a point of it is enabled, so the table keeps the newest down mark of a point while
//! it is disabled, and takes a new one then too, and after the enabling one that was found before it.
//! A point that is enabled while its device is lost or replaced is down, with the driver's reason and
//! time, and not never read, in whatever order the loss, the enabling and the mark came.
//!
//! An answer of the device ends a down mark that is not from after it, whether the table takes the
//! answer in or not. One that comes for a disabled point is refused, and so is one that arrived before
//! the enabling, and either ends the mark all the same, and has a mark from before it refused
//! afterwards: the device answered. The one exception is an answer dated after now. That time is a
//! mistake of the caller and says nothing of the device, so the answer is refused and changes nothing,
//! on a disabled point too. No mark outlives any other answer that the table was given.
//!
//! # One table for one start of the node
//!
//! The sequence numbers begin at 1 in every table, so a second table in one start of the node would
//! give a second sample the same start and sequence number. The set of points, their ranges
//! and their stale-after times are fixed when the table is made. Changing them while the node runs
//! comes with v0.3, as methods of the [`Intake`].
//!
//! # What the table does not promise
//!
//! - Points are read one after another, so [`LatestValues::read_many`] is not one instant of the
//!   building. Each value carries its own age instead.
//! - For the same reason the highest sequence number in what it returns is not a place to resume from:
//!   a point read early in it may have had a sample with a lower number since.
//! - A [`Reading`] never changes. Whoever is about to command equipment reads again.

pub(crate) mod footprint;
mod locks;
pub mod publishing;
mod turn;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::{Clock, Moment, MonotonicTime};
use kelva_base::id::PointId;

use crate::point::{Accepts, Point};
use crate::sample::{Arrival, BadCause, Observation, ReceiveStamp, Value};
use crate::text::FieldText;

use self::publishing::{LONGEST_AGE, PublishedPoint, Publisher, SHORTEST_AGE};
use self::turn::{Turn, Turns};

/// The table itself, and the one way into it for what devices say. Every value of every field point goes
/// through here, whatever its source. It takes nothing for a published point.
///
/// Give it to what collects values and to nothing else. A service that uses values gets a
/// [`LatestValues`], and one that publishes some a [handle of its own](Self::publisher_handle). Clones
/// share one table.
#[derive(Clone, Debug)]
pub struct Intake(Arc<Table>);

/// The latest sample of every point, for any reader on any thread. Clones share one table.
#[derive(Clone, Debug)]
pub struct LatestValues(Arc<Table>);

#[derive(Debug)]
struct Table {
    clock: Clock,
    start: u64,
    turns: Turns,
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
struct Slot {
    latest: Mutex<Arc<Entry>>,
    /// Who writes the point. `None` for one that a device has. It does not change.
    publisher: Option<Publisher>,
}

impl Slot {
    fn new(entry: Entry, publisher: Option<Publisher>) -> Self {
        Self {
            latest: Mutex::new(Arc::new(entry)),
            publisher,
        }
    }

    fn latest(&self) -> Arc<Entry> {
        Arc::clone(&self.lock())
    }

    /// Puts `entry` in the place of the one before it. A writer shows that it has its turn, and has it until this is done.
    fn replace(&self, _: &Turn, entry: Entry) {
        let entry = Arc::new(entry);
        let before = mem::replace(&mut *self.lock(), entry);
        // The lock is free again before the old entry is.
        drop(before);
    }

    fn lock(&self) -> MutexGuard<'_, Arc<Entry>> {
        // Nothing under the lock can panic, and a pointer is always whole.
        self.latest.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// All that the table knows of one point. It is replaced whole and never changed.
///
/// A published point has no device and is never marked down. Its newest word is the last finding of its service.
///
/// `heard` is never after `as_of`. A down mark is the newest word of the device, so its time is
/// `heard`, and `last` is never after `heard`. An entry never follows one with a later `heard` or
/// `as_of`. A disabled point has no `last`.
#[derive(Debug)]
struct Entry {
    point: Arc<Point>,
    /// The bound of a sample: the later of `heard` and the enabling. No value from before it is taken
    /// in.
    as_of: MonotonicTime,
    /// The bound of a down mark: when the newest word of the device was found, an answer handed over
    /// for the point, taken in or not, or a down mark. The making of the table counts as one, and the
    /// enabling does not. No down mark from before it is taken in.
    heard: MonotonicTime,
    /// What the driver said last, when that was that the device does not answer and no answer came
    /// since. It is kept while the point is disabled, and shows once the point is enabled again.
    down: Option<DownMark>,
    /// The last sample taken in since the point was enabled.
    last: Option<Sample>,
}

#[derive(Clone, Debug)]
struct DownMark {
    reason: FieldText,
    at: Moment,
}

#[derive(Clone, Debug)]
struct Sample {
    value: Result<Passed, Refused>,
    arrival: Arrival,
}

/// A value that passed every check. What the node says of its unit stays with it for as long as it does.
#[derive(Clone, Debug)]
struct Passed {
    value: Value,
    /// As in [`Observation::unit_stated`].
    unit_stated: bool,
}

/// What a sample leaves behind when its value is refused.
#[derive(Clone, Debug)]
struct Refused {
    cause: BadCause,
    /// The last value that passed before it and when that arrived, if any did since the point was
    /// enabled.
    last_good: Option<(Passed, MonotonicTime)>,
}

impl Intake {
    /// The same as [`with_published`](Self::with_published), for a node in which no service publishes a point.
    ///
    /// # Errors
    ///
    /// [`InvalidPoint`] for the first record that the table refuses.
    pub fn new(
        points: impl IntoIterator<Item = Point>,
        clock: Clock,
        start: u64,
    ) -> Result<Self, InvalidPoint> {
        Self::with_published(points, [], clock, start)
    }

    /// Makes the table for the field points `points` and for those that services publish. An enabled point
    /// starts as never read and a disabled one as disabled; nothing is carried over from an earlier run.
    ///
    /// Make one table for one start of the node. `start` is the number of that start, which the node store
    /// [gives](kelva_base::store::start::raise), and goes into every [`ReceiveStamp`]. It must be a new number
    /// at every start, because the sequence numbers begin again.
    ///
    /// `clock` is the clock that every [`Moment`] given to this intake is read from.
    ///
    /// # Errors
    ///
    /// [`InvalidPoint`] for the first record that the table refuses.
    pub fn with_published(
        points: impl IntoIterator<Item = Point>,
        published: impl IntoIterator<Item = PublishedPoint>,
        clock: Clock,
        start: u64,
    ) -> Result<Self, InvalidPoint> {
        let enabled_at = clock.now().monotonic();
        let mut slots = BTreeMap::new();
        let field = points.into_iter().map(|point| (point, None));
        let published = published.into_iter();
        let published = published.map(|it| (it.point, Some(it.publisher)));
        for (point, publisher) in field.chain(published) {
            let id = point.id;
            if point.stale_after.is_zero() {
                return Err(InvalidPoint::NeverUsable(id));
            }
            if !has_usable_range(&point.accepts) {
                return Err(InvalidPoint::UnusableRange(id));
            }
            if point.unit_is_stated() && point.unit().is_none() {
                return Err(InvalidPoint::NoUnitToState(id));
            }
            let ages = SHORTEST_AGE..=LONGEST_AGE;
            if publisher.is_some() && !ages.contains(&point.stale_after) {
                return Err(InvalidPoint::AgeOutOfBounds(id));
            }
            let slot = Slot::new(Entry::without_sample(point, enabled_at), publisher);
            if slots.insert(id, slot).is_some() {
                return Err(InvalidPoint::DuplicateId(id));
            }
        }
        Ok(Self(Arc::new(Table {
            clock,
            start,
            turns: Turns::default(),
            slots,
        })))
    }

    /// The reading side of this table.
    #[must_use]
    pub fn latest_values(&self) -> LatestValues {
        LatestValues(Arc::clone(&self.0))
    }

    /// Takes in one observation: checks it against the point's record, gives it a sequence number,
    /// and puts it in the place of the sample before it. The point is no longer down.
    ///
    /// A value that fails a check is dropped and makes the point [`Quality::Bad`]. That is not an
    /// error here: the driver did its part.
    ///
    /// # Errors
    ///
    /// [`NotTaken`] when the table has no such point, when a service publishes it, when it is disabled, when something
    /// newer is known of it, or when the observation is from after now. Its value is not taken in
    /// then, and no sequence number is used. Only one thing changes, and only when the point is
    /// disabled or the observation is outdated: the device answered, so a down mark that is not from
    /// after the observation ends, and a down mark from before it is refused afterwards. An observation
    /// from after now changes nothing, also when it is refused because the point is disabled.
    pub fn take(&self, point: PointId, observation: Observation) -> Result<(), NotTaken> {
        let slot = self.0.field_slot(point)?;
        let mut turn = self.0.writing();
        let entry = slot.latest();
        let received = observation.arrived.monotonic();
        let in_time = self.0.in_time(entry.as_of, received);
        let refused = if entry.point.enabled {
            in_time.err().map(|wrong| wrong.not_taken(point))
        } else {
            Some(NotTaken::Disabled(point))
        };
        if let Some(refused) = refused {
            // A time that has not come yet is a mistake of the caller, and says nothing of the device.
            if in_time != Err(WrongTime::AfterNow)
                && let Some(answered) = entry.answered(received)
            {
                slot.replace(&turn, answered);
            }
            return Err(refused);
        }
        let value = observation.value.map_err(BadCause::Unreadable);
        let value = entry.judged(value, observation.unit_stated);
        let arrival = Arrival {
            stamp: self.0.stamp(&mut turn, observation.arrived),
            received,
            via: observation.via,
            flags: observation.flags,
        };
        slot.replace(&turn, entry.with_sample(value, arrival));
        Ok(())
    }

    /// Marks a point down because its device does not answer. `at` is when the driver found that, and
    /// `reason` is the driver's, and may hold the device's words.
    ///
    /// The last good value stays beside it, marked. The next observation that is not from before it
    /// ends it, whether that is taken in or not, unless the observation is dated after now. Another
    /// mark replaces this one, with its reason and its time.
    /// To say more about the same silence, give the same time again.
    ///
    /// A disabled point takes the mark too, and keeps it. It reads disabled all the same, and down
    /// once it is enabled, unless the device has answered since. A mark that was found before the
    /// point was enabled, and comes after, is taken like any other.
    ///
    /// # Errors
    ///
    /// [`NotTaken`] when the table has no such point, when a service publishes it, when the device was
    /// heard from after `at`, by an answer or another mark, or when `at` is after now. Nothing changes
    /// then.
    pub fn mark_down(&self, point: PointId, reason: FieldText, at: Moment) -> Result<(), NotTaken> {
        let slot = self.0.field_slot(point)?;
        let turn = self.0.writing();
        let entry = slot.latest();
        let found = at.monotonic();
        let in_time = self.0.in_time(entry.heard, found);
        in_time.map_err(|wrong| wrong.not_taken(point))?;
        let marked = Entry {
            point: Arc::clone(&entry.point),
            // A mark from before the enabling leaves the bound of a sample where it is.
            as_of: entry.as_of.max(found),
            heard: found,
            down: Some(DownMark { reason, at }),
            last: entry.last.clone(),
        };
        slot.replace(&turn, marked);
        Ok(())
    }

    /// Enables or disables a point. A point that changes loses its sample: an enabled one has no
    /// value until an answer comes that arrived since, however fresh the value was when it was
    /// disabled. It keeps its down mark, so that one enabled while its device is lost reads down, with
    /// the driver's reason and time, and not never read. A point that is as asked already stays as it
    /// is.
    ///
    /// # Errors
    ///
    /// [`UnknownPoint`] when the table has no such point.
    pub fn set_enabled(&self, point: PointId, enabled: bool) -> Result<(), UnknownPoint> {
        let slot = self.0.slot(point)?;
        let turn = self.0.writing();
        let entry = slot.latest();
        if entry.point.enabled != enabled {
            let point = Point {
                enabled,
                ..Point::clone(&entry.point)
            };
            let as_of = if enabled {
                // Everything taken in so far is from before this reading of the clock.
                self.0.clock.now().monotonic().max(entry.as_of)
            } else {
                entry.as_of
            };
            let changed = Entry {
                point: Arc::new(point),
                as_of,
                // Neither the enabling nor the disabling is news of the device.
                heard: entry.heard,
                down: entry.down.clone(),
                last: None,
            };
            slot.replace(&turn, changed);
        }
        Ok(())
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
        let now = self.0.clock.now().monotonic();
        Ok(Reading { entry, now })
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
            .map(|entry| Ok(Reading { entry: entry?, now }))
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

    /// The same for the driver's side, which writes no other than the points that a device has.
    fn field_slot(&self, point: PointId) -> Result<&Slot, NotTaken> {
        let slot = self.slot(point)?;
        match slot.publisher {
            None => Ok(slot),
            Some(_) => Err(NotTaken::Published(point)),
        }
    }

    /// Waits for the turn of a writer that is no run of a service.
    fn writing(&self) -> MutexGuard<'_, Turn> {
        self.turns.wait()
    }

    /// Whether something found at `at` may follow an entry whose bound for it is `bound`: the entry's
    /// `as_of` for a sample, its `heard` for a down mark. Only a writer whose turn it is calls this,
    /// with the entry that is there, and it keeps the turn until it has replaced it.
    fn in_time(&self, bound: MonotonicTime, at: MonotonicTime) -> Result<(), WrongTime> {
        if at > self.clock.now().monotonic() {
            return Err(WrongTime::AfterNow);
        }
        if at < bound {
            return Err(WrongTime::Outdated);
        }
        Ok(())
    }

    /// The node's mark on the sample that is taken in next, which was found at `at`.
    const fn stamp(&self, turn: &mut Turn, at: Moment) -> ReceiveStamp {
        ReceiveStamp {
            time: at.civil(),
            start: self.start,
            sequence: turn.next_number(),
        }
    }
}

/// What is wrong with the time that was given for something, beside what is known of its point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WrongTime {
    /// It is after the table's own reading of the clock.
    AfterNow,
    /// Something newer is known.
    Outdated,
}

impl WrongTime {
    const fn not_taken(self, point: PointId) -> NotTaken {
        match self {
            Self::AfterNow => NotTaken::AfterNow(point),
            Self::Outdated => NotTaken::Outdated(point),
        }
    }
}

impl Entry {
    /// A point of which nothing is known from before `as_of`.
    fn without_sample(point: Point, as_of: MonotonicTime) -> Self {
        Self {
            point: Arc::new(point),
            as_of,
            heard: as_of,
            down: None,
            last: None,
        }
    }

    /// What follows this entry when the device answered at `received`, by an answer that is not taken
    /// in: a down mark that is not from after the answer ends, and the answer counts as heard. `None`
    /// when that changes nothing.
    ///
    /// `received` is never after now: the caller keeps such a time out, since it says nothing of the
    /// device and would have everything after refused for its time.
    fn answered(&self, received: MonotonicTime) -> Option<Self> {
        let down = self
            .down
            .as_ref()
            .filter(|mark| mark.at.monotonic() > received);
        let heard = self.heard.max(received);
        // Only a disabled point can be given an answer from after its bound for a sample.
        let as_of = self.as_of.max(heard);
        let same = (down.is_some(), heard, as_of) == (self.down.is_some(), self.heard, self.as_of);
        if same {
            return None;
        }
        Some(Self {
            point: Arc::clone(&self.point),
            as_of,
            heard,
            down: down.cloned(),
            last: self.last.clone(),
        })
    }

    /// What the next sample of the point has for a value: `value` when it passes, and otherwise why it does not, with
    /// the last good value from before it. `unit_stated` is said of this value alone, so nothing is left of it when the value
    /// does not pass.
    fn judged(&self, value: Result<Value, BadCause>, unit_stated: bool) -> Result<Passed, Refused> {
        value
            .and_then(|value| self.point.check(value))
            .map(|value| Passed { value, unit_stated })
            .map_err(|cause| Refused {
                cause,
                last_good: self
                    .last_good()
                    .map(|(passed, received)| (passed.clone(), received)),
            })
    }

    /// What follows this entry when a sample is taken in.
    fn with_sample(&self, value: Result<Passed, Refused>, arrival: Arrival) -> Self {
        Self {
            point: Arc::clone(&self.point),
            as_of: arrival.received,
            heard: arrival.received,
            down: None,
            last: Some(Sample { value, arrival }),
        }
    }

    /// The last value that passed and when it arrived: that of the last sample, or the one kept from
    /// before it.
    fn last_good(&self) -> Option<(&Passed, MonotonicTime)> {
        let sample = self.last.as_ref()?;
        match &sample.value {
            Ok(passed) => Some((passed, sample.arrival.received)),
            Err(refused) => refused
                .last_good
                .as_ref()
                .map(|(passed, received)| (passed, *received)),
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
/// It never changes and it does not age. Whoever is about to command equipment reads the point again
/// and does not go by a reading that it kept. The value is only in [`state`](Self::state), where the
/// quality comes with it.
#[derive(Clone, Debug)]
pub struct Reading {
    entry: Arc<Entry>,
    /// When the entry was judged: a reading of the clock from after the entry was copied.
    now: MonotonicTime,
}

impl Reading {
    /// The point's record, with its unit and its kind.
    #[must_use]
    pub fn point(&self) -> &Point {
        &self.entry.point
    }

    /// How the point stood, with its value where there is one.
    #[must_use]
    pub fn state(&self) -> PointState<'_> {
        let Entry {
            point, down, last, ..
        } = &*self.entry;
        if !point.enabled {
            return PointState::Disabled;
        }
        if let Some(DownMark { reason, at }) = down {
            return PointState::Down {
                reason,
                at: *at,
                last: self.last_good(),
            };
        }
        let Some(sample) = last else {
            return PointState::NeverRead;
        };
        match self.sample_age() {
            Some(age) if age < point.stale_after => match &sample.value {
                Ok(Passed { value, .. }) => PointState::Ok { value, age },
                Err(Refused { cause, .. }) => PointState::Bad {
                    cause,
                    last: self.last_good(),
                },
            },
            // Too old, or of unknown age.
            _ => PointState::Stale {
                last: self.last_good(),
            },
        }
    }

    /// Whether the value in [`state`](Self::state), the ok one or the last good one, is a number whose unit the device did
    /// not say: a person [stated](Point::unit_is_stated) it. False when the device named the unit, and without a value.
    ///
    /// Show it wherever the value is shown. It is the node's own mark, and none of what the device says of its point.
    #[must_use]
    pub fn unit_stated_not_read(&self) -> bool {
        let last_good = self.entry.last_good();
        last_good.is_some_and(|(passed, _)| passed.unit_stated)
    }

    /// The quality alone, to record or to compare.
    #[must_use]
    pub fn quality(&self) -> Quality {
        match self.state() {
            PointState::Ok { .. } => Quality::Ok,
            PointState::Stale { .. } => Quality::Stale,
            PointState::Bad { .. } => Quality::Bad,
            PointState::Down { .. } => Quality::Down,
            PointState::Disabled => Quality::Disabled,
            PointState::NeverRead => Quality::NeverRead,
        }
    }

    /// How and when the last sample came, good or bad. `None` when there is none.
    ///
    /// Beside a [`LastValue`] it may be of a later sample than the value, one that was bad.
    #[must_use]
    pub fn arrival(&self) -> Option<&Arrival> {
        self.entry.last.as_ref().map(|sample| &sample.arrival)
    }

    /// How old the last sample was, good or bad. `None` when there is none, or when its age is
    /// unknown.
    ///
    /// It is not the age of a [`LastValue`], which has its own.
    #[must_use]
    pub fn sample_age(&self) -> Option<Duration> {
        self.age_of(self.arrival()?.received)
    }

    fn last_good(&self) -> Option<LastValue<'_>> {
        let (passed, received) = self.entry.last_good()?;
        Some(LastValue {
            value: &passed.value,
            age: self.age_of(received),
        })
    }

    /// `None` when `received` is after this reading. The age is then unknown, and never zero.
    fn age_of(&self, received: MonotonicTime) -> Option<Duration> {
        self.now.checked_duration_since(received)
    }
}

/// How a point stood when it was read: its quality, the reason for it, and the value, in one.
///
/// Only [`Ok`](Self::Ok) holds a value to act on. The others hold at most a [`LastValue`], for a
/// person to look at beside the quality.
///
/// When several apply, the first of these counts: disabled, down, never read, stale, bad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointState<'a> {
    /// The value of the last sample passed every check and is younger than the point's stale-after.
    ///
    /// Ends with the next sample that fails a check, when the value grows too old, or when the point
    /// is marked down or disabled.
    Ok {
        /// The value, in the point's unit.
        value: &'a Value,
        /// How old it was when it was read.
        age: Duration,
    },
    /// No sample came for the point's stale-after, or the age of the last one is unknown. Ends with
    /// the next sample that is younger than that.
    ///
    /// It needs no word from the driver, so it shows a driver that died too.
    Stale {
        /// The last good value. `None` when there was none.
        last: Option<LastValue<'a>>,
    },
    /// The last sample has no good value: the one that came failed a check and is gone, or the device gave
    /// none, or the service that publishes the point says that there is none. Ends with the next sample
    /// that passes, or with stale when none comes.
    Bad {
        /// Why there is no good value.
        cause: &'a BadCause,
        /// The last good value, from before the bad sample. `None` when there was none.
        last: Option<LastValue<'a>>,
    },
    /// The driver said that the device does not answer. Ends with the next answer that is not from
    /// before it, taken in or not, and never by itself. An answer dated after now ends nothing.
    ///
    /// A point that is disabled and enabled again keeps it, so its time can be from before the
    /// enabling.
    Down {
        /// Why, in the driver's words. It may hold the device's words.
        reason: &'a FieldText,
        /// When the driver found that the device does not answer.
        at: Moment,
        /// The last good value. `None` when there was none since the point was enabled.
        last: Option<LastValue<'a>>,
    },
    /// The point is not collected. Ends when it is enabled: as down when the last that the driver said
    /// of its device is that it does not answer, and as never read otherwise.
    Disabled,
    /// No sample has come since the node started or the point was enabled. Ends with the first
    /// sample, or with down.
    NeverRead,
}

/// The last value that passed every check, beside a quality that is not ok.
///
/// It is there to be shown, marked, and not to act on: nobody knows whether it is still true.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LastValue<'a> {
    /// The value, in the point's unit.
    pub value: &'a Value,
    /// How old this value was when it was read, whatever came after it. `None` when that is
    /// unknown.
    pub age: Option<Duration>,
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

/// Why the intake did not take something in from the driver's side.
///
/// Nothing changed, with one exception: an observation that is refused as [`Disabled`](Self::Disabled)
/// or [`Outdated`](Self::Outdated) still says that the device answered, unless it is dated after now.
/// It ends a down mark that is not from after it, and has one from before it refused afterwards. An
/// observation of a disabled point that is dated after now is refused as `Disabled`, and changes
/// nothing, as one refused as [`AfterNow`](Self::AfterNow) does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// The table has no point with this id.
    UnknownPoint(PointId),
    /// A service of the node publishes the point, and no device has it. Nothing changes, whatever was given.
    Published(PointId),
    /// The point is disabled, so no sample may be collected for it. A down mark is taken all the same,
    /// and never refused for this.
    Disabled(PointId),
    /// Something newer is known of the point. For a sample: a sample, a down mark, an answer that was
    /// not taken in, or that the point was enabled since. For a down mark: an answer of the device,
    /// taken in or not, or another mark; the enabling is not one. What waited too long is not wanted
    /// any more, and the driver goes on.
    Outdated(PointId),
    /// The time given is after the table's own reading of the clock. It is a mistake of the caller,
    /// such as a time from another clock.
    AfterNow(PointId),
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
            Self::Published(point) => {
                write!(f, "a service of the node publishes the point {point}")
            }
            Self::Disabled(point) => write!(f, "the point {point} is disabled"),
            Self::Outdated(point) => write!(f, "something newer is known of the point {point}"),
            Self::AfterNow(point) => {
                write!(f, "the time given for the point {point} has not come yet")
            }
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
    /// Its unit is [stated](Point::unit_is_stated), and it has none.
    NoUnitToState(PointId),
    /// The age declared for a published point is below [`SHORTEST_AGE`] or above [`LONGEST_AGE`].
    AgeOutOfBounds(PointId),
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
            Self::NoUnitToState(point) => {
                write!(
                    f,
                    "the unit of the point {point} is stated, and it has none"
                )
            }
            Self::AgeOutOfBounds(point) => write!(
                f,
                "the age that is declared for the published point {point} is not from {} to {} s",
                SHORTEST_AGE.as_secs(),
                LONGEST_AGE.as_secs(),
            ),
        }
    }
}

impl Error for InvalidPoint {}

#[cfg(test)]
mod tests;
