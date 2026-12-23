//! How long a change may wait, and how long an ended connection is left alone.

use std::time::{Duration, Instant};

use super::StoreError;

/// How long nobody tries to open a connection again after that failed for the first time. Each pause is twice the one
/// before.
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

/// When the connection after one that has ended is opened: at once, and after a pause that grows when that failed.
#[derive(Debug, Default)]
pub(super) struct Reopening {
    /// The last try, since the last one that succeeded.
    failed: Option<Failed>,
}

#[derive(Debug)]
struct Failed {
    at: Instant,
    pause: Duration,
    why: StoreError,
}

impl Reopening {
    /// Tries to `open`, unless the last try failed a short while ago. `now` reads the clock.
    ///
    /// # Errors
    ///
    /// [`StoreError::NotOpen`] with the error of the last try.
    pub(super) fn open<T>(
        &mut self,
        now: impl Fn() -> Instant,
        open: impl FnOnce() -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let not_open = |why: &StoreError| StoreError::NotOpen(Box::new(why.clone()));
        let pause = match &self.failed {
            None => FIRST_PAUSE,
            Some(last) if now().saturating_duration_since(last.at) < last.pause => {
                return Err(not_open(&last.why));
            }
            Some(last) => (last.pause * 2).min(LONGEST_PAUSE),
        };
        match open() {
            Ok(opened) => {
                self.failed = None;
                Ok(opened)
            }
            Err(why) => {
                let error = not_open(&why);
                // The pause begins at the end of the try, which may have taken long.
                let at = now();
                self.failed = Some(Failed { at, pause, why });
                Err(error)
            }
        }
    }
}
