//! The copy of the health for whoever may not wait for the driver.
//!
//! [`Board::health`] waits for the one lock of the board, and an order that hangs can hold that for good. So the driver
//! leaves a copy outside of it. It has a lock of its own, which is held for as long as a pointer takes to change hands, and
//! nobody waits for anything meanwhile.
//!
//! The task of the driver leaves one every [`EVERY`], and one at once when the state of the network changes. No order
//! leaves any, so none takes longer for it. The task does not wait for the lock of the board either: when somebody has that
//! just then, the next copy comes a second later. So a copy is one or two seconds old at most for as long as nothing hangs.
//! The last one says that the driver was stopped.

use std::convert::Infallible;
use std::mem;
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

impl Board {
    /// The copy that was left last. This waits for no order.
    pub(in crate::bacnet) fn health_copy(&self) -> Arc<HealthCopy> {
        Arc::clone(&self.left.lock())
    }

    /// Leaves a copy of `state`, which the caller has the lock of. So no copy ever takes the place of a newer one.
    pub(super) fn leave(&self, state: &State) {
        let copy = HealthCopy {
            health: health_of(&self.settings, state),
            at: self.clock.now(),
        };
        let before = mem::replace(&mut *self.left.lock(), Arc::new(copy));
        // The lock of the copy is free again.
        drop(before);
    }

    /// Leaves a copy now and then, for as long as this is polled. Nothing is lost when it is dropped.
    pub(in crate::bacnet) async fn leave_copies(&self) -> Infallible {
        loop {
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
