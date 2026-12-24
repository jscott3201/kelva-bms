//! What the scan threads have captured, on its way to the state writer.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kelva_base::journal::NotAppended;
use kelva_base::store::{ChangeError, MOST_BYTES, MOST_STEPS};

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
    /// Whether a writer has some of them, and has not said yet what became of those.
    are_out: bool,
    /// Why the writer has given up.
    failed: Option<Failure>,
}

/// Why a change of a stop is not known to be in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    /// It was not tried, because the stop had no time left for it.
    NoTime,
    /// What came of it.
    Of(ChangeError<NotAppended>),
}

impl From<ChangeError<NotAppended>> for Failure {
    fn from(why: ChangeError<NotAppended>) -> Self {
        Self::Of(why)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTime => f.write_str("there was no time left for it"),
            Self::Of(why) => why.fmt(f),
        }
    }
}

/// Snapshots that are not known to be in the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    /// How many fault rules that is.
    pub rules: usize,
    /// Whether the store may have some of them all the same, or may still get them, because nobody knows how a change ended.
    /// When this is false, none of these rules has a snapshot for the next start.
    pub may_be_stored: bool,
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
        list.are_out = count > 0;
        list.waiting.drain(..count).collect()
    }

    /// Those that were taken out last are in the store, and this is how many there were.
    pub(super) fn stored(&self, count: usize) {
        let mut list = self.list();
        list.stored += count;
        list.are_out = false;
    }

    /// Those that were taken out last are not known to be in the store, and the writer stores no more.
    pub(super) fn failed(&self, why: Failure) {
        self.list().failed = Some(why);
    }

    /// What is not known to be in the store. `None` when nothing is missing. Ask after the writer has stopped, or was given
    /// up. One that was given up may still store what it has, and this says something else then.
    #[must_use]
    pub fn lost(&self) -> Option<Lost> {
        let list = self.list();
        let rules = list.captured - list.stored;
        let (may_be_stored, why) = match &list.failed {
            Some(why) => {
                let is_not_known = matches!(why, Failure::Of(ChangeError::NotKnown(_)));
                (is_not_known, why.to_string())
            }
            // It hangs, or it died of a panic.
            None if list.are_out => (
                true,
                "the state writer did not say what came of them".to_owned(),
            ),
            None => (false, "no state writer came to it".to_owned()),
        };
        (rules > 0).then_some(Lost {
            rules,
            may_be_stored,
            why,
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
