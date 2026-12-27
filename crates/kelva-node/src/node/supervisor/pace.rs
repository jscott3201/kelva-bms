//! At most one entry a minute in the journal for a part that keeps changing, one an hour for a part that keeps failing and
//! that nothing parks, and one a minute until the store has what is to be told of it.
//!
//! The journal keeps every entry for good, and a part that hangs and goes on again and again would fill it. A change that
//! comes within a minute of the last entry of its part is held back, and so is one that comes while nobody knows yet
//! whether that entry is stored. When the minute is over, one entry has the state that holds then, and how many changes
//! were held back. The one that it tells of can be one of them. The log has each.
//!
//! An entry that the store refused leaves the part [untold](super::super::untold). So a minute later there is another one,
//! with the state that holds then, also when nothing has changed since. Otherwise the journal could say for days that a
//! part runs which hangs.
//!
//! # A part that fails again and again
//!
//! A part that fails too often is parked, and so has no more to tell. Nothing parks one without a [restart
//! limit](kelva_base::supervision::ChildSpec::restart_limit), and nothing parks any part for restarts that do not count
//! toward its limit, because a disk held it up. On a bad day that is a restart a minute. So the first three
//! [failures](Pace::fails_again) of this kind in an hour are told like any other. From the fourth on there is one entry an
//! hour, with the state that holds then and the count, until an hour has passed without such a failure. An entry that the
//! store refuses has the next one a minute later all the same: that one takes its place.
//!
//! A failure that does count toward the limit never waits for that hour. It may wait for its minute, as in any part, and the
//! fourth of the others can come before that is over. So from the first of the others on, nothing that counts [is held
//! back](Pace::hurries), whether it comes then or waits already. The limit parks the part before that makes many entries.
//!
//! # What else has this pace
//!
//! The overruns of a scan thread have the same minute, and none of them has its entry at once. So do the changes of the trust
//! in the clock, and its steps. A refused entry of steps has none after it before there is another step. The trust has one
//! more at the [stop](Pace::once_more), however short ago the last one was.

use std::mem::take;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;

use super::super::untold::{Message, News, Sent, Untold, refused_of};

/// The shortest time between two entries of one part or scan thread, unless something happens that is never held back.
/// The boot clock counts it, also while the machine sleeps.
const MINUTE: Duration = Duration::from_secs(60);

/// The same for a part that [keeps failing](Pace::keeps_failing), and the time in which that counts.
const HOUR: Duration = Duration::from_secs(3600);

/// What the journal is to have of one part or scan thread, and when.
pub(in crate::node) struct Pace<N> {
    /// When the last entry was made, whatever became of it.
    last: Option<MonotonicTime>,
    /// What no entry has, and what the refused ones had.
    untold: Option<Untold<N>>,
    /// The entries that nobody has heard of. There is one at most, and those that were made [at once](Self::at_once).
    sent: Vec<Sent<N>>,
    /// When the part last failed [without a limit to that](Self::fails_again), the oldest first.
    failed: [Option<MonotonicTime>; 3],
    /// Whether the last one of these was a fourth in an hour, or came within an hour of one that was.
    is_often: bool,
    /// Whether a failure that counts toward the limit of the part is among what no entry has.
    has_one_that_counts: bool,
}

impl<N> Default for Pace<N> {
    fn default() -> Self {
        Self {
            last: None,
            untold: None,
            sent: Vec::new(),
            failed: [None; 3],
            is_often: false,
            has_one_that_counts: false,
        }
    }
}

impl<N: News> Pace<N> {
    /// Takes what a look at `now` has found, which can be nothing at all. Gives the entry that is to be stored, if
    /// one is due.
    ///
    /// The entry goes on from the state that the newest stored one has, also when that holds again: it is there for the
    /// count. The minute begins with it, whether the store takes it or not, so a store that refuses every entry is asked
    /// no more often.
    pub(in crate::node) fn look(
        &mut self,
        news: Option<N>,
        now: MonotonicTime,
    ) -> Option<Message<N>> {
        self.hear();
        let found = news.map(|news| Untold::of(news).after(self.untold));
        self.untold = found.or(self.untold);
        let pause = self.pause(now);
        let is_over = |at| now.checked_duration_since(at) >= Some(pause);
        let is_due = self.untold.is_some_and(|untold| untold.wants_an_entry());
        if is_due && self.sent.is_empty() && self.last.is_none_or(is_over) {
            return Some(self.tell(self.untold?, now));
        }
        if let Some(untold) = &mut self.untold {
            untold.is_new = false;
        }
        None
    }

    /// Takes news that have their entry now, whenever the last one was and whatever becomes of it. What was held back
    /// goes with it. The minute begins with it as well.
    ///
    /// It is for a part that ended without being asked or is parked, and for a failure that [hurries](Self::hurries). One that
    /// a person stops is never held back either, and there is none yet.
    pub(in crate::node) fn at_once(&mut self, news: N, now: MonotonicTime) -> Message<N> {
        self.hear();
        self.tell(Untold::at_once(news).after(self.untold), now)
    }

    /// The same for how things stand when nothing has changed. What was held back goes with it, and it does not count.
    pub(in crate::node) fn once_more(&mut self, stands: N, now: MonotonicTime) -> Message<N> {
        self.hear();
        self.tell(Untold::of_no_news(stands).after(self.untold), now)
    }

    /// Takes in that the part has failed `now` and is started again, and that no number of such failures parks it.
    pub(in crate::node) fn fails_again(&mut self, now: MonotonicTime) {
        let [first, second, last] = self.failed;
        let is_in_the_hour = |at: Option<_>| at.is_some_and(|at| is_within_the_hour(at, now));
        self.is_often = is_in_the_hour(first) || (self.is_often && is_in_the_hour(last));
        self.failed = [second, last, Some(now)];
    }

    /// Whether the part has [failed](Self::fails_again) for a fourth time in an hour, and no hour has passed since without a
    /// failure.
    pub(in crate::node) fn keeps_failing(&self, now: MonotonicTime) -> bool {
        let last = self.failed[2];
        self.is_often && last.is_some_and(|at| is_within_the_hour(at, now))
    }

    /// Whether a failure `now` has its entry at once because one is untold that counts toward the limit of the part: this one,
    /// when it `counts`, or one before it. It is so for an hour after each failure [without a limit to
    /// that](Self::fails_again), since each of those can be the one that makes the next entry wait for an hour.
    pub(in crate::node) fn hurries(&mut self, counts: bool, now: MonotonicTime) -> bool {
        self.has_one_that_counts |= counts;
        let can_be_slow = self.failed[2].is_some_and(|at| is_within_the_hour(at, now));
        self.has_one_that_counts && can_be_slow
    }

    /// Whether an entry is on its way to the store.
    pub(in crate::node) fn has_one_on_its_way(&mut self) -> bool {
        self.hear();
        !self.sent.is_empty()
    }

    /// The shortest time between the last entry and the next.
    fn pause(&self, now: MonotonicTime) -> Duration {
        let is_refused = self.untold.is_some_and(|untold| untold.refused > 0);
        if self.keeps_failing(now) && !is_refused {
            HOUR
        } else {
            MINUTE
        }
    }

    /// Whether something waits for an entry. What is on its way to the store does not.
    pub(in crate::node) fn waits(&mut self) -> bool {
        self.hear();
        self.untold.is_some()
    }

    fn tell(&mut self, untold: Untold<N>, now: MonotonicTime) -> Message<N> {
        let (message, sent) = Message::of(untold, self.sent.clone());
        self.sent.push(sent);
        self.untold = None;
        self.has_one_that_counts = false;
        self.last = Some(now);
        message
    }

    /// Hears what became of the entries, once that is known of each.
    fn hear(&mut self) {
        if !self.sent.iter().any(Sent::is_on_its_way) {
            self.untold = self.left();
        }
    }

    /// Takes what no stored entry has. One that is still on its way counts as refused.
    pub(in crate::node) fn left(&mut self) -> Option<Untold<N>> {
        let refused = refused_of(&take(&mut self.sent));
        let untold = self.untold.take().map(|untold| untold.after(refused));
        untold.or(refused)
    }
}

/// Whether `at` is in the hour that ends `now`.
fn is_within_the_hour(at: MonotonicTime, now: MonotonicTime) -> bool {
    now.checked_duration_since(at).unwrap_or_default() < HOUR
}
