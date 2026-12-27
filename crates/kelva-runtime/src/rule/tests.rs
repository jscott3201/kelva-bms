//! What a bundle must hold for the host to take it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod counted_starts;
mod measures;
pub(crate) mod other_bundles;
mod restored;

use serde_json::json;

use super::*;
use crate::instance::Instance;
use crate::tests::made_up_rule::{self, CARD, DESCRIPTIONS, Table, VECTORS, graph, load};

#[test]
fn the_engine_builds_the_very_program_that_the_card_was_verified_for() {
    let bundle = open_control_library::bundle("AHU-0039").unwrap();
    let mut engine = Engine::new();
    let (report, loaded) = engine.load_cxf(bundle.graph()).unwrap();

    let stamp = format!("content_id: \"{}\"", engine.content_id().unwrap());
    assert!(bundle.card().contains(&stamp), "{stamp}");
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    // None of these reads the time itself, which would need the calendar.
    let classes: std::collections::BTreeSet<_> = loaded
        .model
        .blocks
        .iter()
        .map(|block| &*block.class_iri)
        .collect();
    assert_eq!(
        classes.into_iter().collect::<Vec<_>>(),
        [
            "CDL.Logical.And",
            "CDL.Logical.Not",
            "CDL.Logical.Or",
            "CDL.Logical.TrueDelay"
        ]
    );
}

#[test]
fn severity_and_timers_are_those_of_the_card_that_is_loaded() {
    let rule = made_up_rule::rule();
    assert_eq!(rule.severity(), Severity::Warning);
    let timer = Timer {
        name: "proof_time".to_owned(),
        length: Duration::from_secs(15),
    };
    // The card's other parameter is not a time.
    assert_eq!(rule.timers(), [timer]);

    for (number, severity) in [
        (1, Severity::Critical),
        (2, Severity::High),
        (3, Severity::Warning),
        (4, Severity::Info),
    ] {
        let card = CARD.replace("severity: 3", &format!("severity: {number}"));
        let rule = load(&graph(), VECTORS, &card, DESCRIPTIONS).unwrap();
        assert_eq!(rule.severity(), severity);
    }
}

#[test]
fn a_rule_says_the_names_and_the_kinds_of_the_outputs_that_its_frames_have() {
    let table = Table::new();
    table.take(2.0, None);
    let mut instance = Instance::start_due(table.bound(), table.now());
    let frame = instance.step(|| table.reads(), &table.latest).unwrap();
    let given = { frame.outputs.iter() }.map(|output| (&*output.name, output.value.kind()));
    let mut given: Vec<_> = given.collect();
    assert_eq!(made_up_rule::rule().outputs().collect::<Vec<_>>(), given);
    // Not all of them are of one kind.
    given.sort_by_key(|(name, _)| *name);
    let expected = [
        ("yFault", Kind::Boolean),
        ("yRatio", Kind::Number),
        ("yTime", Kind::Number),
    ];
    assert_eq!(given, expected);
}

#[test]
fn a_card_that_gives_a_timer_another_length_than_the_program_is_refused() {
    for (from, to) in [
        ("default: 15.0", "default: 20.0"),
        ("default: 15.0", "default: -15.0"),
        ("default: 15.0", "default: fifteen"),
        ("cxf: held.delayTime", "cxf: held.other"),
        ("cxf: held.delayTime", "cxf: null"),
    ] {
        let card = CARD.replacen(from, to, 1);
        assert_ne!(card, CARD);
        let refused = load(&graph(), VECTORS, &card, DESCRIPTIONS).unwrap_err();
        assert!(
            matches!(&refused, RuleError::CardDisagrees(timer) if timer == "proof_time"),
            "{to}: {refused:?}"
        );
    }
}

#[test]
fn a_card_that_cannot_be_read_is_refused() {
    for card in [
        "",
        "severity: 3\n",
        "---\nseverity: 3\n",
        "---\nparams: {}\n---\n",
        "---\nseverity: 0\n---\n",
        "---\nseverity: 5\n---\n",
        "---\nseverity: -1\n---\n",
        "---\nseverity: high\n---\n",
        "---\nseverity: 3\nseverity: 4\n---\n",
        "---\nseverity: [\n---\n",
    ] {
        let refused = load(&graph(), VECTORS, card, DESCRIPTIONS).unwrap_err();
        assert!(
            matches!(refused, RuleError::Card(_)),
            "{card:?}: {refused:?}"
        );
    }
}

#[test]
fn the_period_is_the_step_of_the_vectors_and_no_other_is_run() {
    let load_at = |vectors: &str| load(&graph(), vectors, CARD, DESCRIPTIONS);
    for (step, seconds) in [("5", 5), ("60", 60), ("300.0", 300)] {
        let rule = load_at(&format!("{{\"clock\": {{\"step_s\": {step}}}}}")).unwrap();
        assert_eq!(rule.period().seconds(), seconds);
    }
    for step in ["0", "-5", "4", "0.5", "1e300"] {
        let refused = load_at(&format!("{{\"clock\": {{\"step_s\": {step}}}}}")).unwrap_err();
        assert!(matches!(refused, RuleError::NoSuchPeriod(_)), "{step}");
    }
    for vectors in [
        "",
        "{}",
        "{\"clock\": {}}",
        "{\"clock\": {\"step_s\": \"5\"}}",
        "[1",
    ] {
        let refused = load_at(vectors).unwrap_err();
        assert!(matches!(refused, RuleError::Vectors(_)), "{vectors:?}");
    }
}

#[test]
fn a_program_that_the_engine_refuses_gives_its_reason_and_no_panic() {
    let mut without_a_block = graph();
    without_a_block["@graph"]
        .as_array_mut()
        .unwrap()
        .retain(|node| node["@id"] != "urn:made-up.one");
    for graph in [json!({}), json!([]), json!("text"), without_a_block] {
        let refused = load(&graph, VECTORS, CARD, DESCRIPTIONS).unwrap_err();
        assert!(matches!(refused, RuleError::Program(_)), "{refused:?}");
        assert!(refused.source().is_some());
    }
    let cut_off = &graph().to_string().into_bytes()[..500];
    let refused = FaultRule::from_parts(
        "CUT-OFF",
        cut_off,
        VECTORS.as_bytes(),
        CARD,
        DESCRIPTIONS,
        RestartClass::DelayAndWindow,
    );
    assert!(matches!(refused, Err(RuleError::Program(_))), "{refused:?}");
}

#[test]
fn an_output_that_nobody_vouched_for_is_refused() {
    // It might say that the rule cannot judge yet, and a false `yFault` would then not be clear.
    let refused = load(&graph(), VECTORS, CARD, &["yRatio"]).unwrap_err();
    assert!(
        matches!(&refused, RuleError::UnknownOutput(name) if name == "yTime"),
        "{refused:?}"
    );
}

#[test]
fn a_program_without_a_fault_output_is_refused() {
    let renamed = |names: &[(&str, &str)]| -> serde_json::Value {
        let mut text = graph().to_string();
        for (from, to) in names {
            text = text.replace(from, to);
        }
        serde_json::from_str(&text).unwrap()
    };
    let without = renamed(&[("yFault", "yOther")]);
    let refused = load(&without, VECTORS, CARD, &["yOther", "yRatio", "yTime"]).unwrap_err();
    assert!(matches!(refused, RuleError::NoFaultOutput), "{refused:?}");

    let a_number = renamed(&[("yFault", "yHeld"), ("yRatio", "yFault")]);
    let refused = load(&a_number, VECTORS, CARD, &["yHeld", "yTime"]).unwrap_err();
    assert!(matches!(refused, RuleError::NoFaultOutput), "{refused:?}");
}

#[test]
fn every_error_says_what_is_wrong_in_words() {
    for (error, words) in [
        (RuleError::NotAdmitted("A-1".into()), "to run A-1"),
        (RuleError::UnsupportedType("yCount".into()), "yCount"),
        (RuleError::UnknownOutput("yTime".into()), "yTime"),
        (RuleError::NoFaultOutput, "yFault"),
        (RuleError::NoKnownSpan("mean".into()), "mean"),
        (RuleError::NoSuchPeriod(4.0), "4 s"),
        (RuleError::Cadence("too short".into()), "cadence"),
        (RuleError::Card("it is blank".into()), "it is blank"),
        (RuleError::CardDisagrees("proof_time".into()), "proof_time"),
    ] {
        assert!(error.to_string().contains(words), "{error}");
    }
}

#[test]
fn a_rule_whose_period_has_no_cadence_is_refused_with_the_engines_reason() {
    // The host runs no such period. This is what holds if it ever takes one that the engine does not.
    let admit = |seconds| {
        let (graph, period) = (graph().to_string(), Period::of_seconds(seconds));
        let class = RestartClass::DelayAndWindow;
        FaultRule::at_period(
            "MADE-UP",
            graph.as_bytes(),
            period,
            CARD,
            DESCRIPTIONS,
            class,
        )
    };
    assert_eq!(admit(5).unwrap().period().seconds(), 5);
    let refused = admit(0).unwrap_err();
    assert!(matches!(refused, RuleError::Cadence(_)), "{refused:?}");
    let reason = refused.source().unwrap().to_string();
    assert_eq!(
        reason,
        "the period is not above zero and within the frame-time limit"
    );
}
