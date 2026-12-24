//! Turns at one value, which threads have one after the other. A thread that was given up has no turn any more, and
//! whatever it still does changes nothing in the value.
//!
//! Whoever ends a turn or begins the next one only counts a number on. It takes no lock and waits for nobody. That one is
//! the supervisor of the node.

use super::locks::{AtomicU64, Mutex, MutexGuard, Ordering, PoisonError};

/// The value, and the number of the turn that goes on.
#[derive(Debug)]
pub(super) struct Turns<T> {
    /// It is counted on at the end of a turn too, so there are numbers that no turn has.
    now: AtomicU64,
    held: Mutex<T>,
}

/// The number of a turn. No other turn has the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Number(u64);

impl<T> Turns<T> {
    /// Nobody has a turn yet.
    pub(super) fn at(held: T) -> Self {
        Self {
            now: AtomicU64::new(0),
            held: Mutex::new(held),
        }
    }

    /// Ends the turn that goes on, and begins another.
    pub(super) fn next(&self) -> Number {
        Number(self.now.fetch_add(1, Ordering::AcqRel) + 1)
    }

    /// Ends the turn that goes on, whoever has it.
    pub(super) fn end(&self) {
        self.now.fetch_add(1, Ordering::AcqRel);
    }

    /// Ends this turn, unless it is over.
    pub(super) fn leave(&self, turn: Number) {
        let (done, not) = (Ordering::AcqRel, Ordering::Acquire);
        let _ = self.now.compare_exchange(turn.0, turn.0 + 1, done, not);
    }

    pub(super) fn is_over(&self, turn: Number) -> bool {
        self.now.load(Ordering::Acquire) != turn.0
    }

    /// Does `act` with the value when it is still this turn, and gives `None` when it is not. `act` waits for nothing, and
    /// so nobody waits long for the lock.
    ///
    /// The number is looked at under the lock. So once a later turn has done anything, no earlier one does.
    pub(super) fn act<R>(&self, turn: Number, act: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut held = self.lock();
        (!self.is_over(turn)).then(|| act(&mut held))
    }

    /// The value, for whoever needs no turn at it.
    pub(super) fn lock(&self) -> MutexGuard<'_, T> {
        // What a panic leaves half done is for the next turn to find.
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
