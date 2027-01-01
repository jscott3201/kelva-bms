//! What a test has happen in the middle of a call of a service, so that a crate above this one sees a disk that waits or
//! hangs, and a service that computes for too long. No statement can do that by itself, and no crate above reaches the
//! connection of a service. A thread can be [counted as one that computed](stand_in_computed), which it cannot be sure to
//! do by itself on a busy machine.
//!
//! A core part has none in its changes: nothing here holds up a [`Writer`](super::Writer) that changes something.
//!
//! A test that takes the power from a node waits with [`Closing`] until that node has let go of its store.

use std::cell::Cell;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use tokio::task::yield_now;

use super::wait::Wait;
use super::{Shared, Store};

/// How long a store may take to close. It is more than the three seconds after which one that closes lets a checkpoint go on
/// by itself.
pub const CLOSES_WITHIN: Duration = Duration::from_secs(10);

/// A place in each change of a [service](super::ServiceWriter), one in its start and one in its look for the files, on the
/// thread of that service, and one in every reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// The change has the lock of the store, and its [guard](super::ServiceWriter#the-guard) is on. A wait here is one of a
    /// statement for the disk. When it is longer than the guard allows, the change is ended.
    TheWork,
    /// Everything of the change is done, the guard is off, and nothing is stored yet. A wait here is a commit that hangs. It
    /// keeps the lock for all of that time.
    TheCommit,
    /// The change is stored, and the service has not heard of it. Others have the store again.
    TheAnswer,
    /// A new writer is about to open its first connection. It has no generation yet and holds nothing.
    TheOpening,
    /// The service [looks for the files](super::ServiceWriter::has_its_files) of the store. It holds nothing. A wait here is
    /// a disk that does not say what is at a path.
    TheFiles,
    /// Somebody, who need be no service, is about to [read](super::Writer::read). It holds nothing of the store. A wait here
    /// is a disk that does not give what is asked for.
    TheReading,
}

thread_local! {
    /// What tests have added to the processor time of this thread.
    static STOOD_IN: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// Has each [guard](super::ServiceWriter#the-guard) take the calling thread for one that has computed for `time` more than
/// the system says, from now on. Calls add up. The guard judges [whose doing](super::ServiceWriter#whose-doing-it-was) it
/// was as it always does, by what the thread has computed from the start of a change until its time was over. So a call
/// counts for a change that is under way on the calling thread, as at [`At::TheWork`], and for no other one.
pub fn stand_in_computed(time: Duration) {
    STOOD_IN.set(STOOD_IN.get().saturating_add(time));
}

/// What [`stand_in_computed`] has added to this thread.
pub(super) fn stood_in() -> Duration {
    STOOD_IN.get()
}

type Does = Arc<dyn Fn() + Send + Sync>;

/// What each place does.
#[derive(Default)]
pub(super) struct Faults(Mutex<[Option<Does>; 6]>);

impl fmt::Debug for Faults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Faults")
    }
}

impl Faults {
    pub(super) fn strike(&self, at: At) {
        // Nothing is held while it is done, so one service that hangs here holds up no other.
        let does = self.lock()[at as usize].clone();
        if let Some(does) = does {
            does();
        }
    }

    fn lock(&self) -> MutexGuard<'_, [Option<Does>; 6]> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Store {
    /// Has everybody do this who comes to `at`, in the place of what it did there before. The change
    /// that raises the generation of a service is none of them.
    pub fn put_in(&self, at: At, does: impl Fn() + Send + Sync + 'static) {
        self.0.faults.lock()[at as usize] = Some(Arc::new(does));
    }

    pub(super) fn faults(&self) -> Arc<Faults> {
        Arc::clone(&self.0.faults)
    }

    /// What tells when this store is closed. Take it before the node is dropped that has the store.
    #[must_use]
    pub fn closing(&self) -> Closing {
        Closing {
            store: Arc::downgrade(&self.0),
            is_open: Arc::downgrade(&self.0.is_open),
        }
    }
}

/// Tells when a store is closed: when every writer, the store's own connection and the thread of the
/// [checkpoint](super::Checkpoints) have let go of it. Nothing of the node that had it can change a file of the store after
/// that, and the next node opens one of its own. This does not keep it open.
///
/// A connection that [only reads](super::open_to_read) is not counted. It changes no file, also not when it closes.
#[derive(Clone, Debug)]
pub struct Closing {
    store: Weak<Shared>,
    is_open: Weak<()>,
}

impl Closing {
    /// Waits until the store is closed, for ten seconds of real time at most.
    ///
    /// The other tasks of the runtime go on meanwhile, because one that was cut off lets go of what it has only when its
    /// runtime comes to it. A paused clock of Tokio stands still.
    ///
    /// # Panics
    ///
    /// When the store is still open then. Something of the node goes on, or the test itself has a handle of the store.
    pub async fn wait(&self) {
        self.wait_for(CLOSES_WITHIN).await;
    }

    pub(super) async fn wait_for(&self, limit: Duration) {
        let wait = Wait::of(limit);
        while self.is_open.strong_count() > 0 {
            let holders = self.store.strong_count();
            assert!(
                !wait.left().is_zero(),
                "the store is still open after {limit:?}. Handles and writers that have it: {holders}. With none it is the \
                 store's own connection or the thread of the checkpoint."
            );
            // A thread of the node needs the time, and a task of it the runtime.
            thread::sleep(Duration::from_millis(1));
            yield_now().await;
        }
    }
}
