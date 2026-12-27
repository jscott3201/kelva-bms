//! The one place for a plan or a publish.

use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use kelva_base::clock::Clock;

use super::{Busy, LONGEST_WAIT, LOOK_AGAIN, MOST_WAITING};

/// What somebody wants the place for. The first of these goes first, and of the same the one that came first. Whoever
/// wants an order among plans gives them another value here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Turn {
    Publish,
    Plan,
}

/// The place. Nobody who waits for it holds anything of the store.
#[derive(Default)]
pub(super) struct Place {
    line: Mutex<Line>,
    has_changed: Condvar,
}

#[derive(Default)]
struct Line {
    is_taken: bool,
    /// Those who wait, the next one first: for what, and the how manieth they came.
    waiting: BTreeSet<(Turn, u64)>,
    came: u64,
}

/// Whoever has this has the place. It is free when this ends, however that comes: also in a panic. It belongs to the
/// work and not to whoever has asked for that.
pub(super) struct Held<'a>(&'a Place);

impl Place {
    /// Waits for the place.
    pub(super) fn take(&self, turn: Turn, clock: &Clock) -> Result<Held<'_>, Busy> {
        let start = clock.now().monotonic();
        let mut line = self.line();
        let of_the_same = line.waiting.iter().filter(|(it, _)| *it == turn);
        if of_the_same.count() >= MOST_WAITING {
            return Err(Busy::TooManyWait);
        }
        let own = (turn, line.came);
        line.came += 1;
        line.waiting.insert(own);
        loop {
            let waited = clock.now().monotonic().checked_duration_since(start);
            let left = LONGEST_WAIT.saturating_sub(waited.unwrap_or_default());
            if left.is_zero() {
                line.waiting.remove(&own);
                // Somebody else can be the next one now.
                self.has_changed.notify_all();
                return Err(Busy::WaitedTooLong);
            }
            if !line.is_taken && line.waiting.first() == Some(&own) {
                line.waiting.remove(&own);
                line.is_taken = true;
                return Ok(Held(self));
            }
            // The clock says when the time is over, and this only looks at it now and then.
            let woken = self.has_changed.wait_timeout(line, left.min(LOOK_AGAIN));
            line = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Nothing panics while it has this, so it is as it was left also when somebody else says otherwise.
    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[cfg(test)]
    pub(super) fn is_taken(&self) -> bool {
        self.line().is_taken
    }

    /// How many wait.
    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        self.line().waiting.len()
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.line().is_taken = false;
        self.0.has_changed.notify_all();
    }
}
