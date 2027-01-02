//! Points that no device has: one service of the node publishes each of them, and nobody else writes it.
//!
//! Such a point is in the same table as a field point, and a reader reads it in the same way. What differs is who may
//! write it. Each run of the service gets a [`PublisherHandle`], with the [`Pass`] of that run, and
//!
//! - **nothing else writes its points:** the driver's side of the table [refuses](super::NotTaken::Published) them;
//! - **a run that is over writes nothing more,** whatever it still does. The table looks at the pass in the turn in which
//!   it writes, so nothing of an old run comes after the handle of the next one was made;
//! - **there is one handle at a time.** The next one is refused for as long as the pass of the last is good. So whoever
//!   supervises the service closes the pass of a run before it starts another.
//!
//! The handle says ok, or bad with a reason. The rest is the table's. When the service ends, crashes, hangs or is given
//! up, its last finding stays until the age that it declared has passed **since it was found**, and the point is stale
//! from then on. After a start of the node the point is never read until its service publishes.
//!
//! ```
//! use std::time::{Duration, UNIX_EPOCH};
//!
//! use kelva_base::clock::Clock;
//! use kelva_base::id::PointId;
//! use kelva_base::supervision::Fence;
//! use kelva_points::point::{Accepts, Kind, Point};
//! use kelva_points::sample::Value;
//! use kelva_points::table::publishing::{Declared, PublishedPoint, Publisher, Taken};
//! use kelva_points::table::{Intake, Quality};
//! use kelva_points::text::FieldText;
//!
//! const DEVICE_HEALTH: Publisher = Publisher::new("device_health");
//!
//! let id = PointId::mint(UNIX_EPOCH, [7; 10])?;
//! let answers = PublishedPoint {
//!     publisher: DEVICE_HEALTH,
//!     point: Point {
//!         id,
//!         name: FieldText::new("Roof unit answers"),
//!         accepts: Accepts::Boolean,
//!         stale_after: Duration::from_secs(60),
//!         enabled: true,
//!     },
//! };
//! let clock = Clock::system();
//! let intake = Intake::with_published([], [answers], clock.clone(), 1)?;
//!
//! // The supervisor keeps the fence of the run, and closes it when the run has ended or is given up.
//! let run = Fence::default();
//! let declared = Declared { point: id, kind: Kind::Boolean, unit: None };
//! let handle = intake.publisher_handle(DEVICE_HEALTH, [declared], run.pass())?;
//! let taken = handle.publish(id, Ok(Value::Boolean(true)), clock.now())?;
//! assert_eq!(taken, Taken::Good);
//! assert_eq!(intake.latest_values().read(id)?.quality(), Quality::Ok);
//!
//! run.close();
//! assert!(handle.publish(id, Ok(Value::Boolean(true)), clock.now()).is_err());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! A handle leads to no equipment. It has no command:
//!
//! ```compile_fail,E0599
//! use kelva_points::command::WriteRequest;
//! use kelva_points::table::publishing::PublisherHandle;
//!
//! fn command(handle: &PublisherHandle, request: WriteRequest) {
//!     let _ = handle.write(request);
//! }
//! ```

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::clock::Moment;
use kelva_base::id::PointId;

use super::locks::Pass;
use super::{Intake, NotTaken, Table, UnknownPoint, WrongTime};
use crate::point::{Kind, Point, PointUnit};
use crate::sample::{Arrival, BadCause, Value, Via};
use crate::text::FieldText;

/// The shortest age that a service may declare for a point.
pub const SHORTEST_AGE: Duration = Duration::from_secs(3);

/// The longest age that a service may declare for a point. For so long a point can look healthy after its service stopped.
pub const LONGEST_AGE: Duration = Duration::from_secs(15 * 60);

/// The name that the code gives a service of the node that publishes points, such as `device_health`.
///
/// It is the code's and never comes from outside. Two services with one name are one publisher, of which only one has a
/// handle at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Publisher(&'static str);

impl Publisher {
    /// The publisher of this name.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }
}

impl fmt::Display for Publisher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A point that no device has, and the one service that writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct PublishedPoint {
    /// Who writes it. It stays the same for as long as the table is there.
    pub publisher: Publisher,
    /// Its record. Its `stale_after` is the age that the service declares for the point, from [`SHORTEST_AGE`] to
    /// [`LONGEST_AGE`].
    pub point: Point,
}

/// What a service gives for one of its points, as it says when it asks for a handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    /// The point.
    pub point: PointId,
    /// The kind of every value that it gives.
    pub kind: Kind,
    /// The unit of every number that it gives, and `None` for what has none. It is compared with the point's here, once:
    /// a value carries no unit.
    pub unit: Option<PointUnit>,
}

/// The one way in which the points of a publisher are written, for one run of its service.
///
/// It is good until the pass of the run is closed, and cannot be cloned. Dropping it does not make room for another: that
/// is for whoever closes the pass.
///
/// **Publish each point at least every third of its declared age,** also when nothing has changed. Otherwise one finding
/// that comes late makes the point stale.
#[derive(Debug)]
pub struct PublisherHandle {
    table: Arc<Table>,
    points: BTreeSet<PointId>,
    pass: Pass,
}

impl Intake {
    /// Makes the handle with which one run of the service `publisher` writes `points`, for as long as `pass` is good.
    ///
    /// It makes one for no point at all too. Such a handle has nothing to write, and still takes the place of the publisher
    /// until its pass is closed.
    ///
    /// # Errors
    ///
    /// [`NoHandle`] when one of the points is not this publisher's to write or is declared otherwise than it is, when
    /// the pass is over, and while the pass of this publisher's last handle is good. That handle stays as it is then.
    pub fn publisher_handle(
        &self,
        publisher: Publisher,
        points: impl IntoIterator<Item = Declared>,
        pass: Pass,
    ) -> Result<PublisherHandle, NoHandle> {
        let mut own = BTreeSet::new();
        for Declared { point, kind, unit } in points {
            let slot = self.0.slot(point)?;
            match slot.publisher {
                None => return Err(NoHandle::NotPublished(point)),
                Some(other) if other != publisher => {
                    return Err(NoHandle::OfAnother(point, other));
                }
                Some(_) => {}
            }
            // Neither changes while the table is there.
            let entry = slot.latest();
            if entry.point.kind() != kind {
                return Err(NoHandle::OtherKind(point));
            }
            if entry.point.unit() != unit {
                return Err(NoHandle::OtherUnit(point));
            }
            own.insert(point);
        }
        self.0.turns.admit(publisher, &pass)?;
        Ok(PublisherHandle {
            table: Arc::clone(&self.0),
            points: own,
            pass,
        })
    }
}

impl PublisherHandle {
    /// Publishes what the service found of `point` at `found`: a value, in the unit that it declared, or why there is no
    /// good one. It takes the place of the finding before it.
    ///
    /// `found` is when the service found it, and not when it says so: the point ages from there. **Give an old finding
    /// with its old time.** With the time of now it would hide that the source of the service hangs.
    ///
    /// A value that the point does not take makes it bad at once, as [`Taken::Bad`] says. So does a reason.
    ///
    /// # Errors
    ///
    /// [`PublishRefused`] when the run is over, when the point is not one of this handle's or is disabled, and when
    /// `found` is after now or before what is known of the point. Nothing changes then, and no sequence number is used.
    pub fn publish(
        &self,
        point: PointId,
        value: Result<Value, FieldText>,
        found: Moment,
    ) -> Result<Taken, PublishRefused> {
        // The pass is looked at in this turn, and the turn goes on until the new entry is there.
        let turn = self.table.turns.wait_with(&self.pass);
        let mut turn = turn.ok_or(PublishRefused::PassIsOver)?;
        let own = self.points.get(&point);
        let slot = own.and_then(|own| self.table.slots.get(own));
        let slot = slot.ok_or(PublishRefused::NotItsOwn(point))?;
        let entry = slot.latest();
        if !entry.point.enabled {
            return Err(PublishRefused::Disabled(point));
        }
        let received = found.monotonic();
        let in_time = self.table.in_time(entry.as_of, received);
        in_time.map_err(|wrong| match wrong {
            WrongTime::AfterNow => PublishRefused::AfterNow(point),
            WrongTime::Outdated => PublishRefused::Outdated(point),
        })?;
        // The service names the unit with the point, so nobody has stated it.
        let value = entry.judged(value.map_err(BadCause::PublisherSaysBad), false);
        let taken = match &value {
            Ok(_) => Taken::Good,
            Err(refused) => Taken::Bad(refused.cause.clone()),
        };
        let arrival = Arrival {
            stamp: self.table.stamp(&mut turn, found),
            received,
            via: Via::Published,
            flags: None,
        };
        slot.replace(&turn, entry.with_sample(value, arrival));
        Ok(taken)
    }
}

/// What a finding made of its point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The point has the value, and is ok until it has the declared age.
    Good,
    /// The point is bad with this cause, and the last good value stands beside it. It is the service's own reason as
    /// [`BadCause::PublisherSaysBad`], or what is wrong with the value that it gave.
    Bad(BadCause),
}

/// Why there is no handle for a run of a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoHandle {
    /// The table has no point with this id.
    UnknownPoint(PointId),
    /// A device has the point, and only the driver's side writes it.
    NotPublished(PointId),
    /// This other publisher writes the point.
    OfAnother(PointId, Publisher),
    /// The point takes values of another kind than the one declared.
    OtherKind(PointId),
    /// The point is in another unit than the one declared, or one of the two has none. A reading and a difference are not
    /// in one unit.
    OtherUnit(PointId),
    /// The pass is over, and so is the run that asks.
    PassIsOver,
    /// The pass of the last handle of this publisher is still good. Close it first. It can be the pass that was given, as a
    /// run has one handle.
    StillPublishing(Publisher),
}

impl From<UnknownPoint> for NoHandle {
    fn from(UnknownPoint(point): UnknownPoint) -> Self {
        Self::UnknownPoint(point)
    }
}

impl fmt::Display for NoHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::UnknownPoint(point) => UnknownPoint(point).fmt(f),
            Self::NotPublished(point) => write!(f, "the point {point} is one of a device"),
            Self::OfAnother(point, other) => write!(f, "{other} publishes the point {point}"),
            Self::OtherKind(point) => {
                write!(f, "the point {point} takes values of another kind")
            }
            Self::OtherUnit(point) => write!(f, "the point {point} is in another unit"),
            Self::PassIsOver => f.write_str("the run that asks to publish is over"),
            Self::StillPublishing(publisher) => {
                write!(f, "the last run of {publisher} may still publish")
            }
        }
    }
}

impl Error for NoHandle {}

/// Why the table did not take what a service published. Nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishRefused {
    /// The run that the handle is of has ended or was given up. Nothing that it publishes is taken any more, so it has
    /// no reason to go on.
    PassIsOver,
    /// The handle was not made for this point.
    NotItsOwn(PointId),
    /// The point is disabled, and holds no value.
    Disabled(PointId),
    /// The time given is before that of the last finding, or before the point was enabled or the table was made.
    Outdated(PointId),
    /// The time given is after the table's own reading of the clock.
    AfterNow(PointId),
}

impl fmt::Display for PublishRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::PassIsOver => f.write_str("the run that publishes is over"),
            Self::NotItsOwn(point) => write!(f, "the handle does not write the point {point}"),
            Self::Disabled(point) => NotTaken::Disabled(point).fmt(f),
            Self::Outdated(point) => NotTaken::Outdated(point).fmt(f),
            Self::AfterNow(point) => NotTaken::AfterNow(point).fmt(f),
        }
    }
}

impl Error for PublishRefused {}
