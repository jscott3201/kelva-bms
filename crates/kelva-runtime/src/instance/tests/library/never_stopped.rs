//! A rule that is stopped again and again beside one that never is, on each scenario of its own vectors.

use super::*;

/// The outputs, the time that the program is told and the state at the end are the same, and so is each answer but the first
/// after a stop, which nobody can give. Each scenario is stopped about eight times, and each one at other frames.
#[test]
fn a_rule_that_is_stopped_again_and_again_says_what_one_that_never_is_says() {
    for named in RULES {
        let (id, rule) = (named.0, rule(named));
        let mut faults = 0;
        for (scenario, frames) in scenarios(&rule).iter().enumerate() {
            let mut ways = Back::without_a_loss(period_of(&rule)).into_iter().cycle();
            let mut never = Start::first(&rule);
            let mut stopped = Start::first(&rule);
            for (number, values) in frames.iter().enumerate() {
                let is_back = number > 0 && (number + scenario) % (frames.len() / 8) == 0;
                if is_back {
                    stopped = ways.next().unwrap().of(stopped);
                }
                let [was, is] = [&mut never, &mut stopped].map(|it| it.next(values).unwrap());
                let place = format!("{id}, scenario {scenario}, frame {number}");
                assert_eq!(is.outputs, was.outputs, "{place}");
                assert_eq!(is.engine_time, was.engine_time, "{place}");
                if is_back {
                    let first = (&is.run.cause, &is.answer);
                    assert_eq!(first, (&RunStart::Restored, &RESTARTED), "{place}");
                } else {
                    assert_eq!((&is.answer, is.continuous), (&was.answer, true), "{place}");
                    faults += u32::from(stopped.this.number > 1 && is.answer == Answer::Fault);
                }
            }
            assert!(stopped.state() == never.state(), "{id}, {scenario}");
        }
        assert!(faults > 0, "{id}");
    }
}

/// Each scenario is stopped halfway, and comes back in the next one of the ways. From then on the rule says what it says when
/// it has never run before.
#[test]
fn a_rule_that_comes_back_too_late_says_what_one_without_a_state_says() {
    for named in RULES {
        let (id, rule) = (named.0, rule(named));
        // The frames at which one that went on would have said something else.
        let mut others = 0;
        let ways = Back::too_late(period_of(&rule)).into_iter().cycle();
        for (frames, way) in scenarios(&rule).iter().zip(ways) {
            let (before, rest) = frames.split_at(frames.len() / 2);
            let [mut never, stopped] = [(); 2].map(|()| {
                let mut start = Start::first(&rule);
                before.iter().for_each(|values| drop(start.next(values)));
                start
            });
            let mut back = way.of(stopped);
            let mut fresh = Start::first(&rule);
            for values in rest {
                let [is, expected] = [&mut back, &mut fresh].map(|it| it.next(values).unwrap());
                assert_eq!(is.outputs, expected.outputs, "{id}, {way:?}");
                assert_eq!(is.answer, expected.answer, "{id}, {way:?}");
                assert_eq!(is.engine_time, expected.engine_time, "{id}, {way:?}");
                assert_eq!(is.run.cause, RunStart::Load, "{id}, {way:?}");
                assert_eq!(is.run.decided.unwrap().code, "gap_too_long");
                others += u32::from(never.next(values).unwrap().outputs != is.outputs);
            }
            assert!(back.state() == fresh.state(), "{id}, {way:?}");
        }
        assert!(others > 0, "{id}");
    }
}
