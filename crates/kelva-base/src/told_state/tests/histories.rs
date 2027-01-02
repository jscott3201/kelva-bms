//! Histories at random: the rule tells what the plain one tells, and every change is counted once.

use proptest::prelude::*;
use proptest::sample::select;

use super::plain::Plain;
use super::*;
use crate::clock::SimulatedClock;

#[derive(Clone, Copy, Debug)]
pub(super) struct Step<S> {
    /// How many seconds after the step before.
    pub(super) after: u64,
    /// By how many seconds the time that the call brings is too early.
    pub(super) too_early: u64,
    pub(super) happens: Happens<S>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Happens<S> {
    Look {
        state: Option<S>,
        /// How many changes it is the first to show.
        new: u64,
        /// The counting began anew before them.
        counts_anew: bool,
    },
    /// The service starts alone, with what is told and with the number of now.
    ServiceStarts,
    /// The node starts, and its machine with it: the boot clock and the count begin at 0.
    NodeStarts,
    Ends,
}

/// The rule and the plain one, side by side.
#[derive(Clone)]
pub(super) struct Both<S> {
    damping: Damping,
    pub(super) rule: ToldState<S>,
    pub(super) plain: Plain<S>,
    pub(super) second: u64,
    count: u64,
    steps: Vec<Step<S>>,
}

/// The time of day jumps about, because nothing may come from it.
fn moment(second: u64) -> Moment {
    let clock = SimulatedClock::starting_at(noon());
    clock.advance(Duration::from_secs(second));
    clock.set_civil(noon() + Duration::from_secs(second * 7_919 % 100_003));
    clock.clock().now()
}

impl<S: Set> Both<S> {
    pub(super) fn new(damping: Damping) -> Self {
        Self {
            damping,
            rule: ToldState::new(damping, S::BEST, 0),
            plain: Plain::starts(damping, S::BEST),
            second: 0,
            count: 0,
            steps: Vec::new(),
        }
    }

    /// Does this to both, and holds them against each other. Gives back what both tell.
    pub(super) fn step(&mut self, step: Step<S>) -> Option<Change<S>> {
        self.steps.push(step);
        self.second += step.after;
        let at = moment(self.second.saturating_sub(step.too_early));
        let (tells, plainly) = match step.happens {
            Happens::Look {
                state,
                new,
                counts_anew,
            } => {
                // One that has reached the last number again is not noticed, so there is none here.
                let is_noticed = counts_anew && new < self.count;
                self.count = if is_noticed { new } else { self.count + new };
                let tells = self.rule.look(at, state, self.count);
                (tells, self.plain.look(at, state, new))
            }
            Happens::Ends => (self.rule.end(at), self.plain.end(at)),
            Happens::ServiceStarts | Happens::NodeStarts => {
                if matches!(step.happens, Happens::NodeStarts) {
                    (self.second, self.count) = (0, 0);
                }
                self.rule = ToldState::new(self.damping, self.rule.told(), self.count);
                self.plain = Plain::starts(self.damping, self.plain.told);
                (None, None)
            }
        };
        assert_eq!(tells, plainly, "{:?}", self.steps);
        assert_eq!(self.rule.told(), self.plain.told, "{:?}", self.steps);
        let better_since = self.rule.better_since();
        assert_eq!(better_since, self.plain.better_since(), "{:?}", self.steps);
        tells
    }

    /// How many changes the next entry would have, tried on copies of the rule.
    fn still_open(&self) -> u64 {
        if let Some(change) = self.rule.clone().end(moment(self.second)) {
            return change.changes;
        }
        let mut rule = self.rule.clone();
        let worst = S::ALL.last().copied();
        let now = rule.look(moment(self.second), worst, self.count);
        let later = moment(self.second + self.damping.hold_back.as_secs());
        let change = now.or_else(|| rule.look(later, worst, self.count));
        change.unwrap().changes
    }
}

/// States that last for some looks, a second or many minutes apart, and now and then something else.
fn steps<S: Set>() -> impl Strategy<Value = Vec<Step<S>>> {
    let after = || {
        prop_oneof![
            6 => Just(1_u64),
            4 => select(&[0, 10, 30, 59, 60, 61][..]),
            4 => select(&[299, 300, 599, 600, 601, 1_500][..]),
        ]
    };
    let too_early = || prop_oneof![9 => Just(0_u64), 1 => 1..700_u64];
    let new = select(&[0_u64, 0, 1, 1, 2, 5][..]);
    let counts_anew = prop::bool::weighted(0.1);
    let look = (after(), too_early(), new, counts_anew);
    let state = prop_oneof![1 => Just(None), 9 => select(S::ALL).prop_map(Some)];
    let spell = (state, prop::collection::vec(look, 1..8)).prop_map(|(state, looks)| {
        let looks = looks.into_iter();
        let looks = looks.map(|(after, too_early, new, counts_anew)| Step {
            after,
            too_early,
            happens: Happens::Look {
                state,
                new,
                counts_anew,
            },
        });
        looks.collect::<Vec<_>>()
    });
    let others = [Happens::ServiceStarts, Happens::NodeStarts, Happens::Ends];
    let other = (after(), too_early(), select(others.to_vec()));
    let other = other.prop_map(|(after, too_early, happens)| {
        vec![Step {
            after,
            too_early,
            happens,
        }]
    });
    let parts = prop::collection::vec(prop_oneof![9 => spell, 1 => other], 1..40);
    parts.prop_map(|parts| parts.concat())
}

fn damping(hold_back: u64) -> Damping {
    Damping {
        hold_back: Duration::from_secs(hold_back),
        ..DAMPING
    }
}

fn tells_what_the_plain_one_tells<S: Set>(hold_back: u64, steps: Vec<Step<S>>) {
    let mut both = Both::new(damping(hold_back));
    for step in steps {
        both.step(step);
    }
}

fn counts_every_change_once<S: Set>(hold_back: u64, steps: Vec<Step<S>>) {
    let mut both = Both::new(damping(hold_back));
    let (mut shown, mut told, mut dropped) = (0, 0, 0);
    for step in steps {
        let open = both.still_open();
        let change = both.step(step);
        told += change.map_or(0, |change| change.changes);
        match step.happens {
            Happens::Look { new, .. } => shown += new,
            Happens::Ends if change.is_some() => {}
            Happens::Ends | Happens::ServiceStarts | Happens::NodeStarts => dropped += open,
        }
        assert_eq!(
            shown,
            told + dropped + both.still_open(),
            "{:?}",
            both.steps
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn every_look_tells_what_the_words_of_the_rule_say_of_all_looks_before_it(
        hold_back in select(&[0, 60][..]),
        devices in steps::<Device>(),
        networks in steps::<Network>(),
    ) {
        tells_what_the_plain_one_tells(hold_back, devices);
        tells_what_the_plain_one_tells(hold_back, networks);
    }

    /// Dropped are only those that were open at a start, or at an end by the caller that told nothing.
    #[test]
    fn every_change_that_a_look_showed_is_told_once_or_open_or_was_dropped(
        hold_back in select(&[0, 60][..]),
        devices in steps::<Device>(),
        networks in steps::<Network>(),
    ) {
        counts_every_change_once(hold_back, devices);
        counts_every_change_once(hold_back, networks);
    }
}
