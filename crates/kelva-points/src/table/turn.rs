//! The turns of those who write into the table: one at a time. A reader takes none.
//!
//! The driver's side writes whenever its turn comes. A service of the node writes only while the run that it belongs to
//! may act, and **its pass is looked at when the turn has come, never before.** A run can be given up while it waits
//! here. One that looked before would then put its value over that of the run after it.

use std::collections::BTreeMap;

use super::locks::{Mutex, MutexGuard, Pass, PoisonError};
use super::publishing::{NoHandle, Publisher};

/// Where the writers wait for their turn.
#[derive(Debug)]
pub(super) struct Turns(Mutex<Turn>);

/// What a writer has in its turn, which it keeps through its whole change.
///
/// Nothing but [`Turns`] makes one, so a writer that shows a turn has waited for it. That is why it has no `Default`.
#[derive(Debug)]
pub(super) struct Turn {
    /// The sequence number given last.
    sequence: u64,
    /// The pass of each publisher's last handle, good or over.
    passes: BTreeMap<Publisher, Pass>,
}

impl Default for Turns {
    fn default() -> Self {
        Self(Mutex::new(Turn {
            sequence: 0,
            passes: BTreeMap::new(),
        }))
    }
}

impl Turns {
    /// Waits for this writer's turn. It ends when the guard goes.
    pub(super) fn wait(&self) -> MutexGuard<'_, Turn> {
        // A writer that panicked swapped nothing in, so every entry is whole. At worst it used up a
        // sequence number.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The same for the run of a service that `pass` is of. `None` when that run is over by the time its turn comes.
    pub(super) fn wait_with(&self, pass: &Pass) -> Option<MutexGuard<'_, Turn>> {
        let turn = self.wait();
        pass.is_good().then_some(turn)
    }

    /// Makes the run that `pass` is of the one that writes for `publisher`.
    ///
    /// After that no run before it writes: its pass was over in this turn, and it looks at it in a later one.
    ///
    /// # Errors
    ///
    /// [`NoHandle::PassIsOver`], and [`NoHandle::StillPublishing`] while the run before it may act.
    pub(super) fn admit(&self, publisher: Publisher, pass: &Pass) -> Result<(), NoHandle> {
        let mut turn = self.wait_with(pass).ok_or(NoHandle::PassIsOver)?;
        if turn.passes.get(&publisher).is_some_and(Pass::is_good) {
            return Err(NoHandle::StillPublishing(publisher));
        }
        turn.passes.insert(publisher, pass.clone());
        Ok(())
    }
}

impl Turn {
    /// The number of the next sample. The first is 1.
    pub(super) const fn next_number(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }
}
