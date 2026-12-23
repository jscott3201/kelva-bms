//! How long a change may wait, and how long the store is left alone after it did not take something.

use std::time::{Duration, Instant};

use super::StoreError;

/// How long nobody tries again after the first time that it failed. Each pause is twice the one before.
const FIRST_PAUSE: Duration = Duration::from_secs(1);

const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// The time on the monotonic clock of the operating system.
#[expect(
    clippy::disallowed_methods,
    reason = "it measures waits and calls to the disk within the process, and no record has it"
)]
pub(super) fn now() -> Instant {
    Instant::now()
}

/// The one limit for everything that a change waits for. It counts from the moment at which the change was asked for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wait {
    since: Instant,
    limit: Duration,
}

impl Wait {
    /// One that begins now.
    pub(super) fn of(limit: Duration) -> Self {
        Self {
            since: now(),
            limit,
        }
    }

    pub(super) fn passed(&self) -> Duration {
        now().saturating_duration_since(self.since)
    }

    pub(super) fn left(&self) -> Duration {
        self.limit.saturating_sub(self.passed())
    }

    /// What is left as SQLite can take it. It counts whole milliseconds, and never waits at all with none.
    pub(super) fn left_for_sqlite(&self) -> Duration {
        self.left().max(Duration::from_millis(1))
    }
}

/// When something is tried again that the store did not take: at once, and after a pause that grows when it failed.
#[derive(Debug, Default)]
pub(super) struct Retry {
    /// The last try, since the last one that succeeded.
    failed: Option<Failed>,
}

#[derive(Debug)]
struct Failed {
    at: Instant,
    pause: Duration,
    /// Whether the next try does not wait for the end of the pause.
    is_passed_over: bool,
    why: StoreError,
}

impl Failed {
    fn keeps_waiting(&self, now: Instant) -> bool {
        !self.is_passed_over && now.saturating_duration_since(self.at) < self.pause
    }
}

impl Retry {
    /// Does `what`, unless the last try failed a short while ago. `now` reads the clock.
    ///
    /// # Errors
    ///
    /// The error of the last try.
    pub(super) fn again<T>(
        &mut self,
        now: impl Fn() -> Instant,
        what: impl FnOnce() -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let pause = match &self.failed {
            None => FIRST_PAUSE,
            Some(last) if last.keeps_waiting(now()) => return Err(last.why.clone()),
            Some(last) => (last.pause * 2).min(LONGEST_PAUSE),
        };
        let done = what();
        self.failed = done.as_ref().err().map(|why| Failed {
            // The pause begins at the end of the try, which may have taken long.
            at: now(),
            pause,
            is_passed_over: false,
            why: why.clone(),
        });
        done
    }

    /// The same for a connection in the place of one that has ended.
    ///
    /// # Errors
    ///
    /// [`StoreError::NotOpen`] with the error of the last try.
    pub(super) fn open<T>(
        &mut self,
        now: impl Fn() -> Instant,
        open: impl FnOnce() -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let opened = self.again(now, open);
        opened.map_err(|why| StoreError::NotOpen(Box::new(why)))
    }

    /// Makes the next try begin at once, for whoever has no time left for another. When it fails too, the pause after it is
    /// as long as without this.
    pub(super) fn pass_over_the_pause(&mut self) {
        if let Some(last) = &mut self.failed {
            last.is_passed_over = true;
        }
    }

    /// Why the last try failed. `None` when it did not.
    pub(super) fn why(&self) -> Option<&StoreError> {
        self.failed.as_ref().map(|failed| &failed.why)
    }
}
