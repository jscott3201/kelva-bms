//! Reads of a part for the task that waits for a stop and the one that runs it.
//!
//! Nearly every read of a part takes a lock, and a part that hangs can hold it for good. A limit around such a read does
//! not help in the task that makes it, because the task is not there to see the time pass. So neither of the two tasks
//! reads anything itself. The read runs on a thread that may block, and it can be given up. One that is given up keeps
//! its thread until the lock comes free or the process ends, and the next read has another one.
//!
//! These can be held for good at the same time: one thread by the look at the health for the log, one by the count of the
//! events that wait at the stop, one by the look at the driver before its step, and four in the step of command authority:
//! two by looks at the ledger while the releases are waited for, one by a look at the device, which is the last one of its
//! kind then, and one by the last look at the ledger. While a node starts, two more can be held by its two questions of
//! [who has changed the head](crate::head::who_changed), each of which has a limit of its own. The core
//! runtime, on which all of them are, has room for 512.

use std::time::Duration;

use tokio::task::spawn_blocking;
use tokio::time::timeout;

/// How long a stop waits for a read that nothing depends on but what it says. What is read is in memory, so it is there
/// within microseconds, unless the machine is short of memory. The looks at the ledger by which the claims are released have
/// more time (`claims.rs`).
pub(super) const READ: Duration = Duration::from_secs(2);

/// What `read` gives. `None` when that took longer than `limit`, or when it panicked.
pub(super) async fn aside<T: Send + 'static>(
    limit: Duration,
    read: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    timeout(limit, spawn_blocking(read)).await.ok()?.ok()
}
