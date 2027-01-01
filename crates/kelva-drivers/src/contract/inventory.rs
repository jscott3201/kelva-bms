//! What a driver finds when it looks for devices and points.
//!
//! Everything here is a record of what was said. Nothing is collected because it was found.

use std::ops::RangeInclusive;

use super::address::{DeviceIdentity, PointAddress, StationAddress};
use super::halves::CallError;
use super::sample::{DeviceText, DeviceUnit, ReadProblem};

/// Where to look for devices. A scan sends nothing beyond its scope.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScanScope {
    /// The BACnet devices on the driver's own network whose instance is in this range. One device
    /// is a range of one. The question is one broadcast on that network, which routers do not pass
    /// on.
    BacnetInstances(RangeInclusive<u32>),
}

/// A device that answered a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundDevice {
    /// What the device calls itself, or `None` in a protocol whose devices have no name.
    pub identity: Option<DeviceIdentity>,
    /// Where it answered from.
    pub address: StationAddress,
    /// The number of the remote network it is on, or `None` when it is on the driver's own.
    pub network: Option<u16>,
    /// The number of its vendor, as the device gives it, or `None` in a protocol without one.
    pub vendor: Option<u16>,
    /// Whether another station answered with the same identity.
    pub duplicate: bool,
}

/// What one device offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Inventory {
    /// What it says of itself.
    pub device: DeviceFacts,
    /// Its points, in the order in which the device lists them.
    pub points: Vec<FoundPoint>,
    /// What is in the device's list and was not read, because there was no more time, because the link ended, or
    /// because the device needs longer for this one object than the driver gives to one call.
    pub unread: Vec<UnreadObject>,
    /// Why the reading ended before everything was read, or `None` when it did not.
    pub stopped: Option<CallError>,
}

/// What a device says of itself. Each text is the device's, or the reason why there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceFacts {
    /// Its name.
    pub name: Result<DeviceText, ReadProblem>,
    /// Who made it.
    pub vendor: Result<DeviceText, ReadProblem>,
    /// Its model.
    pub model: Result<DeviceText, ReadProblem>,
    /// The revision of its firmware.
    pub firmware: Result<DeviceText, ReadProblem>,
}

/// One point that a device offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPoint {
    /// Where it is.
    pub address: PointAddress,
    /// Its name on the device. It is text of the device and no id.
    pub name: Option<DeviceText>,
    /// Its description on the device.
    pub description: Option<DeviceText>,
    /// The unit of its value.
    pub unit: Option<DeviceUnit>,
    /// How many states it has, when its value is the number of one.
    pub states: Option<u32>,
    /// Whether the device says that the point takes commands. `None` when it would not say.
    pub commandable: Option<bool>,
    /// What went wrong, property by property. A property that is missing above and not named here is
    /// one that the device does not have.
    pub problems: Vec<PropertyProblem>,
}

/// One property that was asked for and gave no usable value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PropertyProblem {
    /// The protocol's number of the property.
    pub property: u32,
    /// What was wrong.
    pub problem: ReadProblem,
}

/// An entry of the device's list that was not read, because the reading ended first or the list is
/// longer than the driver's limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnreadObject {
    /// Where its point would be.
    pub address: PointAddress,
}
