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
//! A wake-up that has not run when the next look comes says that its runtime does nothing, or does it late. When that is the
//! runtime of the services, none of them is judged then. It says nothing of the other runtime, so each has its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::runtime::Handle;

use crate::node::runtimes::{CoreRuntime, OneOfTheTwo, ServiceRuntime};

/// How many wake-ups may wait in a runtime. A runtime that does nothing for a day has these and no more.
const MOST_WAITING: u64 = 30;

/// What a runtime has done with its [wake-ups](self) when a look comes that had the time of a whole one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::node) enum Answer {
    /// It has run the last one.
    InTime,
    /// It has not run the last one, but an older one since the look before.
    Late,
    /// It has run none since then.
    Nothing,
}

/// What each runtime has done. `None` before the first wake-up, and when nobody asks any more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::node) struct Answers {
    pub(in crate::node) core: Option<Answer>,
    pub(in crate::node) services: Option<Answer>,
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

    /// What has become of them in each since this was asked last.
    pub(super) fn answers(&mut self) -> Answers {
        Answers {
            core: Some(self.core.answer()),
            services: Some(self.services.answer()),
        }
    }
}

/// Wakes one runtime.
pub(super) struct Wake {
    runtime: Handle,
    /// How many tasks were sent.
    sent: u64,
    pub(super) ran: Arc<Ran>,
    /// How many had run when somebody asked last.
    seen: u64,
}

/// What the tasks of one [`Wake`] leave behind.
#[derive(Default)]
pub(super) struct Ran {
    /// The highest number of one that has run.
    last: AtomicU64,
    /// How many have run.
    pub(super) count: AtomicU64,
}

impl Wake {
    pub(super) fn of(runtime: Handle) -> Self {
        Self {
            runtime,
            sent: 0,
            ran: Arc::default(),
            seen: 0,
        }
    }

    /// Sends one more task into the runtime, and does not wait for it. One that has shut down takes it and drops it. When
    /// [as many as may](MOST_WAITING) wait there already, they do as well as another one.
    pub(super) fn send(&mut self) {
        let waiting = self.sent - self.ran.count.load(Ordering::Relaxed);
        if waiting >= MOST_WAITING {
            return;
        }
        self.sent += 1;
        let (number, ran) = (self.sent, Arc::clone(&self.ran));
        drop(self.runtime.spawn(async move {
            ran.last.fetch_max(number, Ordering::Relaxed);
            ran.count.fetch_add(1, Ordering::Relaxed);
        }));
    }

    /// What has become of the tasks since this was asked last. A runtime that has not run the last one by the next look has
    /// no free worker, or has shut down.
    pub(super) fn answer(&mut self) -> Answer {
        let is_in_time = self.ran.last.load(Ordering::Relaxed) >= self.sent;
        let count = self.ran.count.load(Ordering::Relaxed);
        let before = std::mem::replace(&mut self.seen, count);
        if is_in_time {
            Answer::InTime
        } else if count > before {
            Answer::Late
        } else {
            Answer::Nothing
        }
    }
}
