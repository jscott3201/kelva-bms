//! One call to the stack, its account and its record, and who may make one.

use std::sync::Arc;
use std::time::Duration;

use bacnet_ops::limits::{Account, charged};
use kelva_base::clock::Moment;
use kelva_base::id::DeviceId;
use tokio::sync::{Semaphore, SemaphorePermit};

use super::{Board, Mark};
use crate::contract::{Cause, Covers, Ended, ExchangeId, Operation, Outcome, RawText};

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
/// The record is written whatever happens to the call: one that is dropped before its end, because
/// its caller left or the driver failed, is recorded as abandoned with what it had cost by then.
pub(in crate::bacnet) struct Call<'a> {
    board: &'a Board,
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
        Call {
            board: self,
            account: Arc::new(Account::new(share)),
            device,
            cause,
            operation,
            began: self.mark(),
            is_open: true,
        }
    }
}

impl Call<'_> {
    /// Runs a part of the call, with every request it sends on the call's account.
    pub(in crate::bacnet) async fn charge<F: Future>(&self, part: F) -> F::Output {
        charged(Arc::clone(&self.account), part).await
    }

    /// Whether the call sent more than one request so far.
    pub(in crate::bacnet) fn took_several_requests(&self) -> bool {
        self.account.requests() > 1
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
        if !self.took_several_requests() && is_prompt {
            ended
        } else {
            self.began.at
        }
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
        let (requests, waited) = (self.account.requests(), self.account.throttled());
        let mut state = self.board.state();
        let spent = state.usage.of(self.cause);
        spent.exchanges += 1;
        spent.requests += u64::from(requests);
        spent.waited += waited;
        drop(state);
        self.board.log.record(Ended {
            covers: Covers::Call { requests, waited },
            device: self.device,
            cause: self.cause,
            operation: self.operation,
            began: self.began.at,
            ended,
            outcome,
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
