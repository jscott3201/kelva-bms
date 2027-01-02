//! The thread on which the ledger uses the disk, and how long anybody waits for it.

use std::collections::BTreeMap;
use std::mem::replace;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use kelva_base::id::ClaimId;
use kelva_base::store::{ChangeError, StoreError, Writer};
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::timeout;

use crate::command::claim::Claim;
use crate::command::settings::LedgerError;

/// How long anybody waits for one call. A change is on the disk within milliseconds, and the end of a write
/// waits for it. It is longer than a change waits for its turn, so that a busy store is told as that.
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(1);

#[cfg(test)]
tokio::task_local! {
    /// How much longer each call takes that is made in its scope, as with a slow disk. It has done its work by then.
    pub(super) static TAKES_LONGER: Duration;
}

/// The one connection that changes the table. One call runs on it at a time, on a thread of its own.
#[derive(Debug)]
pub(super) enum Disk {
    Free(Writer),
    /// A call is running. It has the connection, and gives it back.
    Out(JoinHandle<(Writer, Done)>),
    /// The runtime ends, and took a call back that had not begun. The connection is gone with it.
    Lost,
}

/// What came of a call.
#[derive(Debug)]
pub(super) enum Done {
    /// The claims that are on the disk now, or why they are not.
    Stored(Result<BTreeMap<ClaimId, Claim>, ChangeError<StoreError>>),
    /// The claim that was looked for.
    Found(Box<Result<Option<Claim>, LedgerError>>),
    /// Whether the files are there.
    Looked(bool),
    /// The work panicked. Nobody knows how far it came.
    Failed,
}

impl Disk {
    pub(super) const fn new(writer: Writer) -> Self {
        Self::Free(writer)
    }

    /// Whether a call can be made now.
    pub(super) const fn is_free(&self) -> bool {
        matches!(self, Self::Free(_))
    }

    /// Runs `work` where it may block. `None` when it has not ended after a second: it goes on then, and
    /// [`back`](Self::back) gives what came of it. Nothing runs when another call is out.
    ///
    /// Whoever drops this call loses nothing. It is one that is out then.
    pub(super) async fn call(
        &mut self,
        work: impl FnOnce(&mut Writer) -> Done + Send + 'static,
    ) -> Option<Done> {
        let mut writer = match replace(self, Self::Lost) {
            Self::Free(writer) => writer,
            other => {
                *self = other;
                return None;
            }
        };
        #[cfg(test)]
        let longer = TAKES_LONGER.try_with(|time| *time).unwrap_or_default();
        *self = Self::Out(spawn_blocking(move || {
            // The writer can be used after a panic: it has closed the connection on which that came, and opens the next.
            let done = catch_unwind(AssertUnwindSafe(|| work(&mut writer)));
            #[cfg(test)]
            std::thread::sleep(longer);
            (writer, done.unwrap_or(Done::Failed))
        }));
        self.wait().await
    }

    /// What came of the call that is out, if it has ended. It does not wait.
    pub(super) async fn back(&mut self) -> Option<Done> {
        if matches!(self, Self::Out(call) if call.is_finished()) {
            self.wait().await
        } else {
            None
        }
    }

    async fn wait(&mut self) -> Option<Done> {
        let Self::Out(call) = self else {
            return None;
        };
        let (next, done) = match timeout(LONGEST_WAIT, call).await {
            Ok(Ok((writer, done))) => (Self::Free(writer), done),
            Ok(Err(_)) => (Self::Lost, Done::Failed),
            Err(_) => return None,
        };
        *self = next;
        Some(done)
    }
}

/// Why nothing is stored while a call is out.
pub(super) fn no_answer() -> StoreError {
    StoreError::Sqlite("the disk has not answered for a second".to_owned())
}

/// Why nothing is stored after the thread of a call failed.
pub(super) fn failed() -> StoreError {
    StoreError::Sqlite("the store's thread failed".to_owned())
}
