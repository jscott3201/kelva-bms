#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use super::*;
use crate::tests::made_up_rule;

/// The rows of the note's table, in bytes: the text, the seed and one child, each from the least to the most.
#[test]
fn the_estimate_is_within_what_the_engine_measured_at_both_ends_of_its_table() {
    for (text, seed, engine) in [
        (1_400..=1_900, 5_400..=7_900, 2_100..=3_500),
        (419_000..=419_000, 612_500..=613_500, 309_500..=310_500),
    ] {
        for text in [text.start(), text.end()] {
            assert!(seed.contains(&SEED.at(*text)), "{text}");
            assert!(engine.contains(&ENGINE.at(*text)), "{text}");
        }
    }
    assert_eq!(ENGINE.at(u64::MAX), u64::MAX / 1_000 + ENGINE.fixed);
}

/// The text is that of the rule, so a longer one takes more.
#[test]
fn a_rule_takes_what_its_program_and_each_of_its_engines_take_and_nothing_once_they_are_gone() {
    let rule = made_up_rule::rule();
    let text = made_up_rule::graph().to_string().len().try_into().unwrap();
    let (seed, engine) = (SEED.at(text), ENGINE.at(text));
    let takes = rule.footprint();
    assert_eq!(takes.bytes(), seed);
    let made: Vec<_> = (0..3).map(|_| rule.program().make().unwrap()).collect();
    assert_eq!(takes.clone().bytes(), seed + 3 * engine);
    // An engine that is still there counts, also when nobody can make another one.
    drop(rule);
    assert_eq!(takes.bytes(), 3 * engine);
    drop(made);
    assert_eq!(takes.bytes(), 0);
}
