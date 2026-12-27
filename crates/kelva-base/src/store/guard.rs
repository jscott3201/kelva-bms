//! How long a change of a service may hold the lock of the store with its own work.
//!
//! The guard is on from the moment at which the change has the lock until its last statement is over. SQLite asks it from
//! inside a statement that runs, on the thread of that statement, so there is nobody who could interrupt too late: neither
//! the commit nor the next change. A statement that is over quickly is never asked, so whoever runs the statements
//! [looks](Guard::look) before each one, and the guard looks once more after the last.
//!
//! It reaches a statement between two of its steps, so it cannot end what is done within one. That can be a wait for the
//! disk, and also long work: a statement that empties a table without a condition, or takes the table away, gives all of
//! its pages back in one step, and a function reads a large value in one.
//!
//! The look that ends a change also says [whose doing](DoingOf) that was. It runs on the thread of the change, so it can
//! ask the system for how long this thread was computing since the guard went on.

use std::os::raw::c_int;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use rustix::time::{ClockId, DynamicClockId, clock_gettime_dynamic};

use super::StoreError;
use super::wait::now;

/// After how many steps of a statement SQLite asks. They take a few microseconds and the question some tens of
/// nanoseconds, so it costs a long statement less than one percent. A short one ends before it is asked.
const STEPS: c_int = 1_000;

/// How many changes of one service were ended because they held the lock too long, by
/// [whose doing](super::ServiceWriter#whose-doing-it-was) that was. It can be read without the writer, also while that one
/// is stuck. A clone counts the same.
///
/// Each writer begins at zero. So what a service had with several writers is the sum of what each of them had.
#[derive(Clone, Debug, Default)]
pub struct Trips(Arc<Counts>);

#[derive(Debug, Default)]
struct Counts {
    own: AtomicU64,
    of_the_disk: AtomicU64,
}

impl Trips {
    /// How many were the service's own doing since the writer was opened. It is only counted up.
    #[must_use]
    pub fn own(&self) -> u64 {
        self.0.own.load(Ordering::Relaxed)
    }

    /// How many were the disk's since the writer was opened, or those of a machine that is busy with other work. It is only
    /// counted up.
    #[must_use]
    pub fn of_the_disk(&self) -> u64 {
        self.0.of_the_disk.load(Ordering::Relaxed)
    }

    fn count(&self, whose: DoingOf) {
        let count = match whose {
            DoingOf::TheService => &self.0.own,
            DoingOf::TheDisk => &self.0.of_the_disk,
        };
        count.fetch_add(1, Ordering::Relaxed);
    }
}

/// Whose doing it was that a change held the lock for too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DoingOf {
    TheService,
    /// Or of a machine that is busy with other work.
    TheDisk,
}

impl DoingOf {
    /// Judges a change that has had the lock for `held`. `computed` is what its thread had [computed](computed_so_far) when
    /// it got the lock, and what it has now.
    ///
    /// It is the service's own when the thread was computing for half of the time or more. When nobody can say for how
    /// long, it is the disk's, because a service that trips the guard again and again is stopped for it.
    pub(super) fn a_change(held: Duration, computed: [Option<Duration>; 2]) -> Self {
        let [before, now] = computed;
        let computed = before.and_then(|before| now?.checked_sub(before));
        if computed.is_some_and(|computed| computed.saturating_mul(2) >= held) {
            Self::TheService
        } else {
            Self::TheDisk
        }
    }
}

/// For how long this thread has been computing since it began. A wait does not count, whatever it is for. `None` when the
/// system does not say it.
#[expect(
    clippy::disallowed_methods,
    reason = "it is the work of one thread and no time of day, and no record has it"
)]
fn computed_so_far() -> Option<Duration> {
    let of_this_thread = DynamicClockId::Known(ClockId::ThreadCPUTime);
    let computed: Duration = clock_gettime_dynamic(of_this_thread)
        .ok()?
        .try_into()
        .ok()?;
    // What a test stands in for, which the guard judges like the rest.
    #[cfg(feature = "fault-injection")]
    let computed = computed.saturating_add(super::faults::stood_in());
    Some(computed)
}

/// The guard of one writer.
#[derive(Debug)]
pub(super) struct Guard {
    limit: Duration,
    runs: Mutex<Runs>,
    trips: Trips,
}

/// What is known of the change that runs.
#[derive(Debug, Default)]
struct Runs {
    /// Since when it has the lock. `None` while the guard is off.
    since: Option<Since>,
    /// Whose doing it was that the guard has ended it, or the one before when none runs. `None` when it has not.
    ended: Option<DoingOf>,
}

#[derive(Debug)]
struct Since {
    at: Instant,
    /// What its thread had computed until then.
    computed: Option<Duration>,
}

impl Guard {
    pub(super) fn of(limit: Duration) -> Arc<Self> {
        Arc::new(Self {
            limit,
            runs: Mutex::default(),
            trips: Trips::default(),
        })
    }

    /// Makes SQLite ask during every statement of `connection`.
    pub(super) fn watch(self: &Arc<Self>, connection: &mut Connection) -> rusqlite::Result<()> {
        let guard = Arc::clone(self);
        connection.progress_handler(STEPS, Some(move || guard.look().is_err()))
    }

    /// Runs `work`, the statements of a change that has just got the lock, with the guard on. It is off when this is over,
    /// so that nothing after it is ended.
    ///
    /// # Errors
    ///
    /// Those of `work`, and [`StoreError::HeldTooLong`] when the time was over before all of it was done. That is one
    /// trip.
    pub(super) fn during<T, E: From<StoreError>>(
        &self,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let on = On::new(self);
        let done = work().and_then(|done| {
            self.look()?;
            Ok(done)
        });
        drop(on);
        let Some(whose) = self.has_ended_it() else {
            return done;
        };
        self.trips.count(whose);
        Err(self.error().into())
    }

    /// Whether the change that runs may go on.
    ///
    /// # Errors
    ///
    /// [`StoreError::HeldTooLong`]. The change is over then, whatever else it does.
    pub(super) fn look(&self) -> Result<(), StoreError> {
        let mut runs = self.lock();
        let Some(since) = &runs.since else {
            return Ok(());
        };
        let held = now().saturating_duration_since(since.at);
        if held < self.limit {
            return Ok(());
        }
        let computed = [since.computed, computed_so_far()];
        // The first look that finds the time over judges it. What follows is only the end of the change.
        runs.ended
            .get_or_insert_with(|| DoingOf::a_change(held, computed));
        Err(self.error())
    }

    /// Whose doing it was that the guard has ended the last change. `None` when it has not.
    pub(super) fn has_ended_it(&self) -> Option<DoingOf> {
        self.lock().ended
    }

    pub(super) fn trips(&self) -> Trips {
        self.trips.clone()
    }

    const fn error(&self) -> StoreError {
        StoreError::HeldTooLong(self.limit)
    }

    fn lock(&self) -> MutexGuard<'_, Runs> {
        // Each change of it is one step that does not panic.
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// While there is one the guard is on. A panic takes it off as well.
struct On<'guard>(&'guard Guard);

impl<'guard> On<'guard> {
    fn new(guard: &'guard Guard) -> Self {
        *guard.lock() = Runs {
            since: Some(Since {
                at: now(),
                computed: computed_so_far(),
            }),
            ended: None,
        };
        Self(guard)
    }
}

impl Drop for On<'_> {
    fn drop(&mut self) {
        self.0.lock().since = None;
    }
}

#[cfg(test)]
impl Guard {
    pub(super) fn is_on(&self) -> bool {
        self.lock().since.is_some()
    }
}
