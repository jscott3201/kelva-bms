//! What the requests of one watch hub say of one device.
//!
//! The hub of the stack sends its requests by itself and does not tell the driver how each of them ended. The sink
//! of the [records](super::requests) notes it here, beside the queue of the log, so that a full queue drops nothing
//! of it. All times are the stack's own, because they are held against the time that the hub gives a sample.
//!
//! A renewal of a subscription is not among them. The stack makes it in a task of its own, for no account, so nobody can
//! tell here which hub it was for.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::contract::Outcome;

/// The most requests that are kept until the driver throws them away.
const MOST_KEPT: usize = 1_024;

/// What the end of a request says of the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::bacnet) enum Word {
    /// It answered, also with something that cannot be read.
    Answered,
    /// It turned the request down, which is an answer too.
    Refused,
    /// Nothing came from it that says that it is there.
    NoAnswer,
    /// The request did not get out, or the link failed. That says nothing of the device.
    NeverLeft,
}

impl Word {
    /// The word for a request that ended so. `None` for one that was abandoned, and for what no request to a device ends
    /// with.
    const fn of(outcome: Outcome) -> Option<Self> {
        match outcome {
            Outcome::Answered | Outcome::Unreadable => Some(Self::Answered),
            Outcome::Refused(_) => Some(Self::Refused),
            Outcome::NoAnswer | Outcome::NoRoute | Outcome::Other => Some(Self::NoAnswer),
            Outcome::NotSent | Outcome::LinkFailed => Some(Self::NeverLeft),
            Outcome::Abandoned
            | Outcome::Sent
            | Outcome::AnsweredInPart { .. }
            | Outcome::WrongDevice
            | Outcome::Withheld => None,
        }
    }
}

/// One request that ended, and not by being abandoned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::bacnet) struct Told {
    pub(in crate::bacnet) at: Instant,
    pub(in crate::bacnet) word: Word,
    /// Whether it was a ReadProperty.
    pub(in crate::bacnet) reads_one: bool,
}

/// Requests without an answer, one after the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::bacnet) struct Unanswered {
    pub(in crate::bacnet) in_a_row: u32,
    /// When the last of them ended. `None` while there is none.
    pub(in crate::bacnet) last: Option<Instant>,
}

/// The signs of one device in the requests of one hub.
///
/// It has a lock of its own, which nobody holds while doing anything else.
#[derive(Default)]
pub(in crate::bacnet) struct Signs(Mutex<Noted>);

#[derive(Default)]
struct Noted {
    last: Option<Told>,
    last_but_silence: Option<Told>,
    unanswered: Unanswered,
    /// Those since the driver last threw some away, the oldest first.
    kept: VecDeque<Told>,
    /// Whether one was not kept since then.
    is_full: bool,
    /// The same, until somebody asked.
    is_news: bool,
}

impl Signs {
    /// Notes a request that ended at `at`. The caller is the task of the request. They come in the order of time as long
    /// as one request at a time goes to a device, and everything here relies on that.
    pub(super) fn note(&self, at: Instant, outcome: Outcome, reads_one: bool) {
        let Some(word) = Word::of(outcome) else {
            return;
        };
        let told = Told {
            at,
            word,
            reads_one,
        };
        let mut noted = self.noted();
        noted.last = Some(told);
        if word == Word::NoAnswer {
            let in_a_row = noted.unanswered.in_a_row.saturating_add(1);
            let last = Some(at);
            noted.unanswered = Unanswered { in_a_row, last };
        } else {
            noted.last_but_silence = Some(told);
        }
        if matches!(word, Word::Answered | Word::Refused) {
            noted.unanswered = Unanswered::default();
        }
        if noted.kept.len() < MOST_KEPT {
            noted.kept.push_back(told);
        } else if !noted.is_full {
            noted.is_full = true;
            noted.is_news = true;
        }
    }

    fn noted(&self) -> MutexGuard<'_, Noted> {
        // No code that can panic runs between two changes that belong together.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "only the collection on the watch hub asks")
)]
impl Signs {
    pub(super) fn new() -> Arc<Self> {
        Arc::default()
    }

    /// The last request that ended.
    pub(in crate::bacnet) fn last(&self) -> Option<Told> {
        self.noted().last
    }

    /// The last request that was answered, refused or never left. One without an answer does not change it.
    pub(in crate::bacnet) fn last_but_silence(&self) -> Option<Told> {
        self.noted().last_but_silence
    }

    /// The requests without an answer since the last answer or refusal. One that never left is not among them, and
    /// does not end them.
    pub(in crate::bacnet) fn unanswered(&self) -> Unanswered {
        self.noted().unanswered
    }

    /// The first request after `time` that was answered, among those that are kept.
    pub(in crate::bacnet) fn first_answered_after(&self, time: Instant) -> Option<Told> {
        let noted = self.noted();
        let mut kept = noted.kept.iter();
        kept.find(|told| told.at > time && told.word == Word::Answered)
            .copied()
    }

    /// Throws away every request that ended at `time` or before.
    pub(in crate::bacnet) fn throw_away(&self, time: Instant) {
        let mut noted = self.noted();
        while noted.kept.pop_front_if(|told| told.at <= time).is_some() {
            noted.is_full = false;
        }
    }

    /// Whether a request was not kept because there were too many. It says so once, until some were thrown away and there
    /// were too many again.
    pub(in crate::bacnet) fn has_overflowed(&self) -> bool {
        std::mem::take(&mut self.noted().is_news)
    }
}

#[cfg(test)]
mod tests;
