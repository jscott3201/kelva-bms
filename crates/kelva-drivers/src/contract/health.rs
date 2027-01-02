//! How a network, its devices and the collection of its points are.

use std::time::Duration;

use kelva_base::clock::Moment;
use kelva_base::id::{DeviceId, NetworkId};

use super::address::DeviceIdentity;
use super::exchange::{Cause, ExchangeId};

/// How one network is, from the start of its driver on.
#[derive(Clone, Debug, PartialEq)]
pub struct NetworkHealth {
    /// The network.
    pub network: NetworkId,
    /// What it does now.
    pub state: NetworkState,
    /// Since when.
    pub since: Moment,
    /// How often its state has changed since the driver started. Whoever looks only now and then learns from it
    /// what came and went in between.
    pub changes: u64,
    /// How often the driver's task failed and was started again.
    pub restarts: u64,
    /// How often the driver closed its link and opened it again because a device stayed silent. It
    /// does that now and then in case the fault is the link's own. It is no failure, and no restart.
    pub reopened: u64,
    /// The last failure of the driver's task, if it had any.
    pub last_failure: Option<Failure>,
    /// What the requests cost, by their cause.
    pub usage: Usage,
    /// Regular reads that began late because the one before took too long. The plan does not fit in
    /// the request limits, or the device is too slow for it.
    pub late_polls: u64,
    /// Updates that were dropped unread because their point had a newer sample: the reader of the
    /// stream is too slow. The values that reach it are the latest.
    pub superseded: u64,
    /// Requests that the exchange log has no record of, because too many records waited to be written into it.
    /// The records of the calls are all there, and [`usage`](Self::usage) counts these requests
    /// too, but for the question for the number of the node's own network, which it never counts.
    pub unrecorded: u64,
    /// The devices of the network.
    pub devices: Vec<DeviceHealth>,
}

/// The health of a network as its driver has left it for whoever may [not wait for it](super::ReadHalf::health_copy).
#[derive(Clone, Debug, PartialEq)]
pub struct HealthCopy {
    /// How the network was then.
    pub health: NetworkHealth,
    /// When that was.
    pub at: Moment,
}

/// What a network does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkState {
    /// The driver opens its link.
    Starting,
    /// The link is open and every device that was asked answers.
    Up,
    /// The link is open, and a device is lost or the regular reads run late.
    Degraded,
    /// The driver's task failed. Nothing is read until it starts again.
    Down {
        /// How long it waits before the next start, counted from [`NetworkHealth::since`].
        next_start: Duration,
    },
    /// The driver was stopped and does not start again.
    Stopped,
}

/// Why the driver's task ended before it was told to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// When.
    pub at: Moment,
    /// What kind of failure it was.
    pub kind: FailureKind,
    /// The error's own text, at most [`Failure::MAX_TEXT`] bytes of it. It is for an engineer, and
    /// may quote what the operating system said.
    pub text: String,
}

impl Failure {
    /// The most bytes of an error's text that are kept.
    pub const MAX_TEXT: usize = 256;
}

/// What kind of failure ended the driver's task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// The link did not open, or stopped working: the socket failed, or a cable is out.
    Link,
    /// The driver has a defect and panicked.
    Panicked,
}

/// What the requests of a network cost since its driver started, by [`Cause`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// For [`Cause::Collection`].
    pub collection: Spent,
    /// For [`Cause::CommandAuthority`].
    pub command_authority: Spent,
    /// For [`Cause::Diagnose`], whoever it was.
    pub diagnose: Spent,
}

impl Usage {
    /// The account that `cause` is charged to.
    pub(crate) const fn of(&mut self, cause: Cause) -> &mut Spent {
        match cause {
            Cause::Collection => &mut self.collection,
            Cause::CommandAuthority => &mut self.command_authority,
            Cause::Diagnose { .. } => &mut self.diagnose,
        }
    }
}

/// One account of requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    /// The calls of the driver. Each has one record in the exchange log.
    pub exchanges: u64,
    /// The requests sent.
    pub requests: u64,
    /// How long they waited for the request limits, all together.
    pub waited: Duration,
}

/// How one device is.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceHealth {
    /// The device.
    pub device: DeviceId,
    /// Which device was configured, by the name that it gives itself. `None` in a protocol whose
    /// devices have no name.
    pub identity: Option<DeviceIdentity>,
    /// Whether it answers.
    pub state: DeviceState,
    /// Since when.
    pub since: Moment,
    /// How often its state has changed since the driver started, as in [`NetworkHealth::changes`].
    pub changes: u64,
    /// When its last answer arrived, if it ever gave one since the driver started.
    pub last_answer: Option<Moment>,
    /// How many regular reads in a row it has left unanswered, until its next answer to any of them.
    /// Some may be the fault of the points that were asked for: the driver asks for one more point
    /// before it takes the device for lost.
    pub missed: u32,
    /// The last thing that went wrong with a request to it.
    pub last_error: Option<LastError>,
    /// How often another device was found in its place since the driver started. It counts once
    /// until this device answers again.
    pub replacements: u64,
    /// The last time that another device was found in its place, if ever.
    pub last_replacement: Option<Replacement>,
    /// How many of its points are collected.
    pub points: usize,
    /// How many of those are down now. While the device is online, they are the ones for which it
    /// gives no usable answer.
    pub points_down: usize,
}

/// Another device that was found in the place of one that was configured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replacement {
    /// When.
    pub at: Moment,
    /// What the other device calls itself. `None` until it said so.
    pub by: Option<DeviceIdentity>,
}

/// Whether a device answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceState {
    /// Nothing was asked of it since the driver last started, and it is not known to be replaced.
    NotAsked,
    /// It answers, or it has not yet missed as many requests as make it offline.
    Online,
    /// It does not answer. Its points are down, and the driver asks now and then whether it is back.
    Offline,
    /// Another device answered at its address, to a regular read or to any other call. Its points are
    /// down, and no write of anybody goes to the address. It lasts until the configured device itself
    /// answers a regular read there again, also when the other one falls silent, when the link is opened
    /// anew, and when the driver fails and starts again. There is no call yet by which a person confirms
    /// the new device. Whoever writes asks [`may_write`](super::WriteHalf::may_write) and does not read
    /// this.
    Replaced,
}

/// The last thing that went wrong with a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastError {
    /// When.
    pub at: Moment,
    /// What, in the driver's words.
    pub text: String,
}

/// How one point is collected, and why in that way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionState {
    /// How its values come.
    pub collected: Collected,
    /// The number of the last exchange that was about the point, if there was one.
    pub last_exchange: Option<ExchangeId>,
}

/// How the values of a point come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Collected {
    /// Its collection began, and nothing came yet.
    Waiting,
    /// The device sends them under a subscription.
    Subscribed,
    /// The driver asks for them regularly, for this reason.
    Polled(Reason),
    /// None come, for this reason.
    NotCollected(Reason),
}

/// Why a point is collected as it is. The list is closed and the same for every protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// The device refused: a subscription, or every read.
    Refused,
    /// The driver or the point is set to ask and not to subscribe.
    PollOnly,
    /// The device gives no answer that can be read, or the node cannot reach it.
    NoAnswer,
    /// The device has no room for another subscription.
    TableFull,
    /// The subscription ran out and was not renewed in time.
    LeaseLapsed,
    /// There is no route to the device.
    NoRoute,
    /// The device is at another address now.
    Moved,
    /// Another device answered at the address, and the one configured has not answered since.
    Replaced,
    /// The server ended the watch that the points were on.
    LeaseLost,
    /// The protocol knows no subscriptions.
    AlwaysPolled,
}
