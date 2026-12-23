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

use std::os::raw::c_int;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use super::StoreError;
use super::wait::now;

/// After how many steps of a statement SQLite asks. They take a few microseconds and the question some tens of
/// nanoseconds, so it costs a long statement less than one percent. A short one ends before it is asked.
const STEPS: c_int = 1_000;

/// How many changes of one service were ended because they held the lock too long. It can be read without the writer, also
/// while that one is stuck. A clone counts the same.
#[derive(Clone, Debug, Default)]
pub struct Trips(Arc<AtomicU64>);

impl Trips {
    /// How many there were since the writer was opened. It is only counted up.
    #[must_use]
    pub fn so_far(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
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
    /// Until when it may. `None` while the guard is off.
    until: Option<Instant>,
    /// Whether the guard has ended it, or the one before when none runs.
    is_ended: bool,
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
        if self.has_ended_it() {
            self.trips.0.fetch_add(1, Ordering::Relaxed);
            return Err(self.error().into());
        }
        done
    }

    /// Whether the change that runs may go on.
    ///
    /// # Errors
    ///
    /// [`StoreError::HeldTooLong`]. The change is over then, whatever else it does.
    pub(super) fn look(&self) -> Result<(), StoreError> {
        let mut runs = self.lock();
        if runs.until.is_none_or(|until| now() < until) {
            return Ok(());
        }
        runs.is_ended = true;
        Err(self.error())
    }

    /// Whether the last change was ended by the guard.
    pub(super) fn has_ended_it(&self) -> bool {
        self.lock().is_ended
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
            until: now().checked_add(guard.limit),
            is_ended: false,
        };
        Self(guard)
    }
}

impl Drop for On<'_> {
    fn drop(&mut self) {
        self.0.lock().until = None;
    }
}

#[cfg(test)]
impl Guard {
    pub(super) fn is_on(&self) -> bool {
        self.lock().until.is_some()
    }
}
