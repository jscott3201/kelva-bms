//! What no stored entry of the journal tells yet, and the entries that are on their way to the store.
//!
//! A change of a part is untold until an entry that has it is stored. One that is [held back](super::supervisor) is, and
//! so is one whose entry the store refused. Both count alike, so every change of a part is counted once in what is
//! stored of it. An entry of which nobody knows whether it is stored counts as refused. If it was stored after all, the
//! next one has the same again, so a count can be too high for that and never too low.
//!
//! Only the count and the newest change are kept, and not the entries that were refused. It is the same with the
//! [overruns](Overran) of a scan thread, whose frames are added up, and with what is told of the
//! [clock](super::timekeeping).
//!
//! The supervisor has one end of an entry that is on its way, [`Sent`], and the thread that stores the
//! [entries](super::entries) has the other, [`Message`]. The supervisor never waits for the outcome: it looks whether
//! there is one. An entry whose other end is gone without a word was refused, whatever the reason.

use kelva_runtime::scan::Overran;
use tokio::sync::watch;

use super::supervisor::Change;

/// What entries tell of, one after the other: the changes of one part, or the overruns of one scan thread.
pub(super) trait News: Copy {
    /// Whether an entry that the store refused is followed by another one a minute later, also when there is nothing new.
    /// It is, where the newest entry says how something stands.
    const COMES_AGAIN: bool = true;

    /// This together with what came before it, of which no entry tells.
    fn after(self, earlier: Self) -> Self;
}

/// The newest one goes on from the state before the first one, which is that of the newest stored entry.
impl News for Change {
    fn after(self, earlier: Self) -> Self {
        Self {
            before: earlier.before,
            ..self
        }
    }
}

impl News for Overran {
    fn after(self, earlier: Self) -> Self {
        self.after(earlier)
    }
}

/// The news since the newest entry that is stored. There is one at least, or
/// [none](Untold::of_no_news) where an entry says again how things stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Untold<N> {
    /// All of them in one.
    pub(super) news: N,
    /// How many there are.
    pub(super) count: u64,
    /// Whether the newest has never waited: it was not held back, and no entry of it was refused.
    pub(super) is_new: bool,
    /// Whether the newest had an entry of its own as soon as it was there, whatever became of that.
    pub(super) is_at_once: bool,
    /// Whether one of them at least has had no entry yet, not even one that was refused.
    pub(super) is_untried: bool,
    /// How many entries of them were refused.
    pub(super) refused: u64,
}

impl<N: News> Untold<N> {
    /// How many of them have waited. An entry says so. One that had its entry [at once](Self::is_at_once) is never one of them,
    /// also when the store has refused that: its states would not tell it from a change before it that has waited.
    pub(super) fn held_back(&self) -> u64 {
        self.count - u64::from(self.is_new || self.is_at_once)
    }

    /// Whether there is to be an entry of them, once its time has come.
    pub(super) fn wants_an_entry(&self) -> bool {
        N::COMES_AGAIN || self.is_untried
    }

    /// Something that happens now.
    pub(super) const fn of(news: N) -> Self {
        Self {
            news,
            count: 1,
            is_new: true,
            is_at_once: false,
            is_untried: true,
            refused: 0,
        }
    }

    /// The same for something that has its entry now, however short ago the last one was.
    pub(super) const fn at_once(news: N) -> Self {
        Self {
            is_at_once: true,
            ..Self::of(news)
        }
    }

    /// How things stand, for an entry that is there although nothing has happened.
    pub(super) const fn of_no_news(stands: N) -> Self {
        Self {
            count: 0,
            is_new: false,
            ..Self::of(stands)
        }
    }

    /// These and what came after them. What was before, if anything, is in `earlier`.
    pub(super) fn after(self, earlier: Option<Self>) -> Self {
        let Some(earlier) = earlier else {
            return self;
        };
        Self {
            news: self.news.after(earlier.news),
            count: earlier.count + self.count,
            is_new: self.is_new,
            is_at_once: self.is_at_once,
            is_untried: earlier.is_untried || self.is_untried,
            refused: earlier.refused + self.refused,
        }
    }
}

/// An entry that is to be stored, for whoever stores it. When this is dropped without [a word](Self::confirm), it was refused.
pub(super) struct Message<N> {
    own: Untold<N>,
    /// The entries of the same part or thread that were on their way when this one was made.
    earlier: Vec<Sent<N>>,
    is_stored: watch::Sender<bool>,
}

impl<N: News> Message<N> {
    /// An entry that has `own`, and the other end of it. `earlier` are those that nobody has heard of yet.
    pub(super) fn of(own: Untold<N>, earlier: Vec<Sent<N>>) -> (Self, Sent<N>) {
        let (is_stored, hears) = watch::channel(false);
        let sent = Sent {
            untold: own,
            is_stored: hears,
        };
        let message = Self {
            own,
            earlier,
            is_stored,
        };
        (message, sent)
    }

    /// What the entry is to tell. Ask when nothing before it is on its way any more: what an earlier one was to tell
    /// is for this one when it was refused.
    pub(super) fn untold(&self) -> Untold<N> {
        self.own.after(refused_of(&self.earlier))
    }

    /// How many of the entries before it are still on their way.
    pub(super) fn before_it(&self) -> usize {
        let earlier = self.earlier.iter();
        earlier.filter(|sent| sent.is_on_its_way()).count()
    }

    /// Whether an entry of what this one is to tell is known to be refused. One that is on its way is not.
    pub(super) fn is_known_to_miss_one(&self) -> bool {
        let since_the_stored = self.earlier.iter().rev();
        let mut since_the_stored = since_the_stored.take_while(|sent| !*sent.is_stored.borrow());
        self.own.refused > 0 || since_the_stored.any(|sent| !sent.is_on_its_way())
    }

    /// Says that the store has it.
    pub(super) fn confirm(self) {
        self.is_stored.send_replace(true);
    }
}

/// An entry that is on its way, for whoever sent it.
#[derive(Clone)]
pub(super) struct Sent<N> {
    untold: Untold<N>,
    is_stored: watch::Receiver<bool>,
}

impl<N> Sent<N> {
    /// Whether nobody knows yet what becomes of it.
    pub(super) fn is_on_its_way(&self) -> bool {
        // In this order, because the word can come between the two.
        let is_open = self.is_stored.has_changed().is_ok();
        is_open && !*self.is_stored.borrow()
    }
}

/// What the entries of one part or thread, in their order, leave untold. One of which nobody has heard counts as refused.
pub(super) fn refused_of<N: News>(sent: &[Sent<N>]) -> Option<Untold<N>> {
    sent.iter().fold(None, |earlier, sent| {
        if *sent.is_stored.borrow() {
            // It had what those before it left.
            return None;
        }
        let refused = Untold {
            is_new: false,
            is_untried: false,
            refused: sent.untold.refused + 1,
            ..sent.untold
        };
        Some(refused.after(earlier))
    })
}
