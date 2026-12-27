//! How long a change may wait, and how long the store is left alone after it did not take something.

use std::mem;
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
        self.may_begin(now())?;
        let done = what();
        match &done {
            Ok(_) => self.has_succeeded(),
            Err(why) => self.has_failed(now(), why),
        }
        done
    }

    /// Whether a try may begin `now`. For whoever says itself what came of it, because not every error of it is a reason
    /// for a pause.
    ///
    /// # Errors
    ///
    /// The error of the last try, while the pause after it runs. A pause that is
    /// [passed over](Self::pass_over_the_pause) lets one try through.
    pub(super) fn may_begin(&mut self, now: Instant) -> Result<(), StoreError> {
        let Some(last) = &mut self.failed else {
            return Ok(());
        };
        let is_passed_over = mem::take(&mut last.is_passed_over);
        if is_passed_over || now.saturating_duration_since(last.at) >= last.pause {
            Ok(())
        } else {
            Err(last.why.clone())
        }
    }

    /// A try has failed `now`. The pause begins at its end, because it may have taken long.
    pub(super) fn has_failed(&mut self, now: Instant, why: &StoreError) {
        let last = self.failed.as_ref();
        self.failed = Some(Failed {
            at: now,
            pause: last.map_or(FIRST_PAUSE, |last| (last.pause * 2).min(LONGEST_PAUSE)),
            is_passed_over: false,
            why: why.clone(),
        });
    }

    pub(super) fn has_succeeded(&mut self) {
        self.failed = None;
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

#[cfg(test)]
impl Retry {
    /// How long the pause after the last try is. `None` when that one succeeded.
    pub(super) fn pause(&self) -> Option<Duration> {
        self.failed.as_ref().map(|failed| failed.pause)
    }
}
