//! Keeps the timers of a runtime going while one of its workers is blocked.
//!
//! The workers of a runtime take turns at driving its timers, and only one that has nothing to do takes over. When the
//! one that drives them blocks, the others can all be asleep, and every timer stands still until something wakes one of
//! them. A task from outside does. So the supervisor sends one with each look, and the timers go on for as long as one
//! worker is free.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::runtime::Handle;

/// Wakes one runtime.
pub(super) struct Wake {
    runtime: Handle,
    /// How many tasks were sent.
    sent: u64,
    /// The highest number of one that has run.
    ran: Arc<AtomicU64>,
}

impl Wake {
    pub(super) fn of(runtime: Handle) -> Self {
        Self {
            runtime,
            sent: 0,
            ran: Arc::default(),
        }
    }

    /// Sends one more task into the runtime, and does not wait for it. One that has shut down takes it and drops it.
    pub(super) fn send(&mut self) {
        self.sent += 1;
        let (number, ran) = (self.sent, Arc::clone(&self.ran));
        drop(self.runtime.spawn(async move {
            ran.fetch_max(number, Ordering::Relaxed);
        }));
    }

    /// Whether the last task has run. A runtime that has not run it by the next look has no free worker, or has shut
    /// down.
    pub(super) fn has_run(&self) -> bool {
        self.ran.load(Ordering::Relaxed) >= self.sent
    }
}
