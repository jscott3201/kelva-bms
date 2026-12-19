//! What is known about one value of a point.

use std::time::SystemTime;

use kelva_base::clock::MonotonicTime;

use crate::point::Kind;
use crate::text::FieldText;

/// A value, in its point's unit.
///
/// A value by itself says nothing about whether it may be used. One that a reader gets came through
/// the [`Intake`](crate::table::Intake), and stands beside its quality in a
/// [`PointState`](crate::table::PointState).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number.
    Number(f64),
    /// On or off.
    Boolean(bool),
    /// The number of a state. It is as wide as any protocol sends, so that nobody has to narrow
    /// what a device sent and turn an impossible state into a real one.
    Multistate(u64),
    /// Text.
    Text(FieldText),
}

impl Value {
    /// The kind of this value.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Number(_) => Kind::Number,
            Self::Boolean(_) => Kind::Boolean,
            Self::Multistate(_) => Kind::Multistate,
            Self::Text(_) => Kind::Text,
        }
    }
}

/// What a driver hands to the [`Intake`](crate::table::Intake) for one point: what it got, as it
/// got it. The intake judges it and stamps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    /// The value, or, when the device answered and gave none, why, in the driver's words: the
    /// device's error, or data that does not decode to any kind of value. A device that did not
    /// answer is not an observation.
    pub value: Result<Value, FieldText>,
    /// What the device says about the value. `None` when it did not say.
    pub flags: Option<DeviceFlags>,
    /// How the answer came.
    pub via: Via,
}

/// What a device says about its own value.
///
/// It is the device's statement. [`Quality`](crate::table::Quality) is the node's judgement, and
/// neither changes the other: a value can be ok and overridden at the device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DeviceFlags {
    /// The device has an active alarm on the point.
    pub in_alarm: bool,
    /// The device reports a fault of the point, such as a broken sensor.
    pub fault: bool,
    /// Someone overrode the point at the device, so the value may not follow a command.
    pub overridden: bool,
    /// The point is cut off from its input or output, so the value may not be the real one.
    pub out_of_service: bool,
}

/// How a sample came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Via {
    /// The first read of the point, at the start of its collection or after its device came back.
    FirstRead,
    /// The device sent it without being asked, under a subscription.
    Notification,
    /// A regular read of a polled point.
    Poll,
    /// A slow read beside a subscription. It finds out a device that stopped sending.
    CheckRead,
}

/// How and when a sample came in. It holds no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// What to record with the sample.
    pub stamp: ReceiveStamp,
    /// When the node took the sample in, to measure its age with.
    pub received: MonotonicTime,
    /// How it came.
    pub via: Via,
    /// What the device says about the value. `None` when it did not say.
    pub flags: Option<DeviceFlags>,
}

/// The node's own mark on a sample, for records.
///
/// `boot` and then `sequence` put all samples of a node in the order in which they came in. `time`
/// does not: a person or a time sync can set that clock back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveStamp {
    /// When the node took the sample in, in UTC. It is never the device's own time.
    pub time: SystemTime,
    /// Which start of the node it was.
    pub boot: u64,
    /// The place of the sample among all that the node took in since that start, of all points. The
    /// first is 1.
    pub sequence: u64,
}

/// Why a sample holds no usable value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadCause {
    /// The value is not of the point's kind.
    WrongKind {
        /// The kind it is of.
        found: Kind,
    },
    /// The number is infinite or not a number.
    NotFinite,
    /// The value is outside the range that the point declares.
    OutOfRange,
    /// The text is longer than [`FieldText::MAX_LEN`] bytes.
    TextTooLong,
    /// The device answered without a value. The text is the driver's, and may hold the device's
    /// words.
    Unreadable(FieldText),
}
