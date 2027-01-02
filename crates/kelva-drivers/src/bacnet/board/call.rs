//! One call to the stack, its account and its record, and who may make one.

use std::sync::Arc;
use std::time::Duration;

use bacnet_ops::limits::{Account, charged};
use kelva_base::clock::Moment;
use kelva_base::id::DeviceId;
use tokio::sync::{Semaphore, SemaphorePermit};

use super::requests::Who;
use super::{Board, Mark};
use crate::contract::{
    CallId, Cause, Covers, Ended, ExchangeId, Operation, Outcome, RawText, Wire,
};

/// The calls that go beside the regular reads, one at a time for each cause.
///
/// The stack sends one request at a time to a device, in the order in which they were asked for. So
/// each call that waits there holds up the next regular read by a request timeout when the device is
/// silent, and ten of them would keep a lost device online for minutes.
pub(in crate::bacnet) struct Turns {
    collection: Semaphore,
    command_authority: Semaphore,
    diagnose: Semaphore,
}

/// The right to make one call. `None` never comes, because the turns are never closed.
pub(in crate::bacnet) type Turn<'a> = Option<SemaphorePermit<'a>>;

/// The turns of every cause, that of command authority last. No call is under way, and none begins while
/// this is kept.
pub(in crate::bacnet) type AllTurns<'a> = [Turn<'a>; 3];

impl Turns {
    pub(super) const fn new() -> Self {
        Self {
            collection: Semaphore::const_new(1),
            command_authority: Semaphore::const_new(1),
            diagnose: Semaphore::const_new(1),
        }
    }

    /// Waits for the turn of a call for `cause`.
    pub(in crate::bacnet) async fn one(&self, cause: Cause) -> Turn<'_> {
        let turns = match cause {
            Cause::Collection => &self.collection,
            Cause::CommandAuthority => &self.command_authority,
            Cause::Diagnose { .. } => &self.diagnose,
        };
        turns.acquire().await.ok()
    }

    /// Waits until no such call runs, and lets none begin for as long as this is kept.
    ///
    /// It takes one turn after the other, and calls for a cause whose turn it has stand behind it while
    /// it waits for the next. The turn of command authority comes last, so that its calls never wait for
    /// one that looks for a fault.
    pub(in crate::bacnet) async fn all(&self) -> AllTurns<'_> {
        [
            self.collection.acquire().await.ok(),
            self.diagnose.acquire().await.ok(),
            self.command_authority.acquire().await.ok(),
        ]
    }
}

/// One call to the stack while it runs, and then its record in the exchange log.
///
/// The stack makes a record of each request of it, which stands before this one.
///
/// The record is written whatever happens to the call: one that is dropped before its end, because
/// its caller left or the driver failed, is recorded as abandoned with what it had cost by then.
pub(in crate::bacnet) struct Call<'a> {
    board: &'a Board,
    id: CallId,
    account: Arc<Account>,
    device: Option<DeviceId>,
    cause: Cause,
    pub(in crate::bacnet) operation: Operation,
    pub(in crate::bacnet) began: Mark,
    is_open: bool,
}

impl Board {
    /// Starts the record of one call.
    pub(in crate::bacnet) fn begin(
        &self,
        device: Option<DeviceId>,
        cause: Cause,
        operation: Operation,
    ) -> Call<'_> {
        let share =
            matches!(cause, Cause::Diagnose { .. }).then(|| Arc::clone(&self.diagnose_share));
        let account = Arc::new(Account::new(share));
        let (call, began) = (self.requests.next_call(), self.mark());
        let who = Who {
            call,
            device,
            cause,
            operation,
            began: began.at,
        };
        self.requests.call_began(&account, who);
        Call {
            board: self,
            id: call,
            account,
            device,
            cause,
            operation,
            began,
            is_open: true,
        }
    }
}

impl Call<'_> {
    /// Runs a part of the call, with every request it sends on the call's account.
    pub(in crate::bacnet) async fn charge<F: Future>(&self, part: F) -> F::Output {
        charged(Arc::clone(&self.account), part).await
    }

    /// How many requests the call sent so far.
    pub(in crate::bacnet) fn requests(&self) -> u32 {
        self.account.requests()
    }

    /// When the values of the call arrived, which ended at `ended`.
    ///
    /// A value of a single request that was answered within `request_timeout` is no older than that.
    /// Otherwise it is not known when a value came: there were several answers, or one that came in
    /// several parts. The time at which the call began is then given, so that no value looks younger
    /// than it can be.
    pub(in crate::bacnet) fn arrived(&self, ended: Moment, request_timeout: Duration) -> Moment {
        let took = ended
            .monotonic()
            .checked_duration_since(self.began.at.monotonic());
        let took = took.map(|took| took.saturating_sub(self.account.throttled()));
        let is_prompt = took.is_some_and(|took| took <= request_timeout);
        if self.requests() <= 1 && is_prompt {
            ended
        } else {
            self.began.at
        }
    }

    #[cfg(test)]
    pub(super) const fn id(&self) -> CallId {
        self.id
    }

    #[cfg(test)]
    pub(super) const fn account(&self) -> &Arc<Account> {
        &self.account
    }

    /// Records the end of the call.
    pub(in crate::bacnet) fn end(
        mut self,
        ended: Moment,
        outcome: Outcome,
        texts: Vec<RawText>,
    ) -> ExchangeId {
        self.record(ended, outcome, texts)
    }

    fn record(&mut self, ended: Moment, outcome: Outcome, texts: Vec<RawText>) -> ExchangeId {
        self.is_open = false;
        // Every request of the call has ended or was dropped before this, and is in the queue of the log.
        self.board.requests.ended(&self.account);
        let (requests, waited) = (self.account.requests(), self.account.throttled());
        let mut state = self.board.state();
        let spent = state.usage.of(self.cause);
        spent.exchanges += 1;
        spent.requests += u64::from(requests);
        spent.waited += waited;
        drop(state);
        self.board.log.record(Ended {
            covers: Covers::Call {
                call: self.id,
                requests,
                waited,
            },
            device: self.device,
            cause: self.cause,
            operation: Some(self.operation),
            began: self.began.at,
            ended,
            outcome,
            // A call has no one transaction, size or round trip.
            wire: Wire::default(),
            texts,
        })
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        if self.is_open {
            let ended = self.board.clock.now();
            self.record(ended, Outcome::Abandoned, Vec::new());
        }
    }
}
