//! The half of a driver that changes a device.

use std::error::Error;
use std::fmt;
use std::time::Duration;

use kelva_base::clock::{Moment, MonotonicTime};
use kelva_base::id::{ClaimId, DeviceId, PointId};
use kelva_base::supervision::Calls;

use super::address::{DeviceIdentity, PointAddress, StationAddress};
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
///   [`Report`]: the request was handed to the link, and the report says whether the link took it.
/// - **The order.** Orders are carried out one after the other, in the order in which they were given. The
///   place in that order is taken at the call, also when nobody polls what it returns. Nothing else is asked
///   of the device from the first step of an order to its last. Every order that waits holds up the regular
///   reads, so whoever gives them waits for one before giving the next.
/// - **What was read back.** After a write, the read after the request that writes is handed on as an
///   ordinary [`Sample`](super::Sample) of every point that is collected at the place, with the device's
///   flags and unit, by way of [`Via::CheckRead`](super::Via::CheckRead) and with the time at which that
///   read began. When [`apply`](Self::apply) returns, the stream of each such point holds that sample or a
///   newer one, or its reader has taken it. Whether the reader has put it anywhere yet is
///   up to the reader: the driver waits for no reader, and a stream that nobody reads takes nothing. A
///   driver hands nothing on when that read did not confirm the device or brought no flags, to a point that
///   is down or not read since its collection began, or while anything newer is known of the device. No
///   down mark of the device that it tells afterwards is dated before a sample it handed on, also when
///   what the mark tells was found out before. Nothing of this changes the [`Report`]. A driver that
///   reads the flags in a request of its own adds that request to the write. A
///   [`release`](Self::release) reads back for its report alone, hands nothing on and sends no more than
///   it did without it, so lowering authority keeps its pace: the value it leaves comes to the points with
///   the next regular read.
///
/// A device may know no levels, such as one whose registers hold one value each. Orders then have no
/// level, and the value that the point has is the one that counts.
pub trait WriteHalf: Send + Sync {
    /// Whether something may be written to `device` now.
    ///
    /// This is the one question that counts before every write, whoever asked for it. The end of one has a
    /// question of its own, [`may_release`](Self::may_release). The state in the
    /// [health](super::DeviceHealth::state) is for people to read. The right
    /// to write needs a point that is collected now and that the configured device answered for, with no
    /// more than the usual few misses since. So it is refused while none of its points is collected,
    /// however their collection ended, and then until a new answer. It is refused as soon as any call
    /// finds another device at the address, and until the configured one answers a regular read itself
    /// that began after that.
    ///
    /// It asks no device. **A yes is as old as the last regular read**, which can be a day, and the
    /// device may have been replaced since. [`apply`](Self::apply) therefore looks for itself.
    ///
    /// # Errors
    ///
    /// [`WriteBlocked`]. Nothing may be sent then.
    fn may_write(&self, device: DeviceId) -> Result<(), WriteBlocked>;

    /// Whether a write at `place` may be released now, or looked at.
    ///
    /// **What was written can be ended for as long as the device is there**, whatever became of the point:
    /// it may be collected no more, or be somewhere else now. So this does not need an answer for a point
    /// that is collected, and it says yes also while the device is lost: [`release`](Self::release) and
    /// [`inspect`](Self::inspect) ask the device who it is before anything else, and end with
    /// [`NotSent::Unread`] when it does not answer. A device can count as lost although it is there, when
    /// it answers for none of the points that are collected.
    ///
    /// It says no when the driver does not run, and while another device is in the place of the configured
    /// one, until a regular read is answered by the right one. When no point is collected no such read comes,
    /// and [`release`](Self::release) finds out who is there.
    ///
    /// # Errors
    ///
    /// [`WriteBlocked`], but never [`WriteBlocked::DeviceLost`]. Nothing may be sent then.
    fn may_release(&self, place: &WritePlace) -> Result<(), WriteBlocked>;

    /// How often the driver has lost `device` so far: it fell silent, another one answered in its place, or
    /// the driver's own link or task failed, which is a loss of every device. The number only grows, and a
    /// loss of one device changes that of no other. It is 0, and stays so, for a device that the driver does
    /// not have.
    ///
    /// What a slot on the device held is not known any more once this has changed. The device may have
    /// started anew and cleared it, or it may have been out of reach while somebody else wrote to it.
    ///
    /// A stop of the driver is no loss: [`may_release`](Self::may_release) says no from then on.
    fn losses(&self, device: DeviceId) -> u64;

    /// How long a request that was given up without an answer may still be on its way and land on the device.
    ///
    /// It is an estimate, and has to be a generous one: a slot without the value says that the write has
    /// failed only when it was asked for after this time. No network promises a limit.
    fn in_flight(&self) -> Duration;

    /// Where the driver says of each call that it makes for [`apply`](Self::apply), [`release`](Self::release) and
    /// [`inspect`](Self::inspect) when it begins, and how long it may take. It is the same place each time.
    ///
    /// Whoever waits for one of the three [marks its heartbeat](kelva_base::supervision::Heartbeat::while_calling) by it.
    /// So a driver ends each call itself at the limit that it gives here. Its wait for the turn at the device is told as a
    /// call too, with the longest time that those before it may take. Nothing ends that one at its limit: an order that
    /// waits longer counts as one that never comes back, and the node ends itself for it. **What the driver does between
    /// two calls takes no time**: an order that hangs there counts as the same.
    ///
    /// It is for one order at a time, as command authority gives them. A driver that carries out orders for several devices
    /// or networks side by side needs a place for each of them, or the calls of one order hide that another one hangs.
    fn calls(&self) -> Calls;

    /// Where a write of `point` goes. It asks no device.
    ///
    /// # Errors
    ///
    /// [`NotSent::NotCollected`] and [`NotSent::NotCommandable`].
    fn place_of(&self, point: PointId) -> Result<WritePlace, NotSent>;

    /// The place whose [text](WritePlace) is `text`, on the device that has the name in it. It asks no
    /// device.
    ///
    /// # Errors
    ///
    /// [`NotSent::OtherDevice`] when the driver has no device of that name now, and
    /// [`NotSent::NotCommandable`] when the text names no place that can be commanded.
    fn place_named(&self, text: &str) -> Result<WritePlace, NotSent>;

    /// The address that `device` has in the driver's settings. It asks no device, and nothing that a frame
    /// says changes it.
    ///
    /// Every order for the device goes to this address and to no other, and the answer stays the same for as
    /// long as the driver lives.
    ///
    /// `None` when the network has no such device.
    fn address_of(&self, device: DeviceId) -> Option<StationAddress>;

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
    /// The slot has to be empty or to hold one of the order's [`ours`](WriteOrder::ours). It begins with the
    /// call. Dropping what is returned does not end it: it goes on, and nobody learns what came of it.
    fn apply(&self, order: WriteOrder) -> Pending<'static, Result<Report, NotSent>>;

    /// Ends one write, if the slot still holds one of the order's [`ours`](ReleaseOrder::ours), and reads
    /// back what came of it. It goes to the place in the order, wherever the point is now. It begins with the
    /// call, and dropping what is returned does not end it, as for [`apply`](Self::apply).
    fn release(&self, order: ReleaseOrder) -> Pending<'static, Result<Report, NotSent>>;

    /// Reads what every level holds at `place` now, and that it is the configured device that answers. It
    /// stands in line with the orders, and changes nothing on any device.
    fn inspect(&self, place: WritePlace) -> Pending<'static, Result<Levels, NotSent>>;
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

impl WritePlace {
    /// The name of the device and the place on it that `text` gives, if it is the text of a place.
    pub(crate) fn parts(text: &str) -> Option<(DeviceIdentity, PointAddress)> {
        let (instance, rest) = text.strip_prefix("bacnet:")?.split_once('/')?;
        let (object, property) = rest.split_once('/')?;
        let (object_type, object) = object.split_once(':')?;
        let (property, index) = match property.split_once('[') {
            Some((property, index)) => (property, Some(index.strip_suffix(']')?)),
            None => (property, None),
        };
        let address = PointAddress::Bacnet {
            object_type: object_type.parse().ok()?,
            instance: object.parse().ok()?,
            property: property.parse().ok()?,
            index: index.map(str::parse).transpose().ok()?,
        };
        Some((DeviceIdentity::Bacnet(instance.parse().ok()?), address))
    }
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
    /// written. `None` when the value has none: then the device has to say so too, or has to know no units
    /// for such a point at all. So a number is never written without a word of what it means.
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
    /// Where it was written. The point may be somewhere else now.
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
    /// Whether the link took the request. If not, it was asked to and did not say that it had: it failed, or
    /// the time for the call ran out or the driver was stopped before it said so. Nobody can tell then how
    /// far the request came.
    pub taken: bool,
    /// What the device said to the request.
    pub answer: WriteAnswer,
    /// What was read after it, from the configured device. An error says why it is not known, and then
    /// nothing is known of what the request did.
    ///
    /// When the [answer](Self::answer) is [`Nothing`](WriteAnswer::Nothing), this is not the last word
    /// either: the request may still be on its way, and land after the read.
    pub after: Result<Levels, CallError>,
}

/// What a device said to a request that writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteAnswer {
    /// It took it.
    Accepted,
    /// It refused.
    Refused(ProtocolError),
    /// It said nothing, or nothing that can be read, or the link ended before the driver took in what it said. The
    /// request may have been carried out.
    Nothing,
}

/// What a point held, level by level.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    /// The value of every level of the device that is in use, the strongest first. Empty for a device
    /// without levels. A level that holds something that cannot be read is in use too.
    pub in_use: Vec<(u8, Result<Value, ReadProblem>)>,
    /// The value that the point has.
    pub present: Result<Value, ReadProblem>,
    /// A moment right before the device was asked for its levels. They were so at some time after it. What
    /// somebody wrote later than this may be missing here.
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
    /// The point is at another place now than the order to write says.
    Moved,
    /// The driver has no device now that has the name in the place.
    OtherDevice,
    /// Nothing is written to the device now.
    Blocked(WriteBlocked),
    /// The point is not one that can be commanded, or not at this level.
    NotCommandable,
    /// The point cannot hold the value of the order.
    ValueNotHeld,
    /// It could not be read who the device is and what the slot holds.
    Unread(CallError),
    /// The device has the point in another unit than the order, or does not say in which, or the order has
    /// none for a number that has one.
    UnitDiffers,
    /// The slot holds a value that is not one of the order's. This was read.
    SlotTaken(Levels),
    /// There is nothing to release: the slot is empty. This was read.
    ///
    /// It proves nothing of a write that was not answered and may still land: for as long as
    /// [`in_flight`](WriteHalf::in_flight) after that write, the slot may be empty now and hold the value a
    /// moment later. Only a slot that was [read](Levels::read) after that time says that nothing is left.
    SlotEmpty(Levels),
    /// What was read was too old by the time at which the request would have gone out, and again when it was
    /// read once more. The slot may hold something else by now. The device answers, so it can be tried again.
    Outdated,
    /// There was no time left to send it. Either the deadline of the order has passed, or the request was
    /// held back, for its turn or by the pace of the network, for longer than the driver gives to one call.
    ///
    /// A release has no deadline, so for one it is always the second. That says nothing of the slot, and the
    /// release has to be tried again.
    TooLate,
    /// The node's own side failed before the request came to the link. This was read before.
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
            Self::OtherDevice => f.write_str("the driver has no device of that name now"),
            Self::Blocked(blocked) => blocked.fmt(f),
            Self::NotCommandable => f.write_str("the point cannot be commanded"),
            Self::ValueNotHeld => f.write_str("the point cannot hold the value"),
            Self::Unread(error) => write!(f, "the slot could not be read: {error}"),
            Self::UnitDiffers => f.write_str("the device has the point in another unit"),
            Self::SlotTaken(_) => f.write_str("the slot holds the value of another system"),
            Self::SlotEmpty(_) => f.write_str("the slot is empty"),
            Self::Outdated => f.write_str("what was read was too old to write by, twice"),
            Self::TooLate => f.write_str("there was no time left to send it"),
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
    /// The device is lost for this reason. Who answers at its address when it is back is not known. Only a
    /// write is blocked by that, and neither a release nor a look at the levels.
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
        for place in [place(None), place(Some(3))] {
            let parts = WritePlace::parts(&place.to_string());
            assert_eq!(parts, Some((place.identity, place.address)));
        }
    }

    #[test]
    fn a_text_that_names_no_place_gives_none() {
        for text in [
            "",
            "bacnet:1001",
            "bacnet:1001/2:1",
            "bacnet:/2:1/85",
            "bacnet:1001/2/85",
            "bacnet:1001/2:1/85[",
            "bacnet:1001/2:1/85[3",
            "bacnet:1001/2:1/85[]",
            "bacnet:1001/2:1/85/3",
            "bacnet:99999999999/2:1/85",
            "modbus:1001/2:1/85",
        ] {
            assert_eq!(WritePlace::parts(text), None, "{text}");
        }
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
