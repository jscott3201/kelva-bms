//! The copy of the health for whoever may not wait for the driver.
//!
//! [`Board::health`] waits for the one lock of the board, and an order that hangs can hold that for good. So the driver
//! leaves a copy outside of it. It has a lock of its own, which is held for as long as a pointer takes to change hands, and
//! nobody waits for anything meanwhile.
//!
//! Whoever [changes](Changing) the state of the network or of its device leaves one with that. The task of the driver leaves
//! one every [`EVERY`] besides, for the counts. It does not wait for the lock of the board for that: when somebody has it
//! just then, the next copy comes a second later. So a copy has every change of a state, and its counts are one or two
//! seconds old at most for as long as nothing hangs. The last one says that the driver was stopped.

use std::convert::Infallible;
use std::mem;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use tokio::time::sleep;

use super::state::State;
use super::{Board, health_of};
use crate::contract::HealthCopy;

/// The time between two copies.
const EVERY: Duration = Duration::from_secs(1);

/// Where the copies are left.
pub(super) struct Left(Mutex<Arc<HealthCopy>>);

impl Left {
    pub(super) fn first(copy: HealthCopy) -> Self {
        Self(Mutex::new(Arc::new(copy)))
    }

    fn lock(&self) -> MutexGuard<'_, Arc<HealthCopy>> {
        // A pointer is whole after any panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The state in the hand of somebody who may change it. When what the network or its device is has changed by the time that
/// this is dropped, that is in a copy before anybody else has the lock.
pub(super) struct Changing<'a> {
    board: &'a Board,
    state: MutexGuard<'a, State>,
    before: (u64, u64),
}

/// How often the network and its device have changed what they are.
const fn changes(state: &State) -> (u64, u64) {
    (state.changes, state.device.changes)
}

impl Deref for Changing<'_> {
    type Target = State;

    fn deref(&self) -> &State {
        &self.state
    }
}

impl DerefMut for Changing<'_> {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl Drop for Changing<'_> {
    fn drop(&mut self) {
        if changes(&self.state) != self.before {
            self.board.leave(&self.state);
        }
    }
}

impl Board {
    pub(super) fn changing<'a>(&'a self, state: MutexGuard<'a, State>) -> Changing<'a> {
        Changing {
            board: self,
            before: changes(&state),
            state,
        }
    }

    /// The copy that was left last. This waits for no order.
    pub(in crate::bacnet) fn health_copy(&self) -> Arc<HealthCopy> {
        Arc::clone(&self.left.lock())
    }

    /// Leaves a copy of `state`, which the caller has the lock of. So no copy ever takes the place of a newer one.
    fn leave(&self, state: &State) {
        let copy = HealthCopy {
            health: health_of(&self.settings, state, self.log.dropped()),
            at: self.clock.now(),
        };
        let before = mem::replace(&mut *self.left.lock(), Arc::new(copy));
        // The lock of the copy is free again.
        drop(before);
    }

    /// Leaves a copy now and then, for as long as this is polled, and writes down the requests that ended since the
    /// last one. Nothing is lost when it is dropped.
    pub(in crate::bacnet) async fn leave_copies(&self) -> Infallible {
        loop {
            self.log.take_in();
            self.leave_one_if_free();
            sleep(EVERY).await;
        }
    }

    /// Leaves a copy, unless somebody has the lock of the board.
    fn leave_one_if_free(&self) {
        match self.state.try_lock() {
            Ok(state) => self.leave(&state),
            // As for everybody else who takes the lock.
            Err(TryLockError::Poisoned(state)) => self.leave(&state.into_inner()),
            Err(TryLockError::WouldBlock) => {}
        }
    }
}
