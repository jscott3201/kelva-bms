//! What an applier hears of, from whoever publishes and from the subsystems.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::MonotonicTime;

use super::NotTaken;

/// Everything that was told and not yet taken. It has a bound: one answer at most for each subsystem, and all that was
/// published is one.
#[derive(Default)]
pub(crate) struct Told {
    news: Mutex<News>,
    is_there: Condvar,
}

#[derive(Default)]
pub(super) struct News {
    pub(super) answers: Vec<Answered>,
    pub(super) published: Option<Published>,
    /// Somebody wants the head to be given again.
    pub(super) asked_again: bool,
}

/// What a subsystem says of a revision that it was given.
pub(super) struct Answered {
    /// Its place among the subsystems.
    pub(super) at: usize,
    pub(super) revision: u64,
    pub(super) answer: Result<(), NotTaken>,
}

/// What was published since somebody has looked.
#[derive(Clone, Copy)]
pub(super) struct Published {
    /// When the first of them was.
    pub(super) since: MonotonicTime,
    /// The number of the newest that is stored.
    pub(super) revision: Option<u64>,
    /// Whether there is one of which nobody knows whether it is stored.
    pub(super) is_unsure: bool,
}

impl Told {
    /// That a publish has ended `at` this time, with this revision. `None` when nobody knows whether it is stored.
    pub(crate) fn published(&self, revision: Option<u64>, at: MonotonicTime) {
        let mut news = self.news();
        let before = news.published;
        news.published = Some(Published {
            since: before.map_or(at, |it| it.since),
            revision: before.and_then(|it| it.revision).max(revision),
            is_unsure: revision.is_none() || before.is_some_and(|it| it.is_unsure),
        });
        self.is_there.notify_all();
    }

    pub(super) fn answered(&self, answer: Answered) {
        self.news().answers.push(answer);
        self.is_there.notify_all();
    }

    pub(super) fn asked_again(&self) {
        self.news().asked_again = true;
        self.is_there.notify_all();
    }

    pub(super) fn take(&self) -> News {
        std::mem::take(&mut *self.news())
    }

    /// Waits until something is there, or until `most` is over.
    pub(super) fn wait(&self, most: Duration) {
        let news = self.news();
        let waited = self
            .is_there
            .wait_timeout_while(news, most, |news| news.is_empty());
        drop(waited);
    }

    /// Whoever panicked with the lock has left each of the news whole.
    fn news(&self) -> MutexGuard<'_, News> {
        self.news.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl News {
    fn is_empty(&self) -> bool {
        self.answers.is_empty() && self.published.is_none() && !self.asked_again
    }
}
