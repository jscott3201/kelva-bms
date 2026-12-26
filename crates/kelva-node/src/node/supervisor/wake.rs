//! Keeps the timers of each runtime going while one of its workers is blocked.
//!
//! The workers of a runtime take turns at driving its timers, and only one that has nothing to do takes over. When the
//! one that drives them blocks, the others can all be asleep, and every timer stands still until something wakes one of
//! them. A task from outside does. So the supervisor sends one with each look, and the timers go on for as long as one
//! worker is free.
//!
//! That holds for the timers and not for every task: Tokio keeps the task that was woken last in a slot of the worker that
//! woke it, and no other worker takes it from there. So a task that wakes a core part and blocks its worker in the same poll
//! holds that part although others are free, and the process [ends](super::CoreFault::Silent) after the stall limit. Only a
//! task on the same runtime can do that: one that another runtime has woken waits where every worker of its own can take it.
//!
//! A wake-up that has not run when the next look comes says that its runtime does nothing. When that is the runtime of the
//! services, none of them is judged then. It says nothing of the other runtime, so each has its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::runtime::Handle;

use crate::node::runtimes::{CoreRuntime, OneOfTheTwo, ServiceRuntime};

/// Whether each runtime ran the [wake-up](self) of the last look that had the time of a whole one after it. `None` before the
/// first of them, and when nobody asks any more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::node) struct Answers {
    pub(in crate::node) core: Option<bool>,
    pub(in crate::node) services: Option<bool>,
}

/// Wakes both runtimes of a node.
pub(super) struct Wakes {
    core: Wake,
    services: Wake,
}

impl Wakes {
    pub(super) fn of(core: &CoreRuntime, services: &ServiceRuntime) -> Self {
        Self {
            core: Wake::of(core.handle().clone()),
            services: Wake::of(services.handle().clone()),
        }
    }

    /// Sends one more task into each, and waits for none.
    pub(super) fn send(&mut self) {
        self.core.send();
        self.services.send();
    }

    /// Whether the last task [has run](Wake::has_run) in each of them.
    pub(super) fn have_run(&self) -> Answers {
        Answers {
            core: Some(self.core.has_run()),
            services: Some(self.services.has_run()),
        }
    }
}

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
