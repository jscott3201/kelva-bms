//! Tells a trouble once when it begins and once when it is over, however often it comes and goes in between.
//!
//! Whoever looks at a thing again and again, such as a device or the room on a disk, hands each look to a [`ToldState`].
//! It gives back the [`Change`] that is to be told, most often none. **What is told is the worst of the last ten minutes**,
//! or of whatever time the caller gives ([`Damping`]). The rule knows nothing of what it is used for: the states are a type
//! of the caller ([`Ranked`]). It asks no clock, waits for nothing and writes nothing.
//!
//! | What a look shows | What is told |
//! | --- | --- |
//! | Worse than what is told | It, at once. While worse states are [held back](Damping::hold_back), nothing. The first look at or after the end of that time tells the state that it shows, if that is worse than what is told, and not the worst one in between |
//! | The same | Nothing |
//! | Better than what is told | The worst state of the last [`better_for`](Damping::better_for), once that time has passed since the look that first showed something better. A look that shows a state as bad as what is told, or a worse one that was held back, begins the time again |
//! | Not known | Nothing. Both times begin anew at the next look that knows the state |
//!
//! A thing that is new begins as told in its [best](Ranked::BEST) state. **When the looks just stop, what was told last stays
//! told for ever.** So whoever no longer looks at a thing says so with [`end`](ToldState::end), and that tells it well at
//! once when something worse was told.
//!
//! # When a state ends
//!
//! A state holds from the look that first shows it until the look that shows another one, or that does not know it. So a
//! thing that is down at one look and well at the next one, 20 minutes later, was down until then, and has to stay well from
//! then on. With fewer looks an end is told later and never earlier, as long as no look misses a bad spell.
//!
//! A device that is offline until second 100, slow until second 300 and online from then on, with a look each second, a
//! worse state held back for one minute and a better one that has to last for ten:
//!
//! | Second | Told | [Since](Change::since) | Why |
//! | --- | --- | --- | --- |
//! | 60 | Offline | 0 | The first minute is over, and it is still so |
//! | 700 | Slow | 100 | Offline ended ten minutes ago. The worst since then was slow |
//! | 900 | Online | 300 | Slow ended ten minutes ago too |
//!
//! # What is counted
//!
//! What came and went in between is only a number ([`Change::changes`]), from a count of the caller's that runs on. A look
//! with a lower number than the one before means that the counting began anew. **That is not noticed when the new count has
//! reached or passed the old one before the next look.** The number that is told is too low then, and the state is right.
//!
//! # Over a start
//!
//! The rule lives in memory. Who wants a trouble told once over a start too stores what [is told](ToldState::told) and
//! begins from it. Both times begin anew then, and what was counted and not told is lost.
//!
//! # How much it keeps
//!
//! At most one time for each state of the set, and a fixed number of fields beside them, however long and often it is asked.
//!
//! ```
//! use std::time::Duration;
//!
//! use kelva_base::clock::Clock;
//! use kelva_base::told_state::{Damping, Ranked, ToldState};
//!
//! #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
//! enum Room {
//!     Enough,
//!     Short,
//! }
//!
//! impl Ranked for Room {
//!     const BEST: Self = Self::Enough;
//! }
//!
//! let damping = Damping {
//!     hold_back: Duration::ZERO,
//!     better_for: Duration::from_secs(600),
//! };
//! let clock = Clock::system();
//! let mut room = ToldState::new(damping, Room::BEST, 0);
//!
//! let now = clock.now();
//! let change = room.look(now, Some(Room::Short), 1).expect("nothing holds it back");
//! assert_eq!((change.before, change.now), (Room::Enough, Room::Short));
//! assert_eq!((change.since, change.changes), (now, 1));
//! assert_eq!(room.look(clock.now(), Some(Room::Short), 1), None);
//! ```
//!
//! The design is the troubleshooting toolbox note, `docs/design/troubleshooting-toolbox.md`, "Health events on the
//! timeline" (AIO-1316).

use std::mem;
use std::time::Duration;

use crate::clock::Moment;

/// The states that a thing can be in, from the best to the worst.
///
/// The order is that of the type, and **a greater state is a worse one**: an enum that derives [`Ord`] names its best state
/// first. "Not known" is none of them, because a look says that with `None`.
///
/// It is meant for an enum. A [`ToldState`] keeps up to one time for each value of the type, so a type with many values,
/// such as a number, takes memory for as many.
pub trait Ranked: Copy + Ord {
    /// The best state: no value of the type is less. It is what is told of a new thing, and what an
    /// [end by the caller](ToldState::end) tells.
    const BEST: Self;
}

/// The two times by which a change is held back. Both are the caller's, and measured on the boot clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damping {
    /// For how long a worse state is held back from the look on that knows the state for the first time: after a start, and
    /// each time after "not known". With zero it is told at the look that shows it.
    pub hold_back: Duration,
    /// How long the thing has to be better than what is told before that is told. What is told then is the worst state of
    /// this time. With zero a better state is told at the look that shows it.
    pub better_for: Duration,
}

/// What is to be told after a look, or after an end by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change<S> {
    /// What was told until now.
    pub before: S,
    /// What is told from now on, and never the same as `before`. A greater one is worse: a trouble begins, or grows. A
    /// lesser one is better: it is over, or eases.
    pub now: S,
    /// The one time of the trouble, as the clock told it at a look.
    ///
    /// - Worse: the look that first showed `now`, without a break since.
    /// - Better: the look that first showed something better than `before`. So it is the end of what was told, and not the
    ///   beginning of `now`. When nobody saw that end, after a start or while the state was not known, it is the first look
    ///   that knew the state again.
    /// - At an end by the caller: the time of that call.
    pub since: Moment,
    /// How often the thing changed since the last of these: a change that was told, an [end by the caller](ToldState::end)
    /// that told nothing, or the start. It stops at the largest number.
    pub changes: u64,
}

/// What is told of one thing, and what is needed to say when that changes.
///
/// # The order of the calls
///
/// Time is the boot clock of the [`Moment`] that a call brings. The time of day decides nothing, and comes back with what is
/// told. A call with an earlier boot time than the one before counts as made at the time of the one before. Moments of two
/// runs of the boot clock have no order, so a new run has a new rule.
#[derive(Clone, Debug)]
pub struct ToldState<S> {
    damping: Damping,
    told: S,
    /// `None` while the state is not known.
    known: Option<Known<S>>,
    last_call: Option<Moment>,
    /// The caller's number at the last look.
    last_count: u64,
    /// How many changes were counted and not told.
    untold: u64,
}

impl<S: Ranked> ToldState<S> {
    /// A rule that has told `told`: the [best](Ranked::BEST) state for a new thing, or what was stored.
    ///
    /// `count` is the caller's running number of changes at this moment. What it has counted up to here is not told.
    #[must_use]
    pub const fn new(damping: Damping, told: S, count: u64) -> Self {
        Self {
            damping,
            told,
            known: None,
            last_call: None,
            last_count: count,
            untold: 0,
        }
    }

    /// Takes a look: at `at` the thing was in `state`, or `None` when that is not known. Gives back what is to be told now.
    ///
    /// `count` is how often the thing has changed, as a number that runs on. A lower one than at the look before means that
    /// the counting began anew, and then all of it is new. A caller without a count gives 0 each time.
    #[must_use = "a change that nobody writes down is never told"]
    pub fn look(&mut self, at: Moment, state: Option<S>, count: u64) -> Option<Change<S>> {
        let at = self.in_order(at);
        let new = count.checked_sub(self.last_count).unwrap_or(count);
        self.untold = self.untold.saturating_add(new);
        self.last_count = count;
        let Some(state) = state else {
            self.known = None;
            return None;
        };
        let known = self.known.get_or_insert_with(|| Known::from(at, state));
        known.shows(at, state);
        let (now, since) = if state > self.told {
            if !has_passed(self.damping.hold_back, known.first, at) {
                return None;
            }
            (state, known.began)
        } else {
            let since = known.better_than(self.told)?;
            if !has_passed(self.damping.better_for, since, at) {
                return None;
            }
            (known.worst_of_the_last(self.damping.better_for, at), since)
        };
        Some(self.tell(now, since))
    }

    /// Ends it by the caller's word: the thing is no longer there, or nobody looks at it any more. The reason is the
    /// caller's to keep.
    ///
    /// When something worse than the best state was told, this gives back the change to the best one, at once and also while
    /// the state is not known. Otherwise it gives nothing, and what was counted is dropped. The rule goes on as that of a
    /// new thing, and counts on from the last number that it was given.
    #[must_use = "a change that nobody writes down is never told"]
    pub fn end(&mut self, at: Moment) -> Option<Change<S>> {
        let at = self.in_order(at);
        self.known = None;
        if self.told > S::BEST {
            return Some(self.tell(S::BEST, at));
        }
        self.untold = 0;
        None
    }

    /// What is told now: where a rule begins that takes over from this one.
    #[must_use]
    pub const fn told(&self) -> S {
        self.told
    }

    /// Since when the thing is better than what is told. The [time that this has to last](Damping::better_for) runs from
    /// there. `None` while it is as bad or worse, while its state is not known, and while the best state is told.
    #[must_use]
    pub fn better_since(&self) -> Option<Moment> {
        self.known.as_ref()?.better_than(self.told)
    }

    /// `at`, or the time of the call before when that is later.
    fn in_order(&mut self, at: Moment) -> Moment {
        let last = self.last_call;
        let last = last.filter(|last| last.monotonic() > at.monotonic());
        *self.last_call.insert(last.unwrap_or(at))
    }

    fn tell(&mut self, now: S, since: Moment) -> Change<S> {
        Change {
            before: mem::replace(&mut self.told, now),
            now,
            since,
            changes: mem::take(&mut self.untold),
        }
    }
}

/// What the looks have shown since the state became known.
#[derive(Clone, Debug)]
struct Known<S> {
    /// The first of these looks.
    first: Moment,
    /// What the last one showed, and the look that first showed it, without a break since.
    state: S,
    began: Moment,
    /// States that are over, each with the look that first showed another one. The worst comes first, and each one ended
    /// after those before it. One that ended before a worse one did is left out: whatever it could decide, the worse one
    /// decides.
    ended: Vec<(S, Moment)>,
}

impl<S: Ranked> Known<S> {
    const fn from(first: Moment, state: S) -> Self {
        Self {
            first,
            state,
            began: first,
            ended: Vec::new(),
        }
    }

    fn shows(&mut self, at: Moment, state: S) {
        if state == self.state {
            return;
        }
        let over = mem::replace(&mut self.state, state);
        self.began = at;
        self.ended.retain(|(worse, _)| *worse > over);
        self.ended.push((over, at));
    }

    /// Since when the thing is better than `told`, if it is.
    fn better_than(&self, told: S) -> Option<Moment> {
        let as_bad = self.ended.iter().rev().find(|(state, _)| *state >= told);
        (self.state < told).then(|| as_bad.map_or(self.first, |(_, ended)| *ended))
    }

    /// The worst state of this time up to `at`. One whose end is exactly so long ago is no longer in it.
    fn worst_of_the_last(&self, time: Duration, at: Moment) -> S {
        let mut ended = self.ended.iter();
        let worst = ended.find(|(_, ended)| !has_passed(time, *ended, at));
        worst.map_or(self.state, |(state, _)| self.state.max(*state))
    }
}

/// Whether `time` has passed since `since`, on the boot clock.
fn has_passed(time: Duration, since: Moment, at: Moment) -> bool {
    let passed = at.monotonic().checked_duration_since(since.monotonic());
    passed.is_some_and(|passed| passed >= time)
}

#[cfg(test)]
mod tests;
