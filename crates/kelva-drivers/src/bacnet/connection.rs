//! One open link to the network, and the calls over it that read the device.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use bacnet_client::client::{BACnetClient, ClientConfig, RequestSettings};
use bacnet_ops::limits::RequestLimits;
use bacnet_ops::{Client, Device, OpsError, PropertyRef};
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::error::{Error, RemoteError};
use kelva_base::clock::Moment;
use tokio::time::timeout;

use super::board::{Board, Call, Target};
use super::settings::Checked;
use super::values::{Identity, flags_of, identity_of, raw_text_of, reading_of, unit_of, value_of};
use crate::contract::{
    CallError, Cause, DownReason, ExchangeId, Operation, Outcome, ProtocolError, RawText, Sample,
    Via,
};

/// How long the old link has to close before it is dropped as it is.
const CLOSING: Duration = Duration::from_secs(1);

/// The most objects and properties that the stack puts in one request. A call that stays within them
/// is one request, so its answer has one time.
const MOST_OBJECTS: usize = 16;
const MOST_PROPERTIES: usize = 32;

/// The most octets that the exchange log keeps of one text.
const LONGEST_RAW_TEXT: usize = 4_096;

/// The most bytes of an error's text that are kept.
const LONGEST_ERROR: usize = 256;

pub(super) struct Connection<T: TransportPort + 'static> {
    pub(super) client: Client<T>,
    pub(super) device: Device<T>,
}

impl<T: TransportPort + 'static> Connection<T> {
    /// Opens the link. Nothing is sent: where the device is, is known from the settings.
    pub(super) async fn open(
        transport: T,
        settings: &Checked,
        limits: Arc<RequestLimits>,
    ) -> Result<Self, OpsError> {
        // A request goes out once. The next regular read is the second try, so that a device that is
        // gone costs no more than one that answers.
        let requests = RequestSettings::new()
            .with_apdu_timeout(settings.limits.request_timeout)
            .with_apdu_retries(0);
        let config = ClientConfig {
            requests,
            ..ClientConfig::default()
        };
        let client = BACnetClient::start(config, transport).await?;
        let instance = settings.identity.instance_number();
        client.add_device(instance, settings.address.mac()).await?;
        let client = Client::new(Arc::new(client), limits);
        let device = client.device(settings.address.clone()).await?;
        Ok(Self { client, device })
    }

    pub(super) async fn close(&self) {
        // A link that does not close in time, or not cleanly, is dropped all the same.
        let _ = timeout(CLOSING, self.client.low_level().stop()).await;
    }

    /// Divides `targets` into calls that each fit in one request, beside the question which device
    /// answers. A device that does not read several things at once gets one point at a time.
    pub(super) fn calls<'a>(&self, targets: &'a [Target]) -> Vec<&'a [Target]> {
        if self.client.refused_rpm(&self.device.address()) {
            return targets.chunks(1).collect();
        }
        let mut calls = Vec::new();
        let (mut begin, mut properties) = (0, 1);
        for (at, target) in targets.iter().enumerate() {
            let more = target.address.wanted().count();
            let is_full = at - begin + 1 >= MOST_OBJECTS || properties + more > MOST_PROPERTIES;
            if is_full {
                calls.push(&targets[begin..at]);
                (begin, properties) = (at, 1);
            }
            properties += more;
        }
        if begin < targets.len() {
            calls.push(&targets[begin..]);
        }
        calls
    }

    /// Reads `targets` in one call, and asks in the same call which device answers.
    pub(super) async fn read(
        &self,
        board: &Board,
        targets: &[Target],
        cause: Cause,
        operation: Operation,
    ) -> Result<Answer, Failed> {
        let identity = board.settings.identity;
        let name = PropertyRef::new(identity, PropertyIdentifier::OBJECT_IDENTIFIER);
        let values = targets.iter().flat_map(|target| target.address.wanted());
        let wanted = std::iter::once(name).chain(values);

        let call = board.begin(Some(board.settings.device), cause, operation);
        let read = call.charge(self.device.read_many(wanted)).await;
        let ended = board.clock.now();
        let fail = |call: Call<'_>, why: Why, text: String| Failed {
            exchange: call.end(ended, why.outcome(), Vec::new()),
            at: ended,
            why,
            text,
        };
        let readings = match read {
            Ok(read) => match read.stopped {
                // What was read before the device fell silent is not kept: the next read is whole.
                Some(error) => return Err(fail(call, Why::of(&error), own_text(&error))),
                None => read.readings,
            },
            Err(error) => return Err(fail(call, Why::of(&error), own_text(&error))),
        };
        match identity_of(identity, &readings) {
            Identity::Confirmed => {}
            Identity::Another => {
                let text = CallError::WrongDevice.to_string();
                return Err(fail(call, Why::WrongDevice, text));
            }
            Identity::Unclear => {
                let text = CallError::Unreadable.to_string();
                return Err(fail(call, Why::Unreadable, text));
            }
            Identity::Withheld(error) => {
                return Err(fail(call, Why::refused(error), own_text(&error)));
            }
        }

        let arrived = call.arrived(ended);
        let mut texts = Vec::new();
        let samples: Vec<_> = targets
            .iter()
            .map(|target| {
                let address = target.address;
                let reading = reading_of(address.0, &readings);
                if let Some(octets) = reading.and_then(raw_text_of) {
                    texts.push(RawText {
                        point: target.point,
                        octets: octets[..octets.len().min(LONGEST_RAW_TEXT)].to_vec(),
                        cut: octets.len() > LONGEST_RAW_TEXT,
                    });
                }
                Sample {
                    point: target.point,
                    value: value_of(address, reading, board.settings.limits.longest_text),
                    unit: unit_of(address, &readings),
                    flags: flags_of(address, &readings),
                    arrived,
                    device_time: None,
                    via: match operation {
                        Operation::ReadNow => Via::CheckRead,
                        _ if target.is_first => Via::FirstRead,
                        _ => Via::Poll,
                    },
                }
            })
            .collect();
        let problems = samples
            .iter()
            .filter(|sample| sample.value.is_err())
            .count();
        let exchange = call.end(ended, answered(problems), texts);
        Ok(Answer {
            exchange,
            at: ended,
            samples,
        })
    }
}

/// What an answered call comes to when so many of the things asked got no value.
pub(super) fn answered(problems: usize) -> Outcome {
    match u32::try_from(problems).unwrap_or(u32::MAX) {
        0 => Outcome::Answered,
        problems => Outcome::AnsweredInPart { problems },
    }
}

/// The samples of one call, in the order of its targets.
pub(super) struct Answer {
    pub(super) exchange: ExchangeId,
    /// When the call ended.
    pub(super) at: Moment,
    pub(super) samples: Vec<Sample>,
}

/// A call that brought nothing usable.
pub(super) struct Failed {
    pub(super) exchange: ExchangeId,
    /// When the call ended.
    pub(super) at: Moment,
    pub(super) why: Why,
    /// The error's own text, bounded and cleaned.
    pub(super) text: String,
}

/// Why a call brought nothing usable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    NoAnswer,
    NoRoute,
    Refused(ProtocolError),
    /// What came cannot be read. The device is at fault, or whoever sent it, and not the link.
    Unreadable,
    WrongDevice,
    /// The link or the client failed. Every other call fails in the same way until both are made
    /// anew.
    Link,
}

impl Why {
    pub(super) fn of(error: &OpsError) -> Self {
        let source = match error {
            OpsError::Unreachable { source, .. } | OpsError::Client(source) => Some(source),
            _ => None,
        };
        let is_without_route = match source {
            Some(Error::NetworkRejected(_)) => true,
            // The node's own network stack gave up on this one address.
            Some(Error::Transport(error)) => error.kind() == io::ErrorKind::HostUnreachable,
            _ => false,
        };
        if error.timed_out() {
            Self::NoAnswer
        } else if is_without_route {
            Self::NoRoute
        } else if let Some(error) = error.remote() {
            Self::refused(error)
        } else if error.failed_locally() || error.unreachable() {
            Self::Link
        } else {
            Self::Unreadable
        }
    }

    pub(super) fn refused(error: RemoteError) -> Self {
        Self::Refused(ProtocolError::Bacnet(error.into()))
    }

    pub(super) const fn outcome(self) -> Outcome {
        match self {
            Self::NoAnswer => Outcome::NoAnswer,
            Self::NoRoute => Outcome::NoRoute,
            Self::Refused(error) => Outcome::Refused(error),
            Self::Unreadable => Outcome::Unreadable,
            Self::WrongDevice => Outcome::WrongDevice,
            Self::Link => Outcome::LinkFailed,
        }
    }

    /// Why the points of the device are down after so many of these in a row.
    pub(super) const fn down(self, missed: u32) -> DownReason {
        match self {
            Self::NoAnswer => DownReason::NoAnswer { missed },
            Self::NoRoute => DownReason::NoRoute,
            Self::Refused(_) => DownReason::Refused { missed },
            Self::Unreadable => DownReason::Unreadable { missed },
            Self::WrongDevice => DownReason::Replaced,
            Self::Link => DownReason::DriverFailed,
        }
    }
}

impl From<Why> for CallError {
    fn from(why: Why) -> Self {
        match why {
            Why::NoAnswer => Self::NoAnswer,
            Why::NoRoute => Self::NoRoute,
            Why::Refused(error) => Self::Refused(error),
            Why::Unreadable => Self::Unreadable,
            Why::WrongDevice => Self::WrongDevice,
            Why::Link => Self::LinkFailed,
        }
    }
}

/// An error's text on one line and of a bounded length.
pub(super) fn own_text(error: &dyn std::fmt::Display) -> String {
    let text = error.to_string();
    let end = text.floor_char_boundary(LONGEST_ERROR);
    let is_control = |ch: char| ch.is_control();
    text[..end].replace(is_control, "\u{FFFD}")
}

#[cfg(test)]
mod tests {
    use bacnet_types::error::Refusal;

    use super::*;

    #[test]
    fn only_a_failure_of_this_side_counts_as_one_of_the_link() {
        let transport = |kind| OpsError::Client(Error::Transport(io::Error::from(kind)));
        for (error, why) in [
            (transport(io::ErrorKind::NetworkDown), Why::Link),
            (transport(io::ErrorKind::HostUnreachable), Why::NoRoute),
            (
                OpsError::Client(Error::InvalidConfig(Refusal::new("stopped"))),
                Why::Link,
            ),
            (
                OpsError::Client(Error::decoding(0, "not a tag")),
                Why::Unreadable,
            ),
        ] {
            assert_eq!(Why::of(&error), why, "{error:?}");
        }
    }

    #[test]
    fn an_error_is_one_short_line() {
        assert_eq!(own_text(&"a\u{1b}[2J\nb"), "a\u{FFFD}[2J\u{FFFD}b");
        let long = own_text(&"\u{20AC}".repeat(200));
        assert!(long.len() <= LONGEST_ERROR && long.starts_with('\u{20AC}'));
    }
}
