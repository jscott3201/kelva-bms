//! What a driver says of one value.

use std::fmt;
use std::time::SystemTime;

use bacnet_ops::format::unit_symbol;
use bacnet_types::enums::{AbortReason, EngineeringUnits, ErrorClass, ErrorCode, RejectReason};
use bacnet_types::error::RemoteError;
use kelva_base::clock::Moment;
use kelva_base::id::PointId;

/// What a device answered for one point, as it answered it, and when.
///
/// It is not judged: the number may be infinite, the state may not exist, and the kind may not be
/// the point's.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// The point that was read.
    pub point: PointId,
    /// The value in the device's own unit, or why the device's answer holds none. A device that
    /// does not answer at all gives no sample but a [`Down`](super::Down).
    pub value: Result<Value, ReadProblem>,
    /// The unit that the device gives for the value.
    ///
    /// `Ok(None)` says that the value has none: it is a state or a text, or the protocol knows no units.
    /// An error says that the value has a unit and that it is not known: it was asked for and did not
    /// come, or the driver does not ask for it ([`ReadProblem::NotAsked`]). It must not be taken for the
    /// usual one: the device may have been set up anew.
    pub unit: Result<Option<DeviceUnit>, ReadProblem>,
    /// The flags that the device sent with the value, exactly as it sent them, or `None` when it
    /// sent none. A flag that is not set is not the same as one that was not sent.
    pub flags: Option<Flags>,
    /// When the answer arrived, read from the node's clock. A sample that waits keeps it. It is never
    /// later than the true arrival by more than the driver's request timeout. A driver that cannot
    /// tell when the value came, because the answer came in several parts, gives the time before it
    /// asked.
    pub arrived: Moment,
    /// The device's own time for the value, where the protocol brings one. It is the device's claim:
    /// it may be wrong by years, and nothing measures an age with it.
    pub device_time: Option<SystemTime>,
    /// How the value came.
    pub via: Via,
}

/// A value as the device gave it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A number, finite or not.
    Number(f64),
    /// On or off.
    Boolean(bool),
    /// The number of a state, as wide as any protocol sends.
    Multistate(u64),
    /// Text.
    Text(DeviceText),
}

/// Text that a device sent. It is bounded and it is not cleaned.
///
/// It may hold control characters and characters that hide or reorder text. Whoever keeps it or
/// shows it cleans it first; it has no `Display` for that reason, and its `Debug` form escapes them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceText {
    raw: Box<str>,
    cut: bool,
}

impl DeviceText {
    /// Takes the beginning of `raw`, as many whole characters as fit in `longest` bytes. NULs at the
    /// end are padding and are dropped first.
    #[must_use]
    pub fn new(raw: &str, longest: usize) -> Self {
        let raw = raw.trim_end_matches('\0');
        let end = raw.floor_char_boundary(longest);
        Self {
            raw: raw[..end].into(),
            cut: end < raw.len(),
        }
    }

    /// The text as the device sent it, or its beginning. It is not safe to show.
    #[must_use]
    pub fn uncleaned(&self) -> &str {
        &self.raw
    }

    /// Whether this is only the beginning of a longer text.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.cut
    }
}

/// A unit in the protocol's own terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DeviceUnit {
    /// The number of a BACnet engineering unit. 62 is degrees Celsius.
    Bacnet(u32),
}

impl fmt::Display for DeviceUnit {
    /// Its symbol, such as °C, or its name or number where it has none.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Bacnet(unit) => f.write_str(&unit_symbol(EngineeringUnits::from_raw(unit))),
        }
    }
}

/// What a device says about its own value. These are the four status flags of BACnet; a driver of
/// another protocol maps its own to them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Flags {
    /// The device has an active alarm on the point.
    pub in_alarm: bool,
    /// The device reports a fault of the point, such as a broken sensor.
    pub fault: bool,
    /// Someone overrode the point at the device.
    pub overridden: bool,
    /// The point is cut off from its input or output.
    pub out_of_service: bool,
}

/// How a value came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Via {
    /// The first read of the point, when its collection begins and again after its device was lost.
    FirstRead,
    /// The device sent it without being asked, under a subscription.
    Notification,
    /// A regular read of a polled point.
    Poll,
    /// A read beside the regular ones: the slow check of a subscribed point,
    /// [`read_now`](super::ReadHalf::read_now), or the read back after a write
    /// ([`WriteHalf`](super::WriteHalf), "What was read back"). A release's value comes with the next
    /// regular read.
    CheckRead,
}

/// Why an answer holds no value for a point, or no unit for a value. The device did answer.
///
/// The text of one is the driver's own, with the names that the protocol's standard gives to errors.
/// It quotes nothing the device wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadProblem {
    /// The device refused, with this error.
    Refused(ProtocolError),
    /// The answer passes over the value.
    LeftOut,
    /// The driver does not ask for it. Only the unit of a number has this one: the driver asks where
    /// the protocol says which property holds the unit of that very value. It is no fault of the
    /// device.
    NotAsked,
    /// The answer holds data that does not decode.
    Undecodable,
    /// The value is of a type that the point's address cannot have, or that no point can hold.
    WrongType {
        /// What was found, in words.
        found: &'static str,
    },
}

impl ReadProblem {
    /// Whether the device said that the object has no property of this kind. The code of its error says that alone,
    /// whatever class comes with it. A Reject or an Abort with the same number says something else.
    ///
    /// It is an answer, so a later read may find the property: the object may have been set up anew.
    #[must_use]
    pub const fn is_no_such_property(self) -> bool {
        let Self::Refused(ProtocolError::Bacnet(BacnetError::Error { code, .. })) = self else {
            return false;
        };
        code == ErrorCode::UNKNOWN_PROPERTY.to_raw()
    }
}

impl fmt::Display for ReadProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(error) => write!(f, "the device refused the read: {error}"),
            Self::LeftOut => f.write_str("the device's answer left it out"),
            Self::NotAsked => f.write_str("the driver does not ask the device for it"),
            Self::Undecodable => f.write_str("the device's answer does not decode"),
            Self::WrongType { found } => write!(f, "the device gave {found}"),
        }
    }
}

/// An error that a device answered with, as its protocol numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProtocolError {
    /// A BACnet device's.
    Bacnet(BacnetError),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bacnet(error) => error.fmt(f),
        }
    }
}

/// How a BACnet device turns a request down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BacnetError {
    /// An Error, with its class and code.
    Error {
        /// The number of the error class.
        class: u16,
        /// The number of the error code.
        code: u16,
    },
    /// A Reject, with the number of its reason.
    Reject(u8),
    /// An Abort, with the number of its reason.
    Abort(u8),
}

impl From<RemoteError> for BacnetError {
    fn from(error: RemoteError) -> Self {
        match error {
            RemoteError::Error { class, code } => Self::Error {
                class: class.to_raw(),
                code: code.to_raw(),
            },
            RemoteError::Reject { reason } => Self::Reject(reason.to_raw()),
            RemoteError::Abort { reason } => Self::Abort(reason.to_raw()),
        }
    }
}

impl fmt::Display for BacnetError {
    /// The names the standard gives, or the numbers where it gives none.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Error { class, code } => RemoteError::Error {
                class: ErrorClass::from_raw(class),
                code: ErrorCode::from_raw(code),
            },
            Self::Reject(reason) => RemoteError::Reject {
                reason: RejectReason::from_raw(reason),
            },
            Self::Abort(reason) => RemoteError::Abort {
                reason: AbortReason::from_raw(reason),
            },
        }
        .fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_text_keeps_whole_characters_up_to_its_limit_and_says_when_it_is_cut() {
        for (raw, longest, kept, cut) in [
            ("", 4, "", false),
            ("fan", 3, "fan", false),
            ("fans", 3, "fan", true),
            ("a°b", 2, "a", true),
            ("a°b", 3, "a°", true),
            ("fan\0\0\0", 3, "fan", false),
            ("f\0n", 8, "f\0n", false),
            ("fan", 0, "", true),
        ] {
            let text = DeviceText::new(raw, longest);
            assert_eq!((text.uncleaned(), text.is_cut()), (kept, cut), "{raw:?}");
        }
    }

    #[test]
    fn the_debug_form_of_device_text_escapes_what_would_steer_a_terminal() {
        let shown = format!("{:?}", DeviceText::new("\u{1b}[2J\nfan", 64));
        assert!(!shown.chars().any(char::is_control), "{shown}");
    }

    #[test]
    fn only_the_error_code_unknown_property_says_that_an_object_has_no_such_property() {
        let refused = |error| ReadProblem::Refused(ProtocolError::Bacnet(error));
        for number in 0..=u8::MAX {
            for class in [0, 1, 2, u16::MAX] {
                let code = number.into();
                let problem = refused(BacnetError::Error { class, code });
                assert_eq!(problem.is_no_such_property(), number == 32, "{problem}");
            }
            for error in [BacnetError::Reject(number), BacnetError::Abort(number)] {
                assert!(!refused(error).is_no_such_property(), "{error}");
            }
        }
        for problem in [
            ReadProblem::LeftOut,
            ReadProblem::NotAsked,
            ReadProblem::Undecodable,
            ReadProblem::WrongType { found: "a date" },
        ] {
            assert!(!problem.is_no_such_property(), "{problem}");
        }
    }

    #[test]
    fn a_protocol_error_reads_as_the_standard_names_it_or_by_its_number() {
        let named = BacnetError::Error { class: 1, code: 31 };
        assert!(named.to_string().contains("unknown-object"), "{named}");
        let unnamed = BacnetError::Error {
            class: 1,
            code: 65_000,
        };
        assert!(unnamed.to_string().contains("65000"), "{unnamed}");
        assert_eq!(DeviceUnit::Bacnet(62).to_string(), "°C");
        assert!(DeviceUnit::Bacnet(65_000).to_string().contains("65000"));
        assert!(BacnetError::Reject(9).to_string().contains("unrecognized"));
        assert!(BacnetError::Abort(4).to_string().contains("segmentation"));
    }
}
