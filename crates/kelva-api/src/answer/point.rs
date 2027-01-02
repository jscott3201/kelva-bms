//! A point and what is known of it.

use std::time::SystemTime;

use kelva_points::point::{Kind, PointUnit, Scale};
use kelva_points::sample::{Arrival, BadCause, DeviceFlags, Value, Via};
use kelva_points::table::{LastValue, PointState, Quality, Reading};
use schemars::JsonSchema;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};

use super::{UntrustedText, Utc, millis};

/// Some points, in the order of their ids.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct PointPage {
    pub(crate) points: Vec<PointAnswer>,
    /// Give this as `after` to get the points that follow. Null when there are none.
    pub(crate) next: Option<String>,
}

/// A point as it stood at one moment.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Point")]
pub(crate) struct PointAnswer {
    /// The id of the point. It never changes and is never given to another point.
    pub(crate) id: String,
    /// What people call it. It may come from the device, and it is no way to name the point in a request.
    name: UntrustedText,
    kind: KindAnswer,
    /// How long a value of this point can be used after it arrived, in milliseconds.
    stale_after_ms: u64,
    /// When the node read this, for people. The ages are of this moment or one right after it. A client that
    /// keeps the answer adds the time since it arrived, from a clock of its own that never goes back. The way
    /// to the client took time too, so a value is at least that old.
    at: Utc,
    state: StateAnswer,
    /// How the last answer of the device came, whether its value was good or not. Null when none came
    /// since the node started or the point was enabled.
    last_sample: Option<SampleAnswer>,
}

/// What kind of values the point has.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Kind")]
#[serde(rename_all = "snake_case")]
pub(crate) enum KindAnswer {
    Number,
    Boolean,
    Multistate,
    Text,
}

/// How the point stands. Only `ok` has a `value`. The others have at most a `last_good`: a person may look at
/// it beside the quality, and nothing may act on it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "PointState")]
#[serde(tag = "quality", rename_all = "snake_case")]
pub(crate) enum StateAnswer {
    /// The last value passed every check and is young enough to use.
    Ok {
        value: ValueAnswer,
        /// How old the value was, in milliseconds.
        age_ms: u64,
        /// True for a number whose unit the device did not say: a person stated it for this point. False for every other
        /// value.
        unit_stated: bool,
    },
    /// No value came for longer than the point allows, or the age of the last one is not known.
    Stale { last_good: Option<LastGood> },
    /// The last value was refused, and is not shown.
    Bad {
        cause: CauseAnswer,
        last_good: Option<LastGood>,
    },
    /// The device does not answer.
    Down {
        /// Why, in the driver's words. They may hold the device's.
        reason: UntrustedText,
        /// When the node found out.
        since: Utc,
        last_good: Option<LastGood>,
    },
    /// The point is not collected.
    Disabled,
    /// No value has come since the node started or the point was enabled.
    NeverRead,
}

/// The last value that passed every check, from before the point was no longer ok. Nobody knows whether it is
/// still true.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct LastGood {
    value: ValueAnswer,
    /// How old this value was, in milliseconds. Null when that is not known, which is not the same as new.
    age_ms: Option<u64>,
    /// True for a number whose unit the device did not say: a person stated it for this point. False for every other value.
    unit_stated: bool,
}

/// A value with its kind and its unit.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Value")]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ValueAnswer {
    Number {
        number: f64,
        /// Null for a number that has no unit.
        unit: Option<UnitAnswer>,
    },
    Boolean {
        boolean: bool,
    },
    Multistate {
        /// The number of the state.
        state: u64,
    },
    Text {
        text: UntrustedText,
    },
}

/// What a number is in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Unit")]
pub(crate) struct UnitAnswer {
    /// The name of the unit in QUDT, such as `DEG_C`.
    code: &'static str,
    scale: ScaleAnswer,
}

/// Whether the number is a reading or a difference between two. 10 degrees Celsius are 50 degrees Fahrenheit
/// as a reading and 18 as a difference.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Scale")]
#[serde(rename_all = "snake_case")]
pub(crate) enum ScaleAnswer {
    Absolute,
    Difference,
}

/// From its name alone. The derived one takes `{"absolute": null}` too.
impl<'de> Deserialize<'de> for ScaleAnswer {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match &*String::deserialize(deserializer)? {
            "absolute" => Ok(Self::Absolute),
            "difference" => Ok(Self::Difference),
            _ => Err(D::Error::custom("no scale has this name")),
        }
    }
}

/// Why a value was refused.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "BadCause")]
#[serde(tag = "code", rename_all = "snake_case")]
pub(crate) enum CauseAnswer {
    /// It is of another kind than the point's.
    WrongKind { found: KindAnswer },
    /// It is infinite or not a number.
    NotFinite,
    /// It is outside the range that the point declares.
    OutOfRange,
    /// The text is longer than 256 bytes.
    TextTooLong,
    /// The device answered without a value.
    Unreadable {
        /// Why, in the driver's words. They may hold the device's.
        reason: UntrustedText,
    },
    /// The service of the node that publishes the point says that it has no good value. No device has the point.
    PublisherSaysBad {
        /// Why, in the service's words.
        reason: UntrustedText,
    },
}

/// How and when an answer of the device came. Beside a `last_good` it can be of a later one, whose value was
/// refused.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Sample")]
pub(crate) struct SampleAnswer {
    via: ViaAnswer,
    /// When it arrived at the node.
    received_at: Utc,
    /// How old it was, in milliseconds. Null when that is not known.
    age_ms: Option<u64>,
    /// Which start of the node took it in. Every start has a higher number than all before it, so with `sequence`
    /// this puts all samples in their order. Only a node store that was restored from a copy, or that lost its
    /// numbers, can give one again.
    start: u64,
    /// The place of the sample among all of this start of the node.
    sequence: u64,
    /// What the device says about its value. It changes nothing in `quality`. Null when the device did not
    /// say, which does not mean that nothing is wrong.
    flags: Option<FlagsAnswer>,
}

/// How a sample came.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Via")]
#[serde(rename_all = "snake_case")]
pub(crate) enum ViaAnswer {
    /// The first read, at the start or after the device came back.
    FirstRead,
    /// The device sent it by itself.
    Notification,
    /// A regular read.
    Poll,
    /// A slow read beside a subscription.
    CheckRead,
    /// A service of the node published it. No device has the point.
    Published,
}

/// What a device says about its own value.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "DeviceFlags")]
pub(crate) struct FlagsAnswer {
    /// The device has an active alarm on the point.
    in_alarm: bool,
    /// The device reports a fault of the point, such as a broken sensor. It has nothing to do with what a
    /// fault rule says.
    device_reports_fault: bool,
    /// Someone overrode the point at the device.
    overridden: bool,
    /// The point is cut off from its input or output, so the value may have been set by hand.
    out_of_service: bool,
}

impl PointAnswer {
    /// `at` is a reading of the civil clock from right before the point was read.
    pub(crate) fn new(reading: &Reading, at: SystemTime) -> Self {
        let point = reading.point();
        Self {
            id: point.id.to_string(),
            name: (&point.name).into(),
            kind: point.kind().into(),
            stale_after_ms: millis(point.stale_after),
            at: Utc(at),
            state: StateAnswer::new(reading),
            last_sample: reading
                .arrival()
                .map(|arrival| SampleAnswer::new(arrival, reading)),
        }
    }
}

impl StateAnswer {
    fn new(reading: &Reading) -> Self {
        let (unit, unit_stated) = (reading.point().unit(), reading.unit_stated_not_read());
        let last_good = |last: Option<LastValue<'_>>| {
            last.map(|LastValue { value, age }| LastGood {
                value: ValueAnswer::new(value, unit),
                age_ms: age.map(millis),
                unit_stated,
            })
        };
        match reading.state() {
            PointState::Ok { value, age } => Self::Ok {
                value: ValueAnswer::new(value, unit),
                age_ms: millis(age),
                unit_stated,
            },
            PointState::Stale { last } => Self::Stale {
                last_good: last_good(last),
            },
            PointState::Bad { cause, last } => Self::Bad {
                cause: cause.into(),
                last_good: last_good(last),
            },
            PointState::Down { reason, at, last } => Self::Down {
                reason: reason.into(),
                since: Utc(at.civil()),
                last_good: last_good(last),
            },
            PointState::Disabled => Self::Disabled,
            PointState::NeverRead => Self::NeverRead,
        }
    }
}

impl ValueAnswer {
    pub(super) fn new(value: &Value, unit: Option<PointUnit>) -> Self {
        match value {
            // JSON has no number that is not finite. The table lets none in, and no request brings one.
            Value::Number(number) => Self::Number {
                number: *number,
                unit: unit.map(UnitAnswer::from),
            },
            Value::Boolean(boolean) => Self::Boolean { boolean: *boolean },
            Value::Multistate(state) => Self::Multistate { state: *state },
            Value::Text(text) => Self::Text { text: text.into() },
        }
    }
}

impl SampleAnswer {
    fn new(arrival: &Arrival, reading: &Reading) -> Self {
        Self {
            via: match arrival.via {
                Via::FirstRead => ViaAnswer::FirstRead,
                Via::Notification => ViaAnswer::Notification,
                Via::Poll => ViaAnswer::Poll,
                Via::CheckRead => ViaAnswer::CheckRead,
                Via::Published => ViaAnswer::Published,
            },
            received_at: Utc(arrival.stamp.time),
            age_ms: reading.sample_age().map(millis),
            start: arrival.stamp.start,
            sequence: arrival.stamp.sequence,
            flags: arrival.flags.map(FlagsAnswer::from),
        }
    }
}

impl From<PointUnit> for UnitAnswer {
    fn from(PointUnit { unit, scale }: PointUnit) -> Self {
        Self {
            code: unit.code(),
            scale: match scale {
                Scale::Absolute => ScaleAnswer::Absolute,
                Scale::Difference => ScaleAnswer::Difference,
            },
        }
    }
}

impl From<ScaleAnswer> for Scale {
    fn from(scale: ScaleAnswer) -> Self {
        match scale {
            ScaleAnswer::Absolute => Self::Absolute,
            ScaleAnswer::Difference => Self::Difference,
        }
    }
}

impl From<Kind> for KindAnswer {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Number => Self::Number,
            Kind::Boolean => Self::Boolean,
            Kind::Multistate => Self::Multistate,
            Kind::Text => Self::Text,
        }
    }
}

impl From<&BadCause> for CauseAnswer {
    fn from(cause: &BadCause) -> Self {
        match cause {
            BadCause::WrongKind { found } => Self::WrongKind {
                found: (*found).into(),
            },
            BadCause::NotFinite => Self::NotFinite,
            BadCause::OutOfRange => Self::OutOfRange,
            BadCause::TextTooLong => Self::TextTooLong,
            BadCause::Unreadable(reason) => Self::Unreadable {
                reason: reason.into(),
            },
            BadCause::PublisherSaysBad(reason) => Self::PublisherSaysBad {
                reason: reason.into(),
            },
        }
    }
}

impl From<DeviceFlags> for FlagsAnswer {
    fn from(flags: DeviceFlags) -> Self {
        Self {
            in_alarm: flags.in_alarm,
            device_reports_fault: flags.fault,
            overridden: flags.overridden,
            out_of_service: flags.out_of_service,
        }
    }
}

/// The judgement of a point, as a word.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Quality")]
#[serde(rename_all = "snake_case")]
pub(crate) enum QualityAnswer {
    Ok,
    Stale,
    Bad,
    Down,
    Disabled,
    NeverRead,
}

impl From<Quality> for QualityAnswer {
    fn from(quality: Quality) -> Self {
        match quality {
            Quality::Ok => Self::Ok,
            Quality::Stale => Self::Stale,
            Quality::Bad => Self::Bad,
            Quality::Down => Self::Down,
            Quality::Disabled => Self::Disabled,
            Quality::NeverRead => Self::NeverRead,
        }
    }
}
