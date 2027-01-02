//! One record for each request, made by the stack as it ends.
//!
//! The stack calls the [`Sink`] in the task of the request, or where the request is dropped. So nothing here waits, takes the
//! lock of the board or panics: the sink reads the node's clock, finds out whose the request was, notes what it says of
//! the device for a watch hub, and puts the record into the queue of the log.
//!
//! Whose a request is, its account says first. One of a call belongs to that call. One of a watch hub is collection,
//! whatever the stack says of its origin: the hub's first reads and its subscriptions count as calls there. One without an
//! account is the stack's own.
//!
//! # What has no record
//!
//! The stack makes none of what its own tasks send with no caller: the router and routing-table queries, the check of a
//! routed path, and the question for the network's number outside of a call. Nor of a request that it refused before
//! it had a destination, of one that was given up while it waited for the request limits, of a question to a whole
//! network that was given up while the link still sent it, and of one whose task panics. The record of the call is written in each of these cases.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bacnet_npdu::NetworkMessageType;
use bacnet_ops::DeviceAddress;
use bacnet_ops::limits::Account;
use bacnet_ops::limits::records::{
    self as stack, AbortedBy, CallerRecord, CallerSink, FailureCause,
};
use bacnet_types::enums::ConfirmedServiceChoice;
use bacnet_types::error::RemoteError;
use kelva_base::clock::{Clock, Moment};
use kelva_base::id::DeviceId;

use super::signs::Signs;
use crate::bacnet::gate::Gate;
use crate::contract::{
    Asker, CallId, Cause, Covers, Ended, ExchangeLog, Operation, Origin, Outcome, ProtocolError,
    Service, Wire,
};

/// Who asks now, and where the records of the requests go.
pub(in crate::bacnet) struct Requests {
    clock: Clock,
    log: Arc<ExchangeLog>,
    /// The device of the network, and where it is.
    device: (DeviceAddress, DeviceId),
    /// Everybody who has an account with the stack. They are few. The accounts are kept here, so that none that comes
    /// later can have the address of one that is still asked for. Nobody does anything else while he has the lock.
    accounts: Mutex<Vec<(Arc<Account>, Holder)>>,
    last_call: AtomicU64,
}

/// Who an account belongs to.
#[derive(Clone)]
enum Holder {
    Call(Who),
    /// A watch hub, with its signs of this device.
    Hub(DeviceId, Arc<Signs>),
}

/// What the records of a call's requests have from the call.
#[derive(Clone, Copy)]
pub(super) struct Who {
    pub(super) call: CallId,
    pub(super) device: Option<DeviceId>,
    pub(super) cause: Cause,
    pub(super) operation: Operation,
    pub(super) began: Moment,
}

/// What the stack says of a request that ended, in the words of the driver.
struct Heard {
    account: Option<Arc<Account>>,
    origin: Origin,
    /// The device that it went to, if the driver knows one there.
    device: Option<DeviceId>,
    /// From its call to its end, with every wait.
    took: Duration,
    /// When it ended, by the stack's clock.
    at: Instant,
    /// Whether it was a ReadProperty.
    reads_one: bool,
    outcome: Outcome,
    wire: Wire,
}

impl Requests {
    pub(super) fn new(
        clock: Clock,
        log: Arc<ExchangeLog>,
        device: (DeviceAddress, DeviceId),
    ) -> Self {
        Self {
            clock,
            log,
            device,
            accounts: Mutex::default(),
            last_call: AtomicU64::new(0),
        }
    }

    /// The number of a call that begins.
    pub(super) fn next_call(&self) -> CallId {
        CallId::new(self.last_call.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// From now on what goes on `account` belongs to this call.
    pub(super) fn call_began(&self, account: &Arc<Account>, who: Who) {
        let holder = Holder::Call(who);
        self.accounts().push((Arc::clone(account), holder));
    }

    /// Nothing more goes on `account`.
    pub(super) fn ended(&self, account: &Arc<Account>) {
        self.accounts()
            .retain(|(one, _)| !Arc::ptr_eq(one, account));
    }

    /// From now on what goes on `account` is collection by a watch hub, which notes its signs of `device` in what this
    /// gives. A hub that asks several devices is told here for each of them.
    ///
    /// The stack renews a hub's subscriptions in a task of its own, on no account. So a renewal is the stack's own here,
    /// and gives no sign.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "only the collection on the watch hub has one")
    )]
    pub(in crate::bacnet) fn hub_began(
        &self,
        account: &Arc<Account>,
        device: DeviceId,
    ) -> Arc<Signs> {
        let signs = Signs::new();
        let holder = Holder::Hub(device, Arc::clone(&signs));
        self.accounts().push((Arc::clone(account), holder));
        signs
    }

    /// Whose the account of a request is that went to `device`.
    fn holder_of(&self, account: &Arc<Account>, device: Option<DeviceId>) -> Option<Holder> {
        let accounts = self.accounts();
        let mut its_own = accounts.iter().filter(|(one, _)| Arc::ptr_eq(one, account));
        let holder = its_own.find(|(_, holder)| match holder {
            Holder::Call(_) => true,
            Holder::Hub(of, _) => Some(*of) == device,
        });
        holder.map(|(_, holder)| holder.clone())
    }

    fn heard(&self, heard: Heard) {
        let ended = self.clock.now();
        let account = heard.account.as_ref();
        let who = match account.and_then(|account| self.holder_of(account, heard.device)) {
            Some(Holder::Call(who)) => Some(who),
            Some(Holder::Hub(_, signs)) => {
                signs.note(heard.at, heard.outcome, heard.reads_one);
                None
            }
            None => None,
        };
        let began = ended.before(heard.took);
        // If a call had several requests under way at once, the stack would give the first that ends the waits of them
        // all, and the others none of theirs. No call does that today.
        let call_began = who.map(|who| who.began);
        let later = call_began.filter(|call| call.monotonic() > began.monotonic());
        let by = who.map_or(Asker::Stack(heard.origin), |who| Asker::Call(who.call));
        self.log.queue(Ended {
            covers: Covers::Request { by },
            device: who.map_or(heard.device, |who| who.device),
            cause: who.map_or(Cause::Collection, |who| who.cause),
            operation: who.map(|who| who.operation),
            began: later.unwrap_or(began),
            ended,
            outcome: heard.outcome,
            wire: heard.wire,
            texts: Vec::new(),
        });
    }

    fn device_at(&self, destination: &stack::Destination) -> Option<DeviceId> {
        let stack::Destination::Station { network, mac, .. } = destination else {
            return None;
        };
        let (address, device) = &self.device;
        (address.network() == *network && address.mac() == &mac[..]).then_some(*device)
    }

    fn accounts(&self) -> MutexGuard<'_, Vec<(Arc<Account>, Holder)>> {
        // No code that can panic runs between two changes that belong together.
        self.accounts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

const READ_PROPERTY: stack::Service =
    stack::Service::Confirmed(ConfirmedServiceChoice::READ_PROPERTY);
const WRITE_PROPERTY: stack::Service =
    stack::Service::Confirmed(ConfirmedServiceChoice::WRITE_PROPERTY);

/// Takes the records of the stack's client on one link.
pub(in crate::bacnet) struct Sink {
    requests: Arc<Requests>,
    /// The gate of that link.
    gate: Arc<Gate>,
}

impl Sink {
    pub(in crate::bacnet) const fn new(requests: Arc<Requests>, gate: Arc<Gate>) -> Self {
        Self { requests, gate }
    }
}

impl CallerSink for Sink {
    fn record(&self, record: CallerRecord) {
        let CallerRecord {
            request,
            account,
            limits_waited,
            ..
        } = record;
        let service = request.service;
        // The request and its frame are of this task, so the mark of the gate is there by now.
        let is_handed = self.gate.has_handed();
        let outcome = outcome_of(request.outcome, service, request.invoke_id, is_handed);
        let is_answered = matches!(request.outcome, stack::Outcome::Answered { .. });
        let octets = |octets: usize| u32::try_from(octets).ok();
        self.requests.heard(Heard {
            account,
            origin: origin_of(request.origin),
            device: self.requests.device_at(&request.destination),
            took: took_by(request.waited, request.round_trip, limits_waited),
            at: request.ended_at,
            reads_one: service == READ_PROPERTY,
            outcome,
            wire: Wire {
                service: service_of(service),
                transaction: request.invoke_id.map(u32::from),
                request_octets: octets(request.request_data_octets),
                answer_octets: octets(request.response_data_octets).filter(|_| is_answered),
                round_trip: request.round_trip,
                error: match outcome {
                    Outcome::Refused(error) => Some(error),
                    _ => None,
                },
                frame: None,
            },
        });
    }
}

const fn origin_of(origin: stack::Origin) -> Origin {
    match origin {
        stack::Origin::Caller => Origin::Asked,
        stack::Origin::CovRenewal => Origin::Renewal,
        stack::Origin::WatchPoll => Origin::Poll,
        stack::Origin::WatchCheck => Origin::Check,
        _ => Origin::Other,
    }
}

fn service_of(service: stack::Service) -> Option<Service> {
    match service {
        stack::Service::Confirmed(service) => Some(Service::Confirmed(service.to_raw().into())),
        stack::Service::Unconfirmed(service) => Some(Service::Unconfirmed(service.to_raw().into())),
        stack::Service::WhatIsNetworkNumber => {
            let message = NetworkMessageType::WHAT_IS_NETWORK_NUMBER;
            Some(Service::Network(message.to_raw().into()))
        }
        _ => None,
    }
}

/// How long a request took from its call to its end: its waits in the client and for the request limits, and its round
/// trip.
fn took_by(
    waited: Duration,
    round_trip: Option<Duration>,
    limits_waited: Option<Duration>,
) -> Duration {
    let others = [round_trip, limits_waited].into_iter().flatten();
    others.fold(waited, Duration::saturating_add)
}

/// The word of the log for how a request ended. `is_handed` is the mark of the gate: the last frame that writes was handed
/// to the link.
///
/// A write that may have gone out is never called not sent. The stack does not know whether a link that refused a frame
/// had sent it all the same, and for a request that only reads nobody does.
fn outcome_of(
    ended: stack::Outcome,
    service: stack::Service,
    transaction: Option<u8>,
    is_handed: bool,
) -> Outcome {
    use stack::Outcome as Stack;

    let may_be_out = service == WRITE_PROPERTY && is_handed;
    let refused = |error: RemoteError| Outcome::Refused(ProtocolError::Bacnet(error.into()));
    match ended {
        Stack::Answered { .. } => Outcome::Answered,
        Stack::Sent => Outcome::Sent,
        Stack::Error { class, code } => refused(RemoteError::Error { class, code }),
        Stack::Reject { reason } => refused(RemoteError::Reject { reason }),
        Stack::Abort {
            reason,
            by: AbortedBy::Peer,
        } => refused(RemoteError::Abort { reason }),
        // The node breaks off an answer that it cannot put together.
        Stack::Abort {
            by: AbortedBy::Client,
            ..
        }
        | Stack::Failed {
            cause: FailureCause::WrongAck,
        } => Outcome::Unreadable,
        Stack::Timeout => Outcome::NoAnswer,
        Stack::Failed {
            cause: FailureCause::RouterRefused,
        } => Outcome::NoRoute,
        Stack::Failed {
            cause:
                FailureCause::Stopped
                | FailureCause::ReceiveEnded
                | FailureCause::InitiationDisabled
                | FailureCause::Link,
        } => Outcome::LinkFailed,
        Stack::Cancelled if transaction.is_some() => Outcome::Abandoned,
        Stack::Cancelled | Stack::NotSent if may_be_out => Outcome::LinkFailed,
        Stack::Cancelled | Stack::NotSent => Outcome::NotSent,
        _ => Outcome::Other,
    }
}

#[cfg(test)]
mod tests;
