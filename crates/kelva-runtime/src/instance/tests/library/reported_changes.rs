//! An input whose device reports only what changes. The program of the node subscribes to it anew after each start, and has
//! its value then, whether it has changed or not. No driver here does that yet, so the readings come from the test.
//!
//! SYS-0010 runs once a minute and reports a value that has moved by more than 10 since the frame before.

use super::*;

const FAR: Value = Value::Number(44.0);
const NEAR: Value = Value::Number(22.0);

/// The device may be silent for 20 minutes. It has reported 22 before the first frame and nothing since, and the rule has
/// had six frames.
fn silent_for_five_minutes(rule: &FaultRule) -> Start<'_> {
    let mut start = Start::first_with(rule, SECOND * 1200);
    start.takes(0, &NEAR, Via::FirstRead);
    for _ in 0..6 {
        waits_and_runs(&mut start);
    }
    start
}

/// The next frame, on the reading that is there.
fn waits_and_runs(start: &mut Start) -> Frame {
    start.passes(start.until_due());
    start.runs().unwrap()
}

/// What the frame says: whether the value has moved, and whether the program had the one before it.
fn says(frame: &Frame) -> [bool; 2] {
    ["yFault", "yHistoryOk"].map(|output| frame.output(output) == Some(&Value::Boolean(true)))
}

#[test]
fn a_rule_that_is_back_within_a_period_is_the_same_instance_at_its_second_frame_though_nothing_is_reported()
 {
    let rule = rule(STEPS);
    let mut start = Back::Restarted(1).of(silent_for_five_minutes(&rule));
    start.takes(0, &NEAR, Via::FirstRead);
    let first = waits_and_runs(&mut start);
    assert_eq!(
        (first.run.cause, first.answer),
        (RunStart::Restored, RESTARTED)
    );
    for number in 1..20 {
        let next = waits_and_runs(&mut start);
        assert_eq!((next.run, next.number), (first.run, number));
        assert_eq!(says(&next), [false, true]);
        assert_eq!((next.answer, next.continuous), (Answer::Clear, true));
    }
}

/// The value changes while no program is there to hear it.
#[test]
fn a_value_that_changed_while_the_program_was_away_for_30_s_is_in_the_first_frame_and_the_run_goes_on()
 {
    let rule = rule(STEPS);
    let start = silent_for_five_minutes(&rule);
    start.passes(SECOND * 10);
    let mut start = start.stopped_for(SECOND * 30);
    start.takes(0, &FAR, Via::FirstRead);

    let first = waits_and_runs(&mut start);
    assert_eq!(first.inputs[0].value, Some(FAR));
    assert_eq!((first.run.cause, first.number), (RunStart::Restored, 0));
    // The program has seen the step from the last frame before the stop to this one. The first answer after a stop judges
    // nothing, so nobody is told of it.
    assert_eq!((says(&first), &first.answer), ([true, true], &RESTARTED));
    let second = waits_and_runs(&mut start);
    assert_eq!((second.run, second.number), (first.run, 1));
    assert_eq!((second.answer, second.continuous), (Answer::Clear, true));
}

/// Each way to come back, and then a loss that ends every other run too: an hour that no clock but the time of day shows, or
/// a device that was silent for 110 s and may be for 90.
#[test]
fn a_run_that_went_on_after_a_stop_ends_when_something_is_missed_after_that() {
    let rule = rule(STEPS);
    for way in Back::without_a_loss(period_of(&rule)) {
        for cause in [RunStart::ClockStep, RunStart::InputGap] {
            let mut start = Start::first_with(&rule, SECOND * 90);
            for _ in 0..3 {
                start.next(&[NEAR]).unwrap();
            }
            let mut start = way.of(start);
            for number in 0..3 {
                let frame = start.next(&[NEAR]).unwrap();
                assert_eq!(
                    (frame.run.cause, frame.number),
                    (RunStart::Restored, number)
                );
            }
            if cause == RunStart::ClockStep {
                start.table.lose_an_hour();
            } else {
                assert_eq!(waits_and_runs(&mut start).run.cause, RunStart::Restored);
            }
            start.passes(start.until_due() - SECOND * 10);
            start.takes(0, &FAR, Via::Poll);
            let fresh = waits_and_runs(&mut start);
            assert_eq!((fresh.run.cause, fresh.number), (cause, 0), "{way:?}");
            // The value has moved, and the program has nothing to compare it with.
            assert_eq!((says(&fresh), fresh.answer), ([false; 2], RESTARTED));
        }
    }
}
