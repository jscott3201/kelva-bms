//! The half of a driver that changes a device.

use std::error::Error;
use std::fmt;

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_base::id::{ClaimId, DeviceId, PointId};

use super::address::{DeviceIdentity, PointAddress};
use super::halves::{CallError, Pending};
use super::sample::{DeviceUnit, ProtocolError, ReadProblem, Value};
use super::updates::DownReason;

/// The half that changes a device. Command authority holds it and nothing else does.
///
/// There is one for each driver, it cannot be copied, and no other half leads to it. So whoever owns it
/// is the only one that can write:
///
/// ```compile_fail,E0599
/// use kelva_drivers::contract::WriteHalf;
///
/// fn copy(write: &Box<dyn WriteHalf>) -> Box<dyn WriteHalf> {
///     write.clone()
/// }
/// ```
///
/// # What a driver ensures
///
/// - **One request.** [`apply`](Self::apply) and [`release`](Self::release) send at most one request that
///   writes, and never one again that was not answered.
/// - **The right device.** No write of anybody, and no release of one, goes to a device while another one
///   answers in its place: what was approved for the one could move something else on the other. The
///   driver asks the device who it is together with what the slot holds, right before the request that
///   writes. If anything tells it of another device until that request goes out, it does not go out. A
///   device that is exchanged in the moment between its answer and that request gets it: no protocol that
///   the node speaks can prevent that.
/// - **The right slot.** A value that is not the order's is never written over and never released. Between
///   the read of the slot and the request that follows it, another system can write to the slot, and the
///   node does not learn of it. That is a matter of milliseconds on most networks, and BACnet offers no
///   way to write only if nothing has changed.
/// - **Whether it was sent.** An error says that nothing that writes went out. Everything else is a
///   [`Report`]: the request was handed to the link.
///
/// A device may know no levels, such as one whose registers hold one value each. Orders then have no
/// level, and the value that the point has is the one that counts.
pub trait WriteHalf: Send + Sync {
    /// Whether something may be written to `device` now.
    ///
    /// This is the one question that counts before every write and every release of one, whoever asked
    /// for it. The state in the [health](super::DeviceHealth::state) is for people to read. The right
    /// to write needs a point that is collected now and that the configured device answered for, with no
    /// more than the usual few misses since. So it is refused while none of its points is collected,
    /// however their collection ended, and then until a new answer. It is refused as soon as any call
    /// finds another device at the address, and until the configured one answers a regular read itself
    /// that began after that.
    ///
    /// It asks no device. **A yes is as old as the last regular read**, which can be a day, and the
    /// device may have been replaced since. [`apply`](Self::apply) and [`release`](Self::release)
    /// therefore look for themselves.
    ///
    /// # Errors
    ///
    /// [`WriteBlocked`]. Nothing may be sent then.
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked>;

    /// How often the driver has lost a device so far: it fell silent, another one answered in its place, or
    /// the driver's own link failed. The number only grows.
    ///
    /// What a slot held is not known any more once this has changed. The device may have started anew and
    /// cleared it, or it may have been out of reach while somebody else wrote to it.
    fn losses(&self) -> u64;

    /// Where a write of `point` goes. It asks no device.
    ///
    /// # Errors
    ///
    /// [`NotSent::NotCollected`] and [`NotSent::NotCommandable`].
    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent>;

    /// The value that the device would be given for `value`, which is in the device's own unit. It asks no
    /// device.
    ///
    /// A device may hold less precise numbers than the node, and gets the nearest one. An order holds the
    /// value as it is given here, so that what is read back can be compared with it.
    ///
    /// # Errors
    ///
    /// As for [`place_of`](Self::place_of), and [`NotSent::ValueNotHeld`] when the point can hold nothing
    /// like it.
    fn as_sent(&self, point: PointId, value: &Value) -> Result<Value, NotSent>;

    /// Writes one approved value, and reads back what came of it.
    ///
    /// The slot has to be empty or to hold one of the order's [`ours`](WriteOrder::ours). Dropping what is
    /// returned does not end the write: it goes on, and nobody learns what came of it.
    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>>;

    /// Ends one write, if the slot still holds one of the order's [`ours`](ReleaseOrder::ours), and reads
    /// back what came of it. Dropping what is returned does not end it, as for [`apply`](Self::apply).
    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>>;

    /// Reads who holds the point at `place` now, and that it is the configured device that answers. It
    /// changes nothing on any device, so any error but this is one of the read.
    fn inspect(
        &self,
        point: PointId,
        place: WritePlace,
    ) -> Pending<'static, Result<Levels, NotSent>>;
}

/// Where a point is written: one place on one device, by the names that both have in the protocol.
///
/// Its text, such as `bacnet:1001/2:1/85`, stays the same for the same place. A record that outlives the
/// driver's settings holds it, and whoever reads the record compares it with the place that the point has
/// then: after a change of the settings the point may be somewhere else, and so may the device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WritePlace {
    /// The node's id of the device.
    pub device: DeviceId,
    /// The name that the device has to give itself.
    pub identity: DeviceIdentity,
    /// The place on the device.
    pub address: PointAddress,
}

impl fmt::Display for WritePlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let DeviceIdentity::Bacnet(instance) = self.identity;
        let PointAddress::Bacnet {
            object_type,
            instance: object,
            property,
            index,
        } = self.address;
        write!(f, "bacnet:{instance}/{object_type}:{object}/{property}")?;
        index.map_or(Ok(()), |index| write!(f, "[{index}]"))
    }
}

/// One approved write.
#[derive(Clone, Debug, PartialEq)]
pub struct WriteOrder {
    /// The claim that it carries out. It is stored before the order is given.
    pub claim: ClaimId,
    /// The point to write.
    pub point: PointId,
    /// Where it was when the claim was stored.
    pub place: WritePlace,
    /// The value, as [`as_sent`](WriteHalf::as_sent) gave it.
    pub value: Value,
    /// The unit that `value` is in. The device has to have the point in the same one, or nothing is
    /// written. `None` when there is nothing to compare: the value has no unit.
    pub unit: Option<DeviceUnit>,
    /// The device's level to write at, such as a BACnet priority. `None` for a device without.
    pub level: Option<u8>,
    /// What the slot may hold now because the node wrote it. Empty when the node has nothing there.
    pub ours: Vec<Value>,
    /// When it must be done. After that it is not sent any more.
    pub deadline: MonotonicTime,
}

/// The end of one write.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseOrder {
    /// The claim that ends. Its end is decided before the order is given.
    pub claim: ClaimId,
    /// The point that was written.
    pub point: PointId,
    /// Where it was when the claim was stored.
    pub place: WritePlace,
    /// The device's level that it was written at.
    pub level: Option<u8>,
    /// What the slot may hold because the node wrote it: what the device reported after the write, or what
    /// was sent when it did not report. Another value is not the node's and stays.
    pub ours: Vec<Value>,
}

/// What came of one request that writes, which went out or may have.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// What was read right before.
    pub before: Levels,
    /// What the device said to the request.
    pub answer: WriteAnswer,
    /// What was read after it, from the configured device. An error says why it is not known, and then
    /// nothing is known of what the request did.
    pub after: Result<Levels, CallError>,
}

/// What a device said to a request that writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteAnswer {
    /// It took it.
    Accepted,
    /// It refused.
    Refused(ProtocolError),
    /// It said nothing, or nothing that can be read. The request may have been carried out.
    Nothing,
}

/// What a point held, level by level, when one answer of the device came.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    /// The value of every level of the device that is in use, the strongest first. Empty for a device
    /// without levels. A level that holds something that cannot be read is in use too.
    pub in_use: Vec<(u8, Result<Value, ReadProblem>)>,
    /// The value that the point has.
    pub present: Result<Value, ReadProblem>,
    /// When it was read.
    pub read: Moment,
}

impl Levels {
    /// What is at `level`, or `None` when nothing is. For a device without levels it is the value that the
    /// point has.
    #[must_use]
    pub fn at(&self, level: Option<u8>) -> Option<&Result<Value, ReadProblem>> {
        match level {
            None => Some(&self.present),
            Some(level) => {
                let found = self.in_use.iter().find(|(one, _)| *one == level);
                found.map(|(_, value)| value)
            }
        }
    }

    /// The strongest level in use.
    #[must_use]
    pub fn in_control(&self) -> Option<u8> {
        self.in_use.first().map(|(level, _)| *level)
    }
}

/// Why nothing that writes was sent. Its text is the driver's own and quotes no device.
#[derive(Clone, Debug, PartialEq)]
pub enum NotSent {
    /// The driver does not offer it.
    NotOffered,
    /// The point is not collected now, so the driver does not know where it is.
    NotCollected(PointId),
    /// The point is at another place now than the order says.
    Moved,
    /// Nothing is written to the device now.
    Blocked(WriteBlocked),
    /// The point is not one that can be commanded, or not at this level.
    NotCommandable,
    /// The point cannot hold the value of the order.
    ValueNotHeld,
    /// It could not be read who the device is and what the slot holds.
    Unread(CallError),
    /// The device has the point in another unit than the order, or does not say in which.
    UnitDiffers,
    /// The slot holds a value that is not one of the order's. This was read.
    SlotTaken(Levels),
    /// There is nothing to release: the slot is empty. This was read.
    SlotEmpty(Levels),
    /// The deadline of the order was over.
    TooLate,
    /// The node's own link took nothing. This was read before.
    LinkFailed(Levels),
}

impl NotSent {
    /// What was read before it was decided to send nothing, where that was the reason.
    #[must_use]
    pub const fn levels(&self) -> Option<&Levels> {
        match self {
            Self::SlotTaken(levels) | Self::SlotEmpty(levels) | Self::LinkFailed(levels) => {
                Some(levels)
            }
            _ => None,
        }
    }
}

impl fmt::Display for NotSent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOffered => f.write_str("this driver writes nothing"),
            Self::NotCollected(point) => write!(f, "the point {point} is not collected"),
            Self::Moved => f.write_str("the point is at another place now"),
            Self::Blocked(blocked) => blocked.fmt(f),
            Self::NotCommandable => f.write_str("the point cannot be commanded"),
            Self::ValueNotHeld => f.write_str("the point cannot hold the value"),
            Self::Unread(error) => write!(f, "the slot could not be read: {error}"),
            Self::UnitDiffers => f.write_str("the device has the point in another unit"),
            Self::SlotTaken(_) => f.write_str("the slot holds the value of another system"),
            Self::SlotEmpty(_) => f.write_str("the slot is empty"),
            Self::TooLate => f.write_str("the time for it was over"),
            Self::LinkFailed(_) => f.write_str("the network link did not take it"),
        }
    }
}

impl Error for NotSent {}

/// Why nothing may be written to a device now. Its text is the driver's own and quotes no device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WriteBlocked {
    /// The network has no such device.
    UnknownDevice(DeviceId),
    /// Another device answered at the device's address, and the one configured has not answered since.
    Replaced,
    /// The driver has no link now: it starts, waits to start again, or was stopped.
    NotRunning,
    /// The device is lost for this reason. Who answers at its address when it is back is not known.
    DeviceLost(DownReason),
    /// The device has not answered for any of the points that are collected now, since their collection
    /// began or the driver's task last started. So it is not known which one is at its address. It is
    /// the same when none is collected.
    NotConfirmed,
}

impl fmt::Display for WriteBlocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownDevice(device) => write!(f, "the network has no device {device}"),
            Self::Replaced => f.write_str("another device was found at the device's address"),
            Self::NotRunning => f.write_str("the driver is not running"),
            Self::DeviceLost(reason) => write!(f, "the device is lost: {reason}"),
            Self::NotConfirmed => {
                f.write_str("the device has not answered for a point that is collected now")
            }
        }
    }
}

impl Error for WriteBlocked {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

    use std::time::UNIX_EPOCH;

    use kelva_base::clock::SimulatedClock;

    use super::*;

    #[test]
    fn the_text_of_a_place_names_the_device_by_its_own_name_and_the_place_on_it() {
        let place = |index| WritePlace {
            device: DeviceId::mint(UNIX_EPOCH, [1; 10]).unwrap(),
            identity: DeviceIdentity::Bacnet(1001),
            address: PointAddress::Bacnet {
                object_type: 2,
                instance: 1,
                property: 85,
                index,
            },
        };
        assert_eq!(place(None).to_string(), "bacnet:1001/2:1/85");
        assert_eq!(place(Some(3)).to_string(), "bacnet:1001/2:1/85[3]");
    }

    #[test]
    fn a_level_that_cannot_be_read_is_in_use_and_a_point_without_levels_has_one_value() {
        let levels = Levels {
            in_use: vec![
                (3, Err(ReadProblem::Undecodable)),
                (8, Ok(Value::Number(21.0))),
            ],
            present: Ok(Value::Number(5.0)),
            read: SimulatedClock::starting_at(UNIX_EPOCH).clock().now(),
        };
        assert_eq!(levels.in_control(), Some(3));
        assert_eq!(levels.at(Some(3)), Some(&Err(ReadProblem::Undecodable)));
        assert_eq!(levels.at(Some(8)), Some(&Ok(Value::Number(21.0))));
        assert_eq!(levels.at(Some(9)), None);
        assert_eq!(levels.at(None), Some(&Ok(Value::Number(5.0))));
    }
}
