//! The table held against the library that this build has, and what a rule without a row gets.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::collections::BTreeSet;

use oce_api::{Engine, catalog};
use open_control_library::{Bundle, bundle, bundles};

use super::*;
use crate::rule::FaultRule;

/// The blocks with a memory that a rule may hold when it goes on over a short stop. What they remember is a value of
/// earlier frames, or for how long something has been so. Before a class joins them, somebody finds out in the engine
/// what it remembers and whether that is still true after a stop.
///
/// That a rule holds no other does not show that it counts nothing: a loop through a `UnitDelay` can count, as in
/// AHU-0023, and so can what comes after a `Change`. Those rules are in [`READ_FOR_COUNTING`].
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

/// The rules of the class delay and window with a block that a program can count with. Somebody has read the card and
/// the program of each: none keeps a total of events. Three count the crossings in a rolling window, three add up how
/// far a value is off, and SYS-0010 looks at the reading before.
const READ_FOR_COUNTING: [&str; 7] = [
    "HW-0011", "SYS-0010", "VAV-0005", "VAV-0007", "VAV-0008", "VAV-0009", "VFD-0004",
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
            _ => found.push(format!("{id} has {} rows. Keep one, with the key {key}.", own.len())),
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

/// The rules of the library whose row has this class. Another test tells of a rule without a row.
fn rules_of(class: RestartClass) -> impl Iterator<Item = &'static Bundle> {
    let is_of = move |bundle: &&Bundle| {
        let mut rows = TABLE.iter();
        rows.any(|row| row.0 == bundle.id() && row.2 == class)
    };
    bundles().iter().filter(is_of)
}

/// The classes of the blocks in a rule's program and the paths of its inputs, as the engine has them.
fn parts(bundle: &Bundle) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut engine = Engine::new();
    let (_, loaded) = engine.load_cxf(bundle.graph()).unwrap();
    let blocks = loaded.model.blocks.iter();
    let slots = engine.frame_slots().unwrap();
    let inputs = slots.inputs().iter();
    (
        blocks.map(|block| block.class_iri.to_string()).collect(),
        inputs.map(|input| input.path.to_string()).collect(),
    )
}

/// What a rule of the class delay and window may not have: a block with a memory that is not listed above, a block that
/// moves with time by itself, and an input that the host has to make up, such as the local day.
fn not_allowed(bundle: &Bundle) -> Vec<String> {
    let is_refused = |class: &String| {
        let mut known = catalog().iter();
        let entry = known.find(|entry| entry.class_path == class).unwrap();
        let moves_by_itself = class.contains(".Sources.") && !class.ends_with(".Constant");
        (entry.stateful || moves_by_itself) && !MAY_GO_ON.contains(&&**class)
    };
    let (blocks, inputs) = parts(bundle);
    let blocks = blocks.into_iter().filter(is_refused);
    let made_up = |path: &String| path.contains("SoftwareSignal__");
    blocks.chain(inputs.into_iter().filter(made_up)).collect()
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
    let has_two = "A-1 has 2 rows. Keep one, with the key k1.";
    let is_unknown = "The row of A-3 names no rule of the library. Take it out.";
    let old = ("A-1", "k0", Counter);
    for (rows, words) in [
        (&[second][..], has_no_row),
        (&[old, second], has_changed),
        // The key of another rule is no better than an old one.
        (&[("A-1", "k2", Counter), second], has_changed),
        (&[first, first, second], has_two),
        (&[first, second, old], has_two),
        (&[old, old, second], has_two),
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
fn a_delay_and_window_rule_has_only_known_memories_no_clock_and_no_input_that_the_host_makes_up() {
    for bundle in rules_of(DelayAndWindow) {
        let found = not_allowed(bundle);
        assert!(
            found.is_empty(),
            "{} has {found:?}. Read its card and its program, as restart_class.rs says.",
            bundle.id()
        );
    }
    // It finds something in the others, or it would find nothing in any.
    for bundle in rules_of(Daily) {
        let found = not_allowed(bundle);
        assert!(
            found.iter().any(|it| it.ends_with("local_day")),
            "{bundle:?}: {found:?}"
        );
    }
    for bundle in rules_of(Counter) {
        let found = not_allowed(bundle);
        for block in ["CDL.Integers.OnCounter", "CDL.Reals.Sources.CivilTime"] {
            assert!(found.iter().any(|it| it == block), "{bundle:?}: {found:?}");
        }
    }
}

#[test]
fn each_delay_and_window_rule_with_a_block_that_can_count_has_been_read_for_it() {
    let could_count = |bundle: &&Bundle| {
        let (blocks, _) = parts(bundle);
        ["CDL.Discrete.UnitDelay", "CDL.Logical.Change"]
            .iter()
            .any(|class| blocks.contains(*class))
    };
    let rules = rules_of(DelayAndWindow).filter(could_count);
    let rules: Vec<_> = rules.map(Bundle::id).collect();
    assert_eq!(
        rules, READ_FOR_COUNTING,
        "A rule has joined or left those with a block that can count. Read its card and its program first, as \
         restart_class.rs says. Put it into the list only when it keeps no total of events; otherwise it has another \
         class."
    );
}

/// So nothing of a day can be carried over a stop, whatever a node has stored.
#[test]
fn no_node_runs_a_daily_rule_yet() {
    for bundle in rules_of(Daily) {
        let refused = FaultRule::load(bundle).unwrap_err();
        assert!(matches!(&refused, RuleError::NotAdmitted(id) if id == bundle.id()));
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
