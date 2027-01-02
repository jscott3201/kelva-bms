//! Every state that the rule can reach with a call a second and short times, and every step from each of them.
//!
//! The walk does not reach a state in which more than three states that are over still count. `times` has the stair through
//! all eight. Nor has it gaps longer than a step, two calls at one instant, earlier times or a count that falls: the random
//! histories have those.

use std::collections::{HashSet, VecDeque};

use super::histories::{Both, Happens, Step};
use super::*;

/// What tells this state of the rule from the others: what it has in memory, with ages in place of times, and what the last
/// `looks` have shown. An age past both times of the rule is the same as any other.
fn in_short<S: Set>(both: &Both<S>, looks: usize) -> impl Eq + Hash + use<S> {
    let Damping {
        hold_back,
        better_for,
    } = both.rule.damping;
    let longest = hold_back.max(better_for).as_secs();
    let age = |since: Moment| {
        let since = since.monotonic().since_origin().as_secs();
        (both.second - since).min(longest)
    };
    let known = both.rule.known.as_ref().map(|known| {
        let ended = known.ended.iter().map(|(state, at)| (*state, age(*at)));
        (age(known.first), known.state, ended.collect::<Vec<_>>())
    });
    (both.rule.told, known, both.plain.last_shown(looks))
}

/// Goes on from each state with every step, a second apart, until there is no new one. How many states there are, and how
/// many steps were tried.
///
/// Of two histories that the rule takes for the same it goes on from one. With `looks` it goes on from both when the last
/// looks differ, and so finds a rule that has forgotten something too. That takes far more steps.
fn walk<S: Set>(hold_back: u64, better_for: u64, looks: usize) -> (usize, usize) {
    let damping = Damping {
        hold_back: Duration::from_secs(hold_back),
        better_for: Duration::from_secs(better_for),
    };
    let states = S::ALL.iter().copied().map(Some).chain([None]);
    let happens = states.map(|state| Happens::Look {
        state,
        new: 1,
        counts_anew: false,
    });
    let others = [Happens::ServiceStarts, Happens::NodeStarts, Happens::Ends];
    let happens: Vec<_> = happens.chain(others).collect();

    let first = Both::<S>::new(damping);
    let mut reached = HashSet::from([in_short(&first, looks)]);
    let mut left = VecDeque::from([first]);
    while let Some(both) = left.pop_front() {
        for happens in &happens {
            let mut next = both.clone();
            next.step(Step {
                after: 1,
                too_early: 0,
                happens: *happens,
            });
            let known = next.rule.known.as_ref();
            assert!(known.is_none_or(|known| known.ended.len() <= S::ALL.len()));
            if reached.insert(in_short(&next, looks)) {
                left.push_back(next);
            }
        }
    }
    (reached.len(), reached.len() * happens.len())
}

#[test]
fn from_every_state_that_the_walk_reaches_each_step_tells_what_the_words_say() {
    for hold_back in [0, 2] {
        let walks = [
            walk::<Device>(hold_back, 3, 0),
            walk::<Network>(hold_back, 8, 0),
            walk::<Network>(hold_back, 5, 6),
        ];
        println!("held back for {hold_back} s, (states, steps): {walks:?}");
        assert!(walks.iter().all(|(states, _)| *states > 1_000));
    }
}
