//! One open link to the network, and the calls over it that read the device.

use std::future::ready;
use std::io;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bacnet_client::client::{
    BACnetClient, ClientConfig, ClientOptions, ReceiveEnd, RequestSettings,
};
use bacnet_ops::limits::RequestLimits;
use bacnet_ops::limits::records::caller_records;
use bacnet_ops::{Client, Device, OpsError, PropertyError, PropertyRef, Reading};
use bacnet_transport::port::TransportPort;
use bacnet_types::enums::PropertyIdentifier;
use bacnet_types::error::{Error, RemoteError};
use bacnet_types::primitives::ObjectIdentifier;
use kelva_base::clock::{Clock, Moment};
use tokio::time::timeout;

use super::board::{Board, Call, Mark, Place, Sink, Target};
use super::gate::Gate;
use super::listening::Listening;
use super::values::{
    Identity, any_device, flags_of, identity_of, instance_of, raw_text_of, reading_of, unit_of,
    value_of,
};
use crate::contract::{
    CallError, DownReason, ExchangeId, Operation, Outcome, ProtocolError, RawText, ReadProblem,
    Sample, Via,
};

/// How long the old link has to close before it is dropped as it is.
pub(super) const CLOSING: Duration = Duration::from_secs(1);

/// How long a new link has to open. For the interface 0.0.0.0 the stack asks the operating system for the addresses of the
/// machine, on a thread that may block, and nobody can say how long that takes. A link that is given up then leaves the
/// thread behind until it has its answer. For any other interface there is no such thread, and the configuration of the
/// node refuses 0.0.0.0.
pub(super) const OPENING: Duration = Duration::from_secs(10);

/// The most properties that the stack puts in one request, and the most points that fit in one: it
/// takes 16 objects, and one of them is the device itself. A call that stays within them is one
/// request, so its answer has one time.
const MOST_PROPERTIES: usize = 32;
pub(super) const MOST_POINTS: usize = 15;

/// The most points of one call to a device that reads one property at a time. The question which
/// device answers is asked twice for all of them, first and last. The more there are, the older their
/// values look, because all get the time at which the call began.
const MOST_ONE_BY_ONE: usize = 4;

/// How many segment timeouts the stack waits for the next part of an answer.
const SEGMENT_WAITS: u32 = 4;

/// The most octets that the exchange log keeps of one text.
const LONGEST_RAW_TEXT: usize = 4_096;

/// The most bytes of an error's text that are kept.
const LONGEST_ERROR: usize = 256;

pub(super) struct Connection<T: TransportPort + 'static> {
    pub(super) client: Client<Listening<T>>,
    pub(super) device: Device<Listening<T>>,
    /// What lets a request out that writes.
    pub(super) gate: Arc<Gate>,
    identity: ObjectIdentifier,
    /// A question for a few properties at once took several requests, whatever the reason.
    takes_several: AtomicBool,
}

/// Notes whether one question took several requests. It does so when it is dropped, because a question that
/// takes several may be given up before its end.
struct Count<'a> {
    call: &'a Call<'a>,
    /// The requests of the call before the question.
    before: u32,
    takes_several: &'a AtomicBool,
}

impl Drop for Count<'_> {
    fn drop(&mut self) {
        if self.call.requests() > self.before + 1 {
            self.takes_several.store(true, Ordering::Relaxed);
        }
    }
}

/// What was read with one property last.
pub(super) struct Dated {
    pub(super) readings: Vec<Reading>,
    /// A moment before the last property was asked for. What it says was so at some time after that.
    pub(super) asked: Moment,
}

/// Points and what is read for them in one call.
struct Draft {
    targets: Vec<Target>,
    wanted: Vec<PropertyRef>,
}

impl Draft {
    /// Whether `more` can be read in the same call. Two elements of one array cannot: the stack
    /// tells the parts of an answer apart by object and property and not by index, so a device that
    /// leaves one out could give its place to the other.
    fn takes(&self, more: &[PropertyRef]) -> bool {
        let clashes = |one: &PropertyRef| {
            more.iter().any(|other| {
                other.object == one.object
                    && other.property == one.property
                    && other.index != one.index
            })
        };
        self.wanted.len() + more.len() < MOST_PROPERTIES && !self.wanted.iter().any(clashes)
    }
}

/// Divides `targets` into calls of at most `most_points`, each of which fits in one request beside
/// the question which device answers. Each call holds its targets in the order given.
fn divided(targets: &[Target], most_points: usize) -> Vec<Vec<Target>> {
    let mut calls: Vec<Draft> = Vec::new();
    for &target in targets {
        let wanted: Vec<_> = target.address.wanted().collect();
        let open = calls
            .iter_mut()
            .find(|call| call.targets.len() < most_points && call.takes(&wanted));
        if let Some(call) = open {
            call.targets.push(target);
            call.wanted.extend(wanted);
        } else {
            let targets = vec![target];
            calls.push(Draft { targets, wanted });
        }
    }
    calls.into_iter().map(|call| call.targets).collect()
}

impl<T: TransportPort + 'static> Connection<T> {
    /// Opens the link of `board`, which gets a record of each request over it. Nothing is sent: where the device is, is
    /// known from the settings.
    pub(super) async fn open(
        transport: T,
        board: &Board,
        limits: Arc<RequestLimits>,
    ) -> Result<Self, OpsError> {
        let settings = &board.settings;
        let timeout = settings.limits.request_timeout;
        // The stack takes whole milliseconds.
        let segment_timeout = (timeout / SEGMENT_WAITS).as_millis();
        let segment_timeout = u64::try_from(segment_timeout).unwrap_or(u64::MAX);
        // A request goes out once. The next regular read is the second try, so that a device that is
        // gone costs no more than one that answers.
        let requests = RequestSettings::new()
            .with_apdu_timeout(timeout)
            .with_segment_timeout(Duration::from_millis(segment_timeout))
            .with_apdu_retries(0);
        let config = ClientConfig {
            requests,
            ..ClientConfig::default()
        };
        let gate = Arc::new(Gate::default());
        let transport = Listening::new(transport, Arc::clone(&gate));
        let sink = Sink::new(Arc::clone(&board.requests), Arc::clone(&gate));
        let options = ClientOptions::default().with_request_records(caller_records(Arc::new(sink)));
        let client = BACnetClient::start_with_options(config, transport, options).await?;
        let identity = settings.identity;
        let instance = identity.instance_number();
        client.add_device(instance, settings.address.mac()).await?;
        let client = Client::new(Arc::new(client), limits);
        let device = client.device(settings.address.clone()).await?;
        Ok(Self {
            client,
            device,
            gate,
            identity,
            takes_several: AtomicBool::new(false),
        })
    }

    pub(super) async fn close(&self) {
        // A link that does not close in time, or not cleanly, is dropped all the same.
        let _ = timeout(CLOSING, self.client.low_level().stop()).await;
    }

    /// Why a call failed.
    ///
    /// The stack sends nothing to a device that announced that it can take nothing. Anyone on the network
    /// can announce that in its name. While the stack has an entry for the device it does not believe it.
    /// But it lets an entry go when the device has said nothing for ten minutes, also the one that was made
    /// when the link was opened, and then the next announcement stands. So the device is entered again here,
    /// and the next request goes out. This can go when the stack keeps an entry that it was given.
    pub(super) async fn why(&self, error: &OpsError) -> Why {
        if is_unsendable(error) {
            let address = self.device.address();
            let known = self.client.low_level();
            // It does not fail for want of room: the announcement has the entry of this address, and gives it up.
            let instance = self.identity.instance_number();
            let _ = known.add_device(instance, address.mac()).await;
        }
        Why::of(error)
    }

    /// Divides `targets` into calls of at most `most_points`. A device that does not read several
    /// things at once gets a few points at a time.
    pub(super) fn calls(&self, targets: &[Target], most_points: usize) -> Vec<Vec<Target>> {
        let most_points = if self.client.refused_rpm(&self.device.address()) {
            most_points.min(MOST_ONE_BY_ONE)
        } else {
            most_points
        };
        divided(targets, most_points)
    }

    /// Reads `wanted` as a part of `call`, and asks before it which device answers. When that took more
    /// than one request it asks again after it, because another device may have come in between: what was
    /// read is given only if the configured one was there at the beginning and at the end. `any` is asked
    /// for too, as the name of a device that is not the one configured.
    ///
    /// # Errors
    ///
    /// Why nothing of it can be used, and the error's own text.
    pub(super) async fn ask(
        &self,
        call: &Call<'_>,
        any: Option<PropertyRef>,
        wanted: impl Iterator<Item = PropertyRef>,
    ) -> Result<Vec<Reading>, (Why, String)> {
        let name = self.name();
        let wanted = std::iter::once(name).chain(any).chain(wanted).collect();
        let before = call.requests();
        let readings = self.request(call, wanted).await?;
        self.is_configured(any, &readings)?;
        if call.requests() > before + 1 {
            let last = self.request(call, vec![name]).await?;
            self.is_configured(None, &last)?;
        }
        Ok(readings)
    }

    /// The property by which the device says who it is.
    fn name(&self) -> PropertyRef {
        PropertyRef::new(self.identity, PropertyIdentifier::OBJECT_IDENTIFIER)
    }

    /// Reads `wanted` and then `last` as a part of `call`, from the configured device as [`ask`](Self::ask)
    /// does.
    ///
    /// That is one request if the device can answer it. If it takes several, `last` is the last of them
    /// but for the question who answered, and both of these are requests of their own. So the answer to
    /// `last` is as young as it can be, and the moment before which it was not asked for is known.
    ///
    /// # Errors
    ///
    /// As [`ask`](Self::ask).
    pub(super) async fn ask_with_last(
        &self,
        clock: &Clock,
        call: &Call<'_>,
        wanted: Vec<PropertyRef>,
        last: PropertyRef,
    ) -> Result<Dated, (Why, String)> {
        let takes_several = self.takes_several.load(Ordering::Relaxed)
            || self.client.refused_rpm(&self.device.address());
        if !takes_several {
            let asked = clock.now();
            let _count = Count {
                before: call.requests(),
                call,
                takes_several: &self.takes_several,
            };
            let wanted = wanted.into_iter().chain([last]);
            let readings = self.ask(call, None, wanted).await?;
            return Ok(Dated { readings, asked });
        }
        let name = self.name();
        let wanted = std::iter::once(name).chain(wanted).collect();
        let mut readings = self.request(call, wanted).await?;
        self.is_configured(None, &readings)?;
        let asked = clock.now();
        readings.push(self.one(call, last).await?);
        let closing = self.one(call, name).await?;
        self.is_configured(None, &[closing])?;
        Ok(Dated { readings, asked })
    }

    /// What `part` gives, or how the link ended when it hears nothing any more.
    ///
    /// The stack notes the end first and fails the requests after it, so that the driver can see the one before the
    /// other, on another thread. So `part` is looked at once more then, and what it has brought by now counts.
    pub(super) async fn while_it_hears<F: Future>(&self, part: F) -> Result<F::Output, ReceiveEnd> {
        let mut part = pin!(part);
        tokio::select! {
            biased;
            done = &mut part => Ok(done),
            end = self.client.receive_ended() => tokio::select! {
                biased;
                done = part => Ok(done),
                () = ready(()) => Err(end),
            },
        }
    }

    /// Runs `part` of `call`, and ends it when the link hears nothing any more.
    ///
    /// The stack fails what it has sent then. But what waits for the pace of the network, or for another request to
    /// the device, goes on to wait, and would hear of it only after that. So every part that waits for the device is
    /// run here.
    ///
    /// # Errors
    ///
    /// Those of `part`, and [`Error::ReceiveEnded`] when it was ended here. That says that a request had gone out,
    /// because one may have: nobody knows it here.
    pub(super) fn charge<'a, V: 'a>(
        &'a self,
        call: &'a Call<'_>,
        part: impl Future<Output = Result<V, OpsError>> + 'a,
    ) -> impl Future<Output = Result<V, OpsError>> + 'a {
        // The stack's futures are large, and each layer that holds one has it twice. So it has a place of its own.
        let part = Box::pin(part);
        async move {
            let cut_off = OpsError::Client(Error::ReceiveEnded { sent: true });
            let done = self.while_it_hears(call.charge(part)).await;
            done.unwrap_or(Err(cut_off))
        }
    }

    /// Reads one property in one request of its own. What the device says instead of the value is in the
    /// reading.
    ///
    /// # Errors
    ///
    /// As [`ask`](Self::ask), but nothing is asked of who answers.
    pub(super) async fn one(
        &self,
        call: &Call<'_>,
        wanted: PropertyRef,
    ) -> Result<Reading, (Why, String)> {
        let value = match self.charge(call, self.device.read(wanted)).await {
            Ok(value) => Ok(value),
            Err(error) => match error.remote() {
                Some(refused) => Err(PropertyError::Remote(refused)),
                None => return Err((self.why(&error).await, own_text(&error))),
            },
        };
        Ok(Reading {
            object: wanted.object,
            property: wanted.property,
            index: wanted.index,
            value,
        })
    }

    async fn request(
        &self,
        call: &Call<'_>,
        wanted: Vec<PropertyRef>,
    ) -> Result<Vec<Reading>, (Why, String)> {
        // What was read before the device fell silent is not kept: the next read is whole.
        let error = match self.charge(call, self.device.read_many(wanted)).await {
            Ok(read) => match read.stopped {
                None => return Ok(read.readings),
                Some(error) => error,
            },
            Err(error) => error,
        };
        Err((self.why(&error).await, own_text(&error)))
    }

    /// Whether `readings` are of the configured device, by the name that it gives itself there.
    fn is_configured(
        &self,
        any: Option<PropertyRef>,
        readings: &[Reading],
    ) -> Result<(), (Why, String)> {
        match identity_of(self.identity, readings) {
            Identity::Confirmed => Ok(()),
            Identity::Another { instance } => {
                let instance = instance.or_else(|| instance_of(any?, readings));
                let text = CallError::WrongDevice.to_string();
                Err((Why::WrongDevice { instance }, text))
            }
            Identity::Unclear => Err((Why::Unreadable, CallError::Unreadable.to_string())),
            Identity::Withheld(error) => Err((Why::refused(error), own_text(&error))),
        }
    }

    /// Reads `targets` in one call, and asks in the same call which device answers.
    pub(super) async fn read(
        &self,
        board: &Board,
        call: Call<'_>,
        targets: &[Target],
    ) -> Result<Answer, Failed> {
        let limits = &board.settings.limits;
        let began = call.began.place;
        // Whatever device there is answers to this one.
        let any = board.has_unnamed_replacement().then(any_device).flatten();
        let values = targets.iter().flat_map(|target| target.address.wanted());
        let read = timeout(limits.longest_call, self.ask(&call, any, values)).await;
        let ended = board.mark();
        let took_too_long = |_| Err((Why::NoAnswer, CallError::TookTooLong.to_string()));
        let readings = match read.unwrap_or_else(took_too_long) {
            Ok(readings) => readings,
            Err((why, text)) => {
                return Err(Failed {
                    exchange: call.end(ended.at, why.outcome(), Vec::new()),
                    began,
                    ended,
                    why,
                    text,
                });
            }
        };

        let arrived = call.arrived(ended.at, limits.request_timeout);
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
                let value = value_of(address, reading, limits.longest_text);
                Sample {
                    point: target.point,
                    unit: unit_of(address, &value, &readings),
                    value,
                    flags: flags_of(address, &readings),
                    arrived,
                    device_time: None,
                    via: match call.operation {
                        Operation::ReadNow => Via::CheckRead,
                        _ if target.is_first => Via::FirstRead,
                        _ => Via::Poll,
                    },
                }
            })
            .collect();
        let has_problem = |sample: &&Sample| {
            let unit = sample.unit.as_ref().err();
            sample.value.is_err() || unit.is_some_and(|problem| *problem != ReadProblem::NotAsked)
        };
        let problems = samples.iter().filter(has_problem).count();
        let exchange = call.end(ended.at, answered(problems), texts);
        Ok(Answer {
            exchange,
            began,
            ended,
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
    pub(super) began: Place,
    pub(super) ended: Mark,
    pub(super) samples: Vec<Sample>,
}

/// A call that brought nothing usable.
pub(super) struct Failed {
    pub(super) exchange: ExchangeId,
    pub(super) began: Place,
    pub(super) ended: Mark,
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
    /// What came cannot be read, or what the device says of itself leaves no way to ask it. The
    /// device is at fault, or whoever sent it, and not the link.
    Unreadable,
    /// Another device answered, with this instance if it said so.
    WrongDevice {
        instance: Option<u32>,
    },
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
        } else if is_unsendable(error) {
            Self::Unreadable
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
            Self::WrongDevice { .. } => Outcome::WrongDevice,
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
            Self::WrongDevice { .. } => DownReason::Replaced,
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
            Why::WrongDevice { .. } => Self::WrongDevice,
            Why::Link => Self::LinkFailed,
        }
    }
}

/// Whether the client refused this one request for what is in it, or for what the device announced
/// that it can take. The link is whole, and another request may pass.
const fn is_unsendable(error: &OpsError) -> bool {
    matches!(
        error,
        OpsError::Client(Error::InvalidConfig(_) | Error::InvalidArgument(_) | Error::Encode(_))
    )
}

/// What the failure of the network says when the receive side of its link has ended.
///
/// Whatever the reason is, it is a failure while the driver collects, because the driver has not closed the link
/// then. That holds for an end that somebody asked for too: a link that fails and is stopped a moment later can
/// read so.
pub(super) fn no_longer_receives(end: ReceiveEnd) -> String {
    let reason = match end {
        ReceiveEnd::Stopped => "the client was stopped",
        ReceiveEnd::NodeStopped => "the node of the client was stopped",
        ReceiveEnd::LinkStopped => "its transport was closed on purpose",
        ReceiveEnd::LinkClosed => "its transport stopped receiving by itself",
        ReceiveEnd::TaskEnded => "the task that takes what it receives has ended",
        _ => "the reason is not known here",
    };
    format!("the link no longer receives: {reason}")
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
    use std::future::poll_fn;
    use std::mem;
    use std::task::Poll;
    use std::time::UNIX_EPOCH;

    use bacnet_types::error::{Lifecycle, Refusal};
    use kelva_base::clock::SimulatedClock;
    use kelva_bench_device::InMemoryLink;

    use super::super::board::tests::board;
    use super::*;
    use crate::contract::{Cause, Operation};

    /// On another thread the link may end, and a part come to its end, after the driver looked at the part. This one
    /// has nothing at the first look and its answer at the second, and the link has ended before both.
    #[tokio::test]
    async fn an_answer_that_came_by_the_end_of_the_link_counts() {
        let board = board(&SimulatedClock::starting_at(UNIX_EPOCH));
        let link = InMemoryLink::new();
        let limits = Arc::new(RequestLimits::new(1));
        let connection = Connection::open(link.node_port(), &board, limits);
        let connection = connection.await.unwrap();
        link.end_receiving();
        let end = connection.client.receive_ended().await;
        let at_the_second_look = |answer: Option<u8>| {
            let mut is_first = true;
            poll_fn(move |_| match answer {
                Some(answer) if !mem::replace(&mut is_first, false) => Poll::Ready(answer),
                _ => Poll::Pending,
            })
        };
        // So often, because a look in any order would pass now and then.
        for answer in [Some(7), None].repeat(20) {
            let read = connection.while_it_hears(at_the_second_look(answer));
            assert_eq!(read.await, answer.ok_or(end));
            let call = board.begin(None, Cause::Collection, Operation::Poll);
            let part = async { Ok(at_the_second_look(answer).await) };
            let charged = connection.charge(&call, part).await;
            assert_eq!(
                charged.map_err(|error| Why::of(&error)),
                answer.ok_or(Why::Link)
            );
        }
    }

    #[test]
    fn only_a_failure_of_this_side_counts_as_one_of_the_link() {
        let transport = |kind| OpsError::Client(Error::Transport(io::Error::from(kind)));
        for (error, why) in [
            (transport(io::ErrorKind::NetworkDown), Why::Link),
            (transport(io::ErrorKind::HostUnreachable), Why::NoRoute),
            (
                OpsError::Client(Error::State(Lifecycle::Closed, Refusal::new("stopped"))),
                Why::Link,
            ),
            (
                OpsError::Client(Error::ReceiveEnded { sent: true }),
                Why::Link,
            ),
            (
                OpsError::Client(Error::ReceiveEnded { sent: false }),
                Why::Link,
            ),
            (
                OpsError::Client(Error::RequestCutOff { sent: true }),
                Why::Link,
            ),
            (
                OpsError::Client(Error::RequestCutOff { sent: false }),
                Why::Link,
            ),
            (
                OpsError::Client(Error::InvalidConfig(Refusal::new("takes 0 octets"))),
                Why::Unreadable,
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
    fn a_link_that_hears_nothing_any_more_says_why() {
        for (end, reason) in [
            (ReceiveEnd::Stopped, "the client was stopped"),
            (
                ReceiveEnd::NodeStopped,
                "the node of the client was stopped",
            ),
            (
                ReceiveEnd::LinkStopped,
                "its transport was closed on purpose",
            ),
            (
                ReceiveEnd::LinkClosed,
                "its transport stopped receiving by itself",
            ),
            (
                ReceiveEnd::TaskEnded,
                "the task that takes what it receives has ended",
            ),
        ] {
            let text = format!("the link no longer receives: {reason}");
            assert_eq!(no_longer_receives(end), text);
            assert_eq!(own_text(&text), text, "it is not cut");
        }
    }

    #[test]
    fn an_error_is_one_short_line() {
        assert_eq!(own_text(&"a\u{1b}[2J\nb"), "a\u{FFFD}[2J\u{FFFD}b");
        let long = own_text(&"\u{20AC}".repeat(200));
        assert!(long.len() <= LONGEST_ERROR && long.starts_with('\u{20AC}'));
    }
}
