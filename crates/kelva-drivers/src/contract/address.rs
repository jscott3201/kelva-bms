//! Where things are, in a protocol's own terms.

use std::net::SocketAddrV4;

use kelva_base::id::{DeviceId, PointId};

/// A point to collect: which one it is for the node, and where the driver finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointSource {
    /// The node's id of the point.
    pub point: PointId,
    /// The device that has it. It must be one of the driver's own network.
    pub device: DeviceId,
    /// Where it is on that device.
    pub address: PointAddress,
}

/// Where a point is on its device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PointAddress {
    /// One property of one BACnet object.
    Bacnet {
        /// The number of the object's type, 0 to 1023. 0 is an analog input.
        object_type: u16,
        /// The object's instance, 0 to 4,194,302.
        instance: u32,
        /// The number of the property, 0 to 4,194,303. 85 is the present value. The numbers that
        /// stand for several properties at once are refused.
        property: u32,
        /// One element of an array property, or `None` for the whole property.
        index: Option<u32>,
    },
}

impl PointAddress {
    /// The number of the BACnet property Present_Value.
    pub const PRESENT_VALUE: u32 = 85;

    /// The present value of a BACnet object, which is what most points are.
    #[must_use]
    pub const fn present_value(object_type: u16, instance: u32) -> Self {
        Self::Bacnet {
            object_type,
            instance,
            property: Self::PRESENT_VALUE,
            index: None,
        }
    }
}

/// The address of one station on the driver's own network.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StationAddress {
    /// An IPv4 address and a UDP port.
    Ip(SocketAddrV4),
    /// The octets of another data link's address.
    Mac(Vec<u8>),
}

/// What a device calls itself, in its protocol's terms. Nothing proves that the name is its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DeviceIdentity {
    /// The instance of a BACnet device, 0 to 4,194,302.
    Bacnet(u32),
}
