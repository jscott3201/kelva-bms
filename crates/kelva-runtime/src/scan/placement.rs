//! Which scan thread an instance goes to.

use std::sync::{Arc, Weak};

use kelva_base::id::EquipmentId;

use crate::period::Period;

/// The seconds in which frames are counted. Every period of a fault rule divides them, so that a load is a
/// whole number: a sum of fractions would drift as instances come and go, and no two would be equal.
const SPAN: u64 = 1800;

/// Where the instances are.
///
/// The first instance of a piece of equipment goes to the thread with the fewest frames a second, and to
/// the one with the lowest number when two have as few. The others of that equipment follow it, for as
/// long as one of them is there.
#[derive(Debug)]
pub(super) struct Placement {
    /// How many threads there are. Never zero.
    threads: usize,
    placed: Vec<Placed>,
}

/// Lies beside an instance on its thread. The instance counts there until this is dropped.
#[derive(Debug)]
pub(super) struct Place(#[expect(dead_code, reason = "held to be dropped")] Arc<()>);

#[derive(Debug)]
struct Placed {
    equipment: EquipmentId,
    thread: usize,
    /// How many frames of it are due in a [`SPAN`].
    frames: u64,
    place: Weak<()>,
}

impl Placement {
    /// No instance on any of this many threads.
    pub(super) const fn on(threads: usize) -> Self {
        Self {
            threads,
            placed: Vec::new(),
        }
    }

    /// Finds the thread for an instance of `equipment` that runs once in each `period`. It counts there
    /// from now on.
    pub(super) fn place(&mut self, equipment: EquipmentId, period: Period) -> (usize, Place) {
        self.placed.retain(|it| it.place.strong_count() > 0);
        let its_others = self.placed.iter().find(|it| it.equipment == equipment);
        // Of those with the fewest, `min_by_key` gives the first.
        let thread = its_others.map(|it| it.thread).unwrap_or_else(|| {
            let threads = 0..self.threads;
            threads
                .min_by_key(|&it| self.frames_on(it))
                .unwrap_or_default()
        });
        let place = Arc::new(());
        self.placed.push(Placed {
            equipment,
            thread,
            frames: SPAN / period.seconds(),
            place: Arc::downgrade(&place),
        });
        (thread, Place(place))
    }

    /// How many frames are due on `thread` in a [`SPAN`].
    fn frames_on(&self, thread: usize) -> u64 {
        let there = self.placed.iter().filter(|it| it.thread == thread);
        there.map(|it| it.frames).sum()
    }
}

#[cfg(test)]
mod tests;
