//! What is known about one value of a point.

use std::time::SystemTime;

use kelva_base::clock::{Moment, MonotonicTime};

use crate::point::Kind;
use crate::text::FieldText;

/// A value, in its point's unit.
///
/// A value by itself says nothing about whether it may be used. One that a reader gets came through
/// the [table](crate::table), and stands beside its quality in a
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

    /// The value as the claims in the store have it: its kind and itself in one text, as `number:21.5`, `boolean:true`,
    /// `state:3` and `text:Off`. So the state 1 is not the number 1, and a number is stored exactly.
    ///
    /// What is not a number is `bits:` and its 64 bits in hexadecimal, because a device may report that and it has to be
    /// known again.
    #[must_use]
    pub fn to_stored(&self) -> String {
        match self {
            Self::Number(number) if number.is_nan() => format!("bits:{:016x}", number.to_bits()),
            // The shortest text that reads back as the same number.
            Self::Number(number) => format!("number:{number:?}"),
            Self::Boolean(state) => format!("boolean:{state}"),
            Self::Multistate(state) => format!("state:{state}"),
            Self::Text(text) => format!("text:{}", text.as_str()),
        }
    }

    /// The value that a [stored text](Self::to_stored) stands for, and `None` for one that stands for none.
    ///
    /// A number has more than one spelling, and a text is cleaned like any other from outside. So whoever has to know that
    /// it is the very text that the node wrote compares the two. That a text [was cut](FieldText::is_cut) is not in the
    /// stored one, so the text that comes back says that it was not.
    #[must_use]
    pub fn from_stored(text: &str) -> Option<Self> {
        let (kind, value) = text.split_once(':')?;
        Some(match kind {
            "number" => Self::Number(value.parse().ok().filter(|number: &f64| !number.is_nan())?),
            "bits" => {
                let number = f64::from_bits(u64::from_str_radix(value, 16).ok()?);
                Self::Number(Some(number).filter(|number| number.is_nan())?)
            }
            "boolean" => Self::Boolean(value.parse().ok()?),
            "state" => Self::Multistate(value.parse().ok()?),
            "text" => Self::Text(FieldText::new(value)),
            _ => return None,
        })
    }
}

/// What the [`Intake`](crate::table::Intake) takes in for one field point: what a driver got, as it got it,
/// and when. The intake judges it. A point that no device has gets its values
/// [another way](crate::table::publishing).
#[derive(Clone, Debug, PartialEq)]
pub struct Observation {
    /// The value, or, when the device answered and gave none, why, in the driver's words: the
    /// device's error, or data that does not decode to any kind of value. A device that did not
    /// answer is not an observation.
    pub value: Result<Value, FieldText>,
    /// Whether the value is a number that is taken only because a person [states](crate::point::Point::unit_is_stated) its
    /// unit: the device did not say it. It is the node's own word and none of the flags, and the table keeps it with the
    /// value. It says nothing when there is no value.
    pub unit_stated: bool,
    /// What the device says about the value. `None` when it did not say.
    pub flags: Option<DeviceFlags>,
    /// How the answer came.
    pub via: Via,
    /// When the answer arrived, read from the node's clock at that time and not when the observation
    /// is handed on. The value ages from here, so one that waited in a queue is as old as it is.
    pub arrived: Moment,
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
    /// A service of the node [published](crate::table::publishing) it. No device has the point, and no driver says this.
    Published,
}

/// How and when a sample came. It holds no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrival {
    /// What to record with the sample.
    pub stamp: ReceiveStamp,
    /// When the answer arrived, or when the service that publishes the point found it, to measure the age of the
    /// sample with.
    pub received: MonotonicTime,
    /// How it came.
    pub via: Via,
    /// What the device says about the value. `None` when it did not say.
    pub flags: Option<DeviceFlags>,
}

/// The node's own mark on a sample, for records.
///
/// `start` and then `sequence` put all samples of a node in the order in which they were taken in.
/// `time` does not: a person or a time sync can set that clock back, and a sample of one point can
/// wait longer before it is taken in than a sample of another.
///
/// The sequence counts samples and nothing else. A point that goes stale, down or disabled uses no
/// number, so whoever watches for changes compares the quality as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiveStamp {
    /// When the answer arrived at the node, or when the service that publishes the point found it, in UTC. It is never
    /// the device's own time.
    pub time: SystemTime,
    /// Which start of the node took it in: the number that the start has in the node store. A later start
    /// has a higher one, also after the clock was set back. Only a store that was restored from a copy, or that
    /// lost its numbers, can [give one again](kelva_base::store::start#when-a-number-comes-again). It is not the
    /// operating system's boot id.
    pub start: u64,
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
    /// The text does not fit in [`FieldText::MAX_LEN`] bytes.
    TextTooLong,
    /// The device answered without a value. The text is the driver's, and may hold the device's
    /// words.
    Unreadable(FieldText),
    /// The service that publishes the point found that there is no good value. The text is its reason. No device was
    /// asked for the point, and none answered.
    PublisherSaysBad(FieldText),
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store that is there has these texts. With another spelling of one the claims in it could not be read any more, and
    /// nobody could release what they hold.
    #[test]
    fn a_stored_value_has_this_very_text_and_comes_back_from_it_bit_by_bit() {
        let number = Value::Number;
        let text = |text: &str| Value::Text(FieldText::new(text));
        for (value, stored) in [
            (number(21.5), "number:21.5"),
            (number(-0.0), "number:-0.0"),
            (number(f64::INFINITY), "number:inf"),
            (number(f64::NEG_INFINITY), "number:-inf"),
            (number(f64::MAX), "number:1.7976931348623157e308"),
            (number(f64::from_bits(1)), "number:5e-324"),
            (
                number(f64::from_bits(0x7ff8_0000_0000_0000)),
                "bits:7ff8000000000000",
            ),
            (
                number(f64::from_bits(0xfff8_0000_0000_beef)),
                "bits:fff800000000beef",
            ),
            (Value::Boolean(true), "boolean:true"),
            (Value::Boolean(false), "boolean:false"),
            (Value::Multistate(u64::MAX), "state:18446744073709551615"),
            (text(""), "text:"),
            (text("number:1"), "text:number:1"),
            // It is cleaned when it comes in, and is stored as it is then.
            (text("on\noff"), "text:on\u{fffd}off"),
        ] {
            assert_eq!(value.to_stored(), stored);
            let back = Value::from_stored(stored).unwrap();
            match (&value, &back) {
                (Value::Number(value), Value::Number(back)) => {
                    assert_eq!(value.to_bits(), back.to_bits(), "{stored}");
                }
                _ => assert_eq!(value, back),
            }
        }
    }

    #[test]
    fn a_text_that_was_cut_comes_back_as_one_that_was_not() {
        let long = FieldText::new(&"x".repeat(FieldText::MAX_LEN + 1));
        assert!(long.is_cut());
        let back = Value::from_stored(&Value::Text(long.clone()).to_stored());
        let Some(Value::Text(back)) = back else {
            panic!("{back:?}");
        };
        assert_eq!((back.as_str(), back.is_cut()), (long.as_str(), false));
    }
}
