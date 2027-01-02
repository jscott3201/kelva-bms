//! The rule once more, from its words alone. It keeps every look, and works each answer out from the whole list.

use super::*;

#[derive(Clone)]
struct Look<S> {
    at: Moment,
    state: Option<S>,
    /// How many changes it is the first to show.
    new: u64,
}

#[derive(Clone)]
pub(super) struct Plain<S> {
    damping: Damping,
    pub(super) told: S,
    /// Every look since the last start or end by the caller, the oldest first.
    looks: Vec<Look<S>>,
    /// How many of them were there when something was told.
    had_been_told: usize,
    last_call: Option<Moment>,
}

fn time_between(earlier: Moment, later: Moment) -> Duration {
    let later = later.monotonic();
    later.checked_duration_since(earlier.monotonic()).unwrap()
}

impl<S: Set> Plain<S> {
    pub(super) fn starts(damping: Damping, told: S) -> Self {
        Self {
            damping,
            told,
            looks: Vec::new(),
            had_been_told: 0,
            last_call: None,
        }
    }

    /// "A look, or an end by the caller, with an earlier boot time than the call before counts as made at the time of the
    /// call before."
    fn time_of_a_call(&mut self, at: Moment) -> Moment {
        let counts = match self.last_call {
            Some(last) if at.monotonic() < last.monotonic() => last,
            _ => at,
        };
        self.last_call = Some(counts);
        counts
    }

    /// What the last looks have shown, this many at most.
    pub(super) fn last_shown(&self, looks: usize) -> Vec<Option<S>> {
        let last = self.looks.iter().rev().take(looks);
        last.map(|look| look.state).collect()
    }

    /// The looks since the state became known.
    fn known(&self) -> &[Look<S>] {
        let unknown = self.looks.iter().rposition(|look| look.state.is_none());
        &self.looks[unknown.map_or(0, |last| last + 1)..]
    }

    /// The first of the looks that are left when those up to the last one in such a state are taken away.
    fn first_after_the_last(&self, is_such: impl Fn(S) -> bool) -> Option<Moment> {
        let known = self.known();
        let last = known
            .iter()
            .rposition(|look| look.state.is_some_and(&is_such));
        known
            .get(last.map_or(0, |last| last + 1))
            .map(|look| look.at)
    }

    /// "The look that first showed something better than what was told", or "the first look that knew the state again".
    pub(super) fn better_since(&self) -> Option<Moment> {
        self.first_after_the_last(|state| state >= self.told)
    }

    /// "A state holds from the look that first shows it until the look that shows another one." So a look holds until the
    /// next one, and the last one holds now.
    fn worst_of_the_last(&self, time: Duration, now: Moment) -> Option<S> {
        let known = self.known();
        let held = known.iter().enumerate().filter(|(number, _)| {
            let next = known.get(number + 1);
            next.is_none_or(|next| time_between(next.at, now) < time)
        });
        held.filter_map(|(_, look)| look.state).max()
    }

    fn tells(&mut self, now: S, since: Moment) -> Change<S> {
        let untold = &self.looks[self.had_been_told..];
        let changes = untold.iter().map(|look| look.new).sum();
        self.had_been_told = self.looks.len();
        let before = mem::replace(&mut self.told, now);
        Change {
            before,
            now,
            since,
            changes,
        }
    }

    pub(super) fn look(&mut self, at: Moment, state: Option<S>, new: u64) -> Option<Change<S>> {
        let at = self.time_of_a_call(at);
        self.looks.push(Look { at, state, new });
        let state = state?;
        if state > self.told {
            let is_held_back = time_between(self.known()[0].at, at) < self.damping.hold_back;
            let began = self.first_after_the_last(|other| other != state)?;
            return (!is_held_back).then(|| self.tells(state, began));
        }
        let since = self.better_since()?;
        let time = self.damping.better_for;
        let worst = self.worst_of_the_last(time, at)?;
        (time_between(since, at) >= time).then(|| self.tells(worst, since))
    }

    pub(super) fn end(&mut self, at: Moment) -> Option<Change<S>> {
        let at = self.time_of_a_call(at);
        let told = (self.told != S::BEST).then(|| self.tells(S::BEST, at));
        *self = Self {
            last_call: Some(at),
            ..Self::starts(self.damping, S::BEST)
        };
        told
    }
}
