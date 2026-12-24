//! What the scan threads have captured, on its way to the state writer.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kelva_base::store::{MOST_BYTES, MOST_STEPS};

use crate::snapshot::{Snapshot, ThisStart};

/// The snapshots of one start of the node. A clone is the same.
///
/// A scan thread puts each snapshot in as soon as it has it. So what it has captured is here also when nobody waits for the
/// rest, or when another scan thread has died. The list has one lock. Whoever holds it moves some snapshots or changes a
/// number, and waits for nothing: neither the store nor a digest is ever in the way of a scan thread.
#[derive(Clone, Debug)]
pub struct Captures(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    start: ThisStart,
    list: Mutex<List>,
}

#[derive(Debug, Default)]
struct List {
    /// Those that no writer has taken yet.
    waiting: VecDeque<Snapshot>,
    /// How many there ever were, and how many of them are in the store.
    captured: usize,
    stored: usize,
    /// Why the writer has given up.
    failed: Option<String>,
}

/// Snapshots that are not known to be in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    /// How many fault rules have none for the next start.
    pub rules: usize,
    /// Why, in words for a person.
    pub why: String,
}

impl Captures {
    /// None yet of `start`, which is the one that captures.
    #[must_use]
    pub fn of(start: ThisStart) -> Self {
        let list = Mutex::default();
        Self(Arc::new(Shared { start, list }))
    }

    /// The start that captures.
    pub(crate) fn start(&self) -> &ThisStart {
        &self.0.start
    }

    /// Adds one.
    pub(crate) fn put(&self, snapshot: Snapshot) {
        let mut list = self.list();
        list.waiting.push_back(snapshot);
        list.captured += 1;
    }

    /// Takes as many out as fit into one change. None when there are no more.
    pub(super) fn take(&self) -> Vec<Snapshot> {
        let mut list = self.list();
        let mut bytes = 0;
        let fits = |snapshot: &&Snapshot| {
            bytes += snapshot.bytes();
            bytes <= MOST_BYTES
        };
        let count = list.waiting.iter().take(MOST_STEPS).take_while(fits);
        let count = count.count();
        list.waiting.drain(..count).collect()
    }

    /// So many more of those that were taken out are in the store.
    pub(super) fn stored(&self, count: usize) {
        self.list().stored += count;
    }

    /// The writer stores no more, for this reason.
    pub(super) fn failed(&self, why: String) {
        self.list().failed = Some(why);
    }

    /// What is not known to be in the store. `None` when nothing is missing. Ask after the writer has stopped, or was given
    /// up.
    #[must_use]
    pub fn lost(&self) -> Option<Lost> {
        let list = self.list();
        let rules = list.captured - list.stored;
        let why = list.failed.clone();
        (rules > 0).then(|| Lost {
            rules,
            why: why.unwrap_or_else(|| "no state writer came to it".to_owned()),
        })
    }

    /// Takes everything out that is there now.
    #[cfg(test)]
    pub(crate) fn all(&self) -> Vec<Snapshot> {
        self.list().waiting.drain(..).collect()
    }

    fn list(&self) -> MutexGuard<'_, List> {
        // Nothing in here can panic halfway.
        self.0.list.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
