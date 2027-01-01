//! The turns of those who write into the table: one at a time. A reader takes none.

use super::locks::{Mutex, MutexGuard, PoisonError};

/// Where the writers wait for their turn.
#[derive(Debug, Default)]
pub(super) struct Turns(Mutex<Turn>);

/// What a writer has in its turn, which it keeps through its whole change.
#[derive(Debug, Default)]
pub(super) struct Turn {
    /// The sequence number given last.
    sequence: u64,
}

impl Turns {
    /// Waits for this writer's turn. It ends when the guard goes.
    pub(super) fn wait(&self) -> MutexGuard<'_, Turn> {
        // A writer that panicked swapped nothing in, so every entry is whole. At worst it used up a
        // sequence number.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Turn {
    /// The number of the next sample. The first is 1.
    pub(super) const fn next_number(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }
}
