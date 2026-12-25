//! AHU-0027 reports an override that somebody has forgotten: one that has been on for 24 hours, and then for one more. Its
//! card says that a restart ends that time. That is about a fresh start. A rule that goes on has watched all of it.

use super::*;

const HOUR: u32 = 12;

const ON: [Value; 1] = [Value::Boolean(true)];
const OFF: [Value; 1] = [Value::Boolean(false)];

/// It runs every five minutes, so an hour is twelve frames. The override has been on for 20 hours at the stop.
fn on_for_20_hours(rule: &FaultRule) -> Start<'_> {
    assert_eq!(rule.period().seconds(), 300);
    let mut start = Start::first(rule);
    for _ in 0..=20 * HOUR {
        assert_eq!(start.next(&ON).unwrap().answer, RESTARTED);
    }
    start
}

/// Runs this many frames, and gives the engine time of the first one with a fault. Before it, no answer but `other` comes
/// once the rule can judge.
fn first_fault(start: &mut Start, frames: u32, other: &Answer) -> Option<Duration> {
    for _ in 0..frames {
        let frame = start.next(&ON).unwrap();
        if frame.answer == Answer::Fault {
            return Some(frame.engine_time);
        }
        let can_judge = frame.engine_time >= start.rule.settling();
        assert_eq!(&frame.answer, if can_judge { other } else { &RESTARTED });
    }
    None
}

#[test]
fn an_override_that_was_on_for_20_hours_at_a_stop_is_a_fault_after_five_more() {
    let rule = rule(("AHU-0027", &[], None));
    for way in Back::without_a_loss(period_of(&rule)) {
        let mut start = way.of(on_for_20_hours(&rule));
        let first = start.table.now().civil() + SECOND;
        let fault = first_fault(&mut start, 5 * HOUR, &RESTARTED);
        assert_eq!(fault, Some(SECOND * 25 * 3600), "{way:?}");
        // The first frame is five minutes after the 20 hours, by the time of the program.
        let after = SECOND * (5 * 3600 - 300);
        assert_eq!(start.table.now().civil(), first + after, "{way:?}");
        assert_eq!(start.instance.program.run.cause, RunStart::Restored);
    }
}

#[test]
fn after_a_longer_stop_it_is_a_fault_25_hours_after_the_fresh_start() {
    let rule = rule(("AHU-0027", &[], None));
    for way in Back::too_late(period_of(&rule)) {
        let mut start = way.of(on_for_20_hours(&rule));
        let began = start.table.now().civil() + SECOND;
        let fault = first_fault(&mut start, 25 * HOUR + 1, &RESTARTED);
        assert_eq!(fault, Some(SECOND * 25 * 3600), "{way:?}");
        assert_eq!(start.table.now().civil(), began + SECOND * 25 * 3600);
        assert_eq!(start.instance.program.run.cause, RunStart::Load);
    }
}

/// The rule goes on, and has seen the override end.
#[test]
fn an_override_that_is_off_at_the_first_frame_after_a_stop_has_to_last_25_hours_again() {
    let rule = rule(("AHU-0027", &[], None));
    for way in Back::without_a_loss(period_of(&rule)) {
        let mut start = way.of(on_for_20_hours(&rule));
        let first = start.next(&OFF).unwrap();
        assert_eq!(
            (first.run.cause, first.answer),
            (RunStart::Restored, RESTARTED)
        );
        let on_again = first.engine_time + SECOND * 300;
        let fault = first_fault(&mut start, 25 * HOUR + 1, &Answer::Clear);
        assert_eq!(fault, Some(on_again + SECOND * 25 * 3600), "{way:?}");
    }
}
