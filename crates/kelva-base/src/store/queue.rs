//! Whose turn it is to write.
//!
//! SQLite lets one connection write at a time, and does not queue the others: one that finds the lock taken sleeps and
//! tries again, and can lose every time to a job that commits chunk after chunk. So the writers of a [store](super::Store)
//! take turns here before they ask SQLite for its lock.
//!
//! A turn is a value. Whoever has it writes, and the next one has it when it is dropped, also after an error and in a
//! panic. Nothing else ends it.

use std::collections::VecDeque;
use std::time::Duration;

use super::StoreError;
use super::holding::Holding;
use super::locks::{Condvar, Mutex, MutexGuard, PoisonError};
use super::wait::Wait;

/// How many changes of the command lane go ahead in a row of one that waits in the other lane.
const MOST_IN_A_ROW: u32 = 8;

/// Where a writer waits. Each lane is served in the order of arrival.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lane {
    /// For what a person's command waits for. It goes first.
    Command,
    /// For everything else.
    Other,
}

/// The longest that a change has waited in each lane, for its turn and the lock together. One that was refused for its
/// wait counts too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LongestWaits {
    /// In the lane of [`command_writer`](super::Store::command_writer).
    pub command: Duration,
    /// In the lane of every other [`writer`](super::Store::writer).
    pub other: Duration,
}

/// The queue of one store.
#[derive(Debug, Default)]
pub(super) struct Queue {
    line: Mutex<Line>,
    /// Told whenever the turn goes to somebody else.
    moved: Condvar,
    /// Who holds the lock. Never locked together with the line.
    holding: Mutex<Holding>,
}

/// Who writes, and who waits. While nobody has the turn, nobody waits.
#[derive(Debug, Default)]
pub(super) struct Line {
    /// The number of whoever comes next.
    next: u64,
    turn: Option<u64>,
    commands: VecDeque<u64>,
    others: VecDeque<u64>,
    /// How many changes of the command lane have gone ahead of the one that waits first in the other.
    ahead: u32,
    longest: LongestWaits,
}

impl Line {
    /// Puts one more at the end of `lane`, and gives its number. It has the turn at once when nobody else has.
    pub(super) fn arrive(&mut self, lane: Lane) -> u64 {
        let number = self.next;
        self.next += 1;
        self.lane(lane).push_back(number);
        if self.turn.is_none() {
            self.pass_on();
        }
        number
    }

    /// Takes the one with this number out of `lane`, which waits no more.
    pub(super) fn leave(&mut self, lane: Lane, number: u64) {
        self.lane(lane).retain(|waits| *waits != number);
        if self.others.is_empty() {
            self.ahead = 0;
        }
    }

    /// Ends the turn, and gives the next one to whoever is to have it.
    pub(super) fn pass_on(&mut self) {
        let nobody_waits = self.others.is_empty();
        if !self.commands.is_empty() && (nobody_waits || self.ahead < MOST_IN_A_ROW) {
            self.ahead = if nobody_waits { 0 } else { self.ahead + 1 };
            self.turn = self.commands.pop_front();
        } else {
            self.ahead = 0;
            self.turn = self.others.pop_front();
        }
    }

    pub(super) const fn has_turn(&self, number: u64) -> bool {
        matches!(self.turn, Some(has_it) if has_it == number)
    }

    const fn lane(&mut self, lane: Lane) -> &mut VecDeque<u64> {
        match lane {
            Lane::Command => &mut self.commands,
            Lane::Other => &mut self.others,
        }
    }
}

impl Queue {
    /// Waits until it is the turn of this change, which `by` makes.
    ///
    /// # Errors
    ///
    /// [`StoreError::Busy`] when nothing is left of `wait`, also when the one in front never ends. It waits no more then.
    pub(super) fn turn(
        &self,
        lane: Lane,
        by: &'static str,
        wait: &Wait,
    ) -> Result<Turn<'_>, StoreError> {
        let mut line = self.lock();
        let number = line.arrive(lane);
        while !line.has_turn(number) {
            let left = wait.left();
            if left.is_zero() {
                line.leave(lane, number);
                drop(line);
                self.holding().has_kept_one_out();
                return Err(StoreError::Busy);
            }
            let woken = self.moved.wait_timeout(line, left);
            line = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        drop(line);
        self.holding().begins(by);
        Ok(Turn(self))
    }

    /// What is known of the lock.
    pub(super) fn holding(&self) -> MutexGuard<'_, Holding> {
        // Nothing that changes it panics halfway.
        self.holding.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that a change has waited for this long.
    pub(super) fn has_waited(&self, lane: Lane, waited: Duration) {
        let longest = &mut self.lock().longest;
        let longest = match lane {
            Lane::Command => &mut longest.command,
            Lane::Other => &mut longest.other,
        };
        *longest = waited.max(*longest);
    }

    /// The longest waits since this was last asked.
    pub(super) fn take_longest(&self) -> LongestWaits {
        std::mem::take(&mut self.lock().longest)
    }

    fn lock(&self) -> MutexGuard<'_, Line> {
        // Every change of it is one step that does not panic, so the line is whole.
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The right to write, until it is dropped.
#[derive(Debug)]
#[must_use = "the turn ends when this is dropped"]
pub(super) struct Turn<'queue>(&'queue Queue);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.holding().ends();
        self.0.lock().pass_on();
        self.0.moved.notify_all();
    }
}

#[cfg(test)]
impl Queue {
    /// How many wait in each lane, the command lane first, and whether somebody has the turn.
    pub(super) fn who_waits(&self) -> (usize, usize, bool) {
        let line = self.lock();
        let is_taken = line.turn.is_some();
        (line.commands.len(), line.others.len(), is_taken)
    }
}
