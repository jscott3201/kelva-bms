//! The bodies of the entries that tell of the health of a network or a device.

use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::Moment;
use kelva_drivers::contract::{
    DeviceHealth, DeviceIdentity, FailureKind, LastError, NetworkHealth, Replacement,
};
use kelva_points::text::FieldText;
use serde::Serialize;

use super::words::{DeviceTold, NetworkTold, State};

/// The body of `node.network.health_changed`.
pub(in crate::node) type NetworkHealthChanged = HealthChanged<NetworkTold>;

/// The body of `node.device.health_changed`.
pub(in crate::node) type DeviceHealthChanged = HealthChanged<DeviceTold>;

/// A trouble of this network or device began, grew, eased or is over. What is told is the worst of its states in the last ten
/// minutes. So one that comes and goes has one entry when that begins and one when it is over.
//
// Every field is a number, a word of ours or a text with a bound, and there is no list, so it always fits.
#[derive(Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
#[cfg_attr(
    test,
    schemars(bound = "S: schemars::JsonSchema, S::Evidence: schemars::JsonSchema")
)]
pub(in crate::node) struct HealthChanged<S: State> {
    /// The state that the entry of this network or device before this one has. For the first one it is the best state, and so it
    /// is after what the node had kept of it could not be read. After somebody changed that by hand, it is what they made of it.
    pub(super) before: S,
    /// The state that is told from here on.
    pub(super) after: S,
    /// The one time of the trouble, by the civil clock, in microseconds since 1970. For a worse state: when it was first
    /// seen. For a better one: when the state before was first seen to be over. When nobody saw that, after a start of the
    /// node or while the state was not known, it is the first look that knew the state again.
    pub(super) since_utc_us: i64,
    /// How often the state has changed since the entry before, counted at most from the last start of the part of the node that
    /// writes these entries.
    pub(super) changes: u64,
    /// Why the trouble is over although nobody saw that it is. An entry of anything else does not have this at all.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, schemars(with = "Reason"))]
    pub(super) reason: Option<Reason>,
    #[serde(flatten)]
    pub(super) evidence: S::Evidence,
}

/// Why a trouble is ended that nobody saw end.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(schemars::JsonSchema), schemars(inline))]
pub(super) enum Reason {
    /// The site has the network or the device no longer.
    NoLongerInTheSite,
}

/// What the driver has to say about a change of what is told.
pub(in crate::node) trait Evidence<S>: Clone + Default + Serialize {
    /// What the driver knows of the network or the device.
    type Health: ?Sized;

    /// Everything that `health` has.
    fn of(health: &Self::Health) -> Self;

    /// What of it is in an entry from the state `before` to the state `after`.
    fn about(&self, before: S, after: S) -> Self;
}

/// What the driver says of a network.
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(in crate::node) struct NetworkEvidence {
    /// The last failure of the task that runs the network, whether or not it is over. It is null when there was none since
    /// the node started, and when the site has the network no longer.
    last_failure: Option<FailureSeen>,
}

/// A failure of the task of a network.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct FailureSeen {
    /// When, by the civil clock, in microseconds since 1970.
    at_utc_us: i64,
    /// What failed: the link, or the driver itself, which panicked.
    #[cfg_attr(test, schemars(extend("enum" = ["link", "panicked"])))]
    kind: &'static str,
    /// The words of the error, in at most 256 bytes. They are text from outside.
    text: String,
}

/// What the driver says of a device.
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub(in crate::node) struct DeviceEvidence {
    /// The last thing that went wrong with a request to the device, whether or not that is over. It is null when nothing did
    /// since the node started, and when the site has the device no longer.
    last_error: Option<ErrorSeen>,
    /// The other device that was found in its place. It is null unless the state before or after is that there is one.
    other_device: Option<OtherDevice>,
}

/// What went wrong with a request.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct ErrorSeen {
    /// When, by the civil clock, in microseconds since 1970.
    at_utc_us: i64,
    /// What, in the words of the driver, in at most 256 bytes. They can quote the device.
    text: String,
}

/// A device that was found in the place of another one.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(schemars::JsonSchema))]
struct OtherDevice {
    /// When it was found, by the civil clock, in microseconds since 1970.
    at_utc_us: i64,
    /// The instance that it gives itself as a BACnet device. It is null when it has not said one.
    bacnet_instance: Option<u32>,
}

impl Evidence<NetworkTold> for NetworkEvidence {
    type Health = NetworkHealth;

    fn of(health: &NetworkHealth) -> Self {
        let last_failure = health.last_failure.as_ref().map(|failure| FailureSeen {
            at_utc_us: utc_us(failure.at),
            kind: match failure.kind {
                FailureKind::Link => "link",
                FailureKind::Panicked => "panicked",
            },
            text: cleaned(&failure.text),
        });
        Self { last_failure }
    }

    fn about(&self, _before: NetworkTold, _after: NetworkTold) -> Self {
        self.clone()
    }
}

impl Evidence<DeviceTold> for DeviceEvidence {
    type Health = DeviceHealth;

    fn of(health: &DeviceHealth) -> Self {
        let last_error = |LastError { at, text }: &LastError| ErrorSeen {
            at_utc_us: utc_us(*at),
            text: cleaned(text),
        };
        let other_device = |Replacement { at, by }: &Replacement| OtherDevice {
            at_utc_us: utc_us(*at),
            bacnet_instance: match by {
                Some(DeviceIdentity::Bacnet(instance)) => Some(*instance),
                _ => None,
            },
        };
        Self {
            last_error: health.last_error.as_ref().map(last_error),
            other_device: health.last_replacement.as_ref().map(other_device),
        }
    }

    /// The driver keeps the last replacement for good, and it says nothing about a trouble of later.
    fn about(&self, before: DeviceTold, after: DeviceTold) -> Self {
        let is_about_it = before == DeviceTold::Replaced || after == DeviceTold::Replaced;
        let mut evidence = self.clone();
        evidence.other_device = evidence.other_device.filter(|_| is_about_it);
        evidence
    }
}

/// What came from outside, in at most [`FieldText::MAX_LEN`] bytes and with nothing in it that cannot be seen.
pub(super) fn cleaned(text: &str) -> String {
    FieldText::new(text).as_str().to_owned()
}

/// The time of day of `at`, in microseconds since 1970.
pub(super) fn utc_us(at: Moment) -> i64 {
    let micros = |time: Duration| i64::try_from(time.as_micros()).unwrap_or(i64::MAX);
    let since = at.civil().duration_since(UNIX_EPOCH);
    since.map_or_else(|before| -micros(before.duration()), micros)
}
