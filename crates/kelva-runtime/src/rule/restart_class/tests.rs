//! The table held against the library that this build has, and what a rule without a row gets.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use oce_api::{Engine, catalog};
use open_control_library::{Bundle, bundle, bundles};

use super::*;
use crate::rule::FaultRule;

/// The blocks that remember something and that a rule may hold when it goes on over a short stop. What they remember is
/// a value of earlier frames, or for how long something has been so. Before a class joins them, somebody finds out in
/// the engine what it remembers and whether that is still true after a stop.
const MAY_GO_ON: &[&str] = &[
    "CDL.Discrete.Sampler",
    "CDL.Discrete.UnitDelay",
    "CDL.Logical.Change",
    "CDL.Logical.TrueDelay",
    "CDL.Reals.Greater",
    "CDL.Reals.GreaterThreshold",
    "CDL.Reals.Less",
    "CDL.Reals.LessThreshold",
    "CDL.Reals.MovingAverage",
];

/// The id and the key of each rule of the library.
fn library() -> Vec<(&'static str, String)> {
    let named = |bundle: &Bundle| (bundle.id(), ProgramKey::of(bundle.graph()).to_string());
    bundles().iter().map(named).collect()
}

/// Where `rows` and `library` do not fit together, in words for the person who moves the library's pin.
fn differences(rows: &[Row], library: &[(&str, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (id, key) in library {
        let own: Vec<_> = rows.iter().filter(|row| row.0 == *id).collect();
        match own[..] {
            [(_, known, _)] if known == key => {}
            [_] => found.push(format!(
                "The program of {id} has changed. Read its card first, as restart_class.rs says, and see whether \
                 its class still holds. The new key is {key}."
            )),
            [] => found.push(format!(
                "{id} has no row. Read its card first, as restart_class.rs says, and give it a class. Its key is {key}."
            )),
            _ => found.push(format!("{id} has {} rows. Leave the one with the key {key}.", own.len())),
        }
    }
    for (id, ..) in rows {
        if !library.iter().any(|(known, _)| known == id) {
            found.push(format!(
                "The row of {id} names no rule of the library. Take it out."
            ));
        }
    }
    found
}

/// What stands against the class "delay and window" in the program of a rule: each block that counts, reads a date or
/// remembers something else than those above, and each input that the host has to make up, such as the local day.
fn against_going_on(bundle: &Bundle) -> Vec<String> {
    let mut engine = Engine::new();
    let (_, loaded) = engine.load_cxf(bundle.graph()).unwrap();
    let is_against = |class: &str| {
        let mut known = catalog().iter();
        let entry = known.find(|entry| entry.class_path == class).unwrap();
        let moves_by_itself = class.contains(".Sources.") && !class.ends_with(".Constant");
        (entry.stateful || moves_by_itself) && !MAY_GO_ON.contains(&class)
    };
    let classes = loaded.model.blocks.iter().map(|block| &*block.class_iri);
    let slots = engine.frame_slots().unwrap();
    let inputs = slots.inputs().iter().map(|input| &*input.path);
    let mut against: Vec<_> = classes
        .filter(|class| is_against(class))
        .chain(inputs.filter(|path| path.contains("SoftwareSignal__")))
        .map(str::to_owned)
        .collect();
    against.sort_unstable();
    against.dedup();
    against
}

fn ids_of(class: RestartClass) -> Vec<&'static str> {
    let rows = TABLE.iter().filter(|row| row.2 == class);
    rows.map(|row| row.0).collect()
}

#[test]
fn every_rule_of_the_library_has_one_row_with_the_key_of_its_program_and_no_other_row_is_there() {
    let differences = differences(TABLE, &library());
    assert!(differences.is_empty(), "\n{}\n", differences.join("\n"));
}

/// On a small table of its own, so that a fault in the real one turns only the test above red.
#[test]
fn whoever_moves_the_library_is_told_the_rule_its_new_key_and_to_read_the_card_first() {
    let library = [("A-1", "k1".to_owned()), ("A-2", "k2".to_owned())];
    let first = ("A-1", "k1", Counter);
    let second = ("A-2", "k2", Daily);
    assert!(differences(&[first, second], &library).is_empty());

    let has_no_row = "A-1 has no row. Read its card first, as restart_class.rs says, and give it a class. Its key is \
                      k1.";
    let has_changed = "The program of A-1 has changed. Read its card first, as restart_class.rs says, and see whether \
                       its class still holds. The new key is k1.";
    let has_two = "A-1 has 2 rows. Leave the one with the key k1.";
    let is_unknown = "The row of A-3 names no rule of the library. Take it out.";
    let old = ("A-1", "k0", Counter);
    for (rows, words) in [
        (&[second][..], has_no_row),
        (&[old, second], has_changed),
        // The key of another rule is no better than an old one.
        (&[("A-1", "k2", Counter), second], has_changed),
        (&[first, first, second], has_two),
        (&[first, second, old], has_two),
        (&[first, second, ("A-3", "k1", Counter)], is_unknown),
    ] {
        assert_eq!(differences(rows, &library), [words]);
    }
}

/// The ten that the design names (the runtime host note, "Continue or start fresh"). Every other rule is of the class
/// delay and window.
#[test]
fn the_ten_rules_that_do_not_simply_go_on_are_the_two_daily_and_the_eight_that_count() {
    assert_eq!(ids_of(Daily), ["AHU-0023", "AHU-0024"]);
    let counters = [
        "AHU-0004",
        "CHW-0009",
        "FCU-0001",
        "HP-0002",
        "HW-0001",
        "PMP-0004",
        "RTU-0001",
        "TOWER-0003",
    ];
    assert_eq!(ids_of(Counter), counters);
}

#[test]
fn no_rule_that_may_go_on_after_a_stop_counts_events_reads_a_date_or_takes_the_day_from_the_host() {
    for bundle in bundles() {
        let id = bundle.id();
        // Another test tells of a rule without a row.
        let Some((_, _, class)) = TABLE.iter().find(|row| row.0 == id) else {
            continue;
        };
        let against = against_going_on(bundle);
        match class {
            RestartClass::DelayAndWindow => assert!(against.is_empty(), "{id}: {against:?}"),
            // What it finds in the others, or it would find nothing in any.
            RestartClass::Daily => {
                assert!(
                    against.iter().any(|it| it.ends_with("local_day")),
                    "{id}: {against:?}"
                );
            }
            RestartClass::Counter => {
                for block in ["CDL.Integers.OnCounter", "CDL.Reals.Sources.CivilTime"] {
                    assert!(against.iter().any(|it| it == block), "{id}: {against:?}");
                }
            }
        }
    }
}

#[test]
fn a_rule_has_the_class_of_the_row_with_its_id_and_its_program() {
    let bundle = bundle("AHU-0039").unwrap();
    let rule = FaultRule::load(bundle).unwrap();
    assert_eq!(rule.restart_class(), RestartClass::DelayAndWindow);

    let (_, key, _) = TABLE.iter().find(|row| row.0 == "AHU-0039").unwrap();
    let (_, other_key, _) = TABLE.iter().find(|row| row.0 == "AHU-0001").unwrap();
    for class in [DelayAndWindow, Daily, Counter] {
        let another = if class == Daily { Counter } else { Daily };
        // Each of the others has one part of what names it.
        let rows = [
            ("AHU-0001", *key, another),
            ("AHU-0039", *other_key, another),
            ("AHU-0039", *key, class),
        ];
        let rule = FaultRule::load_by(&rows, bundle).unwrap();
        assert_eq!(rule.restart_class(), class);
    }
}

/// These words are the end of the finding on the file that names the rule.
#[test]
fn a_rule_without_a_class_is_refused_with_its_id_its_program_and_what_is_missing() {
    let bundle = bundle("AHU-0039").unwrap();
    let key = ProgramKey::of(bundle.graph());
    let (_, own, _) = TABLE.iter().find(|row| row.0 == "AHU-0039").unwrap();
    let (_, other, _) = TABLE.iter().find(|row| row.0 == "AHU-0001").unwrap();
    for rows in [
        &[][..],
        // The row of the same rule with the program that it had before.
        &[("AHU-0039", *other, DelayAndWindow)],
        // The row of another rule, whose program is the same.
        &[("AHU-0001", *own, DelayAndWindow)],
    ] {
        let refused = FaultRule::load_by(rows, bundle).unwrap_err();
        assert!(
            matches!(&refused, RuleError::NoRestartClass { id, key: of } if id == "AHU-0039" && *of == key),
            "{refused:?}"
        );
        let words = format!(
            "AHU-0039 has no restart class for its program {key}, so nobody can say whether it may go on after a \
             restart"
        );
        assert_eq!(refused.to_string(), words);
    }
}
