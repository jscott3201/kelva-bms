//! What the rule says of a fan, and when.

use std::time::Duration;

use kelva_points::text::FieldText;
use kelva_runtime::binding::{BindingCause, InputBinding};
use kelva_runtime::frame::{Answer, HoldCause, RunStart};

use crate::support::{
    CLEAR, COMMAND, Fan, PERIOD, RESTARTED, STATUS, held, is_on, point, rule, warming,
};

#[test]
fn a_fan_that_does_not_start_is_a_fault_15_s_after_its_command() {
    let mut fan = Fan::new();
    fan.answers(3, false, false);
    assert_eq!(fan.frame(false, false).answer, Answer::Clear);

    // Commanded on at 20 s. The status never comes.
    assert_eq!(fan.answers(3, true, false), [CLEAR; 3]);
    let fault = fan.frame(true, false);
    assert_eq!(fault.answer, Answer::Fault);
    assert_eq!(fault.engine_time, Duration::from_secs(35));
    assert!(is_on(&fault, "yFailToStart") && is_on(&fault, "yFault"));
    assert!(!is_on(&fault, "yUnexpectedRun"));
}

#[test]
fn a_fan_that_runs_without_a_command_is_a_fault_after_15_s() {
    let mut fan = Fan::new();
    fan.until_clear();
    assert_eq!(fan.answers(3, false, true), [CLEAR; 3]);
    let fault = fan.frame(false, true);
    assert_eq!(fault.answer, Answer::Fault);
    assert!(is_on(&fault, "yUnexpectedRun") && !is_on(&fault, "yFailToStart"));
}

#[test]
fn a_fan_that_starts_in_time_stays_clear() {
    let mut fan = Fan::new();
    fan.answers(3, false, false);
    assert_eq!(fan.frame(false, false).answer, Answer::Clear);
    // It takes 10 s to come up.
    assert_eq!(fan.answers(2, true, false), [CLEAR; 2]);
    assert_eq!(fan.answers(50, true, true), [CLEAR; 50]);
}

#[test]
fn a_fault_clears_when_the_fan_does_what_it_is_told() {
    let mut fan = Fan::new();
    assert_eq!(fan.answers(4, true, false).pop(), Some(Answer::Fault));
    assert_eq!(fan.frame(true, true).answer, Answer::Clear);
}

#[test]
fn a_new_instance_has_no_answer_until_the_rule_can_have_found_a_fault() {
    // Also for a fan that was at fault before the node started: nobody knows for how long.
    let mut fan = Fan::new();
    for _ in 0..3 {
        let frame = fan.frame(true, false);
        assert_eq!(frame.answer, RESTARTED);
        assert_eq!(frame.run.cause, RunStart::Load);
        // The outputs are there as values.
        assert_eq!(frame.outputs.len(), 3);
        assert!(!is_on(&frame, "yFault") && !is_on(&frame, "yFailToStart"));
    }
    assert_eq!(fan.frame(true, false).answer, Answer::Fault);
}

#[test]
fn a_mismatch_from_before_a_hold_has_to_prove_itself_again() {
    let mut fan = Fan::new();
    fan.until_clear();
    // It has lasted 5 s when the status is lost for two minutes.
    assert_eq!(fan.answers(2, true, false), [CLEAR; 2]);
    fan.set_enabled(STATUS, false);
    for _ in 0..24 {
        fan.take(COMMAND, true);
        let frame = fan.frame_as_is();
        assert_eq!(frame.answer, held(STATUS, HoldCause::Disabled));
        assert_eq!((frame.outputs.len(), frame.run.number), (0, 1));
        assert!(!frame.continuous);
    }
    fan.set_enabled(STATUS, true);

    let first = fan.frame(true, false);
    assert_eq!((first.number, first.run.number), (0, 2));
    assert_eq!(first.run.cause, RunStart::InputsBack);
    assert_eq!(first.answer, RESTARTED);
    assert!(first.continuous && !is_on(&first, "yFailToStart"));
    assert_eq!(fan.answers(2, true, false), [RESTARTED, RESTARTED]);
    let fault = fan.frame(true, false);
    assert_eq!(fault.answer, Answer::Fault);
    assert_eq!(fault.engine_time, Duration::from_secs(15));
}

#[test]
fn a_fault_from_before_a_hold_is_not_carried_over_it() {
    let mut fan = Fan::new();
    assert_eq!(fan.answers(4, true, false).pop(), Some(Answer::Fault));
    fan.answer(STATUS, Err(FieldText::new("device busy")), None);
    fan.take(COMMAND, true);
    assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Bad));
    let after = fan.frame(true, false);
    assert_eq!(after.answer, RESTARTED);
    assert!(!is_on(&after, "yFault"));
}

/// The frames until both inputs are good again, with the command coming one frame before the status.
/// The run may begin only in the last of them.
fn inputs_come_back_one_by_one(fan: &mut Fan, run_before: u64) {
    for input in [STATUS, COMMAND] {
        fan.set_enabled(input, true);
    }
    fan.take(COMMAND, true);
    let only_the_command = fan.frame_as_is();
    assert!(matches!(only_the_command.answer, Answer::NotEvaluated(_)));
    assert_eq!(only_the_command.outputs, []);
    assert_eq!(only_the_command.run.number, run_before);

    let both = fan.frame(true, false);
    assert_eq!((both.number, both.engine_time), (0, Duration::ZERO));
    assert_eq!(both.run.number, run_before + 1);
    assert_eq!(both.run.cause, RunStart::InputsBack);
    assert_eq!(both.answer, RESTARTED);
    assert_eq!(fan.answers(2, true, false), [RESTARTED, RESTARTED]);
    assert_eq!(fan.frame(true, false).answer, Answer::Fault);
}

#[test]
fn a_rule_that_would_compare_a_point_with_itself_is_not_bound() {
    let fan = Fan::new();
    let one = point(COMMAND);
    // On one point they always agree: the fan that does not start would be clear for ever.
    for bindings in [[COMMAND, STATUS], [STATUS, COMMAND]] {
        let to_one = bindings.map(|input| InputBinding::new(input, one));
        let refused = rule().bind(to_one, &fan.latest).unwrap_err();
        let BindingCause::SamePoint { other, point } = &refused.cause else {
            panic!("{refused:?}");
        };
        let mut named = [refused.input.as_str(), other.as_str()];
        named.sort_unstable();
        assert_eq!((named, *point), ([STATUS, COMMAND], one));
        let words = refused.to_string();
        for part in [COMMAND, STATUS, &one.to_string()] {
            assert!(words.contains(part), "{words}");
        }
    }
}

#[test]
fn at_load_a_run_begins_only_once_every_input_is_current() {
    let mut fan = Fan::new();
    let nothing = fan.frame_as_is();
    assert_eq!(nothing.answer, warming(STATUS, HoldCause::NeverRead, false));
    inputs_come_back_one_by_one(&mut fan, 1);
}

#[test]
fn after_a_hold_a_run_begins_only_once_every_input_is_current() {
    let mut fan = Fan::new();
    fan.until_clear();
    for input in [STATUS, COMMAND] {
        fan.set_enabled(input, false);
    }
    assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Disabled));
    // A point that is enabled again has no sample until its device answers.
    inputs_come_back_one_by_one(&mut fan, 1);
}

#[test]
fn after_a_missed_frame_a_run_begins_only_once_every_input_is_current() {
    let mut fan = Fan::new();
    fan.until_clear();
    // Nothing runs for so long that both samples go stale.
    fan.clock.advance(PERIOD * 4);
    let first_look = fan.frame_as_is();
    assert_eq!(first_look.skipped, 4);
    assert_eq!(first_look.answer, held(STATUS, HoldCause::Stale));
    inputs_come_back_one_by_one(&mut fan, 1);
}
