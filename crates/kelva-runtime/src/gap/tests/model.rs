//! Random histories of a machine, against a model that knows the true time.

use proptest::collection::vec;
use proptest::prelude::*;

use super::*;

/// What happens between a frame and a check, or between two checks.
#[derive(Clone, Copy, Debug)]
enum Event {
    /// Time passes, and both clocks see it.
    Runs(u32),
    /// The machine stands still for this long, and the time of day is put right after it. The node finds that out for
    /// certain, or only that it may have been so.
    IsPaused(u32, bool),
    /// The machine is off for this long.
    StartsAgain(u32),
    /// The time of day moves away from the true one by this much, forward or back.
    IsSet(i32),
    BecomesTrusted(bool),
}

/// Times are whole microseconds, up to 200 s. Short ones are as likely as long ones, so that a clock that is behind is
/// often behind by about as much as has passed.
fn micros() -> impl Strategy<Value = u32> {
    prop_oneof![0..5_u32, 0..200_000_000_u32]
}

fn event() -> impl Strategy<Value = Event> {
    let set = (micros(), any::<bool>());
    let set = set.prop_map(|(by, is_back)| if is_back { -(by as i32) } else { by as i32 });
    prop_oneof![
        3 => micros().prop_map(Event::Runs),
        2 => (micros(), any::<bool>()).prop_map(|(time, is_certain)| Event::IsPaused(time, is_certain)),
        2 => micros().prop_map(Event::StartsAgain),
        2 => set.prop_map(Event::IsSet),
        2 => prop::bool::weighted(0.7).prop_map(Event::BecomesTrusted),
    ]
}

/// What is true since the mark, in microseconds.
#[derive(Default)]
struct Truth {
    passed: i64,
    /// How far the time of day has moved away from the true one since then.
    off_by: i64,
    /// How much of what passed the node knows nothing certain of.
    not_told: i64,
    has_started_again: bool,
}

impl Truth {
    /// What a check has to give when the next frame is due in this many microseconds.
    fn expects(&self, trusted_then: bool, trusted_now: bool, due_in: u32) -> Gap {
        let until_due = i64::from(due_in);
        let known = |time: i64| Gap::Known(Duration::from_micros(time.try_into().unwrap()));
        if !self.has_started_again {
            return known(self.passed - self.not_told + until_due);
        }
        let by_the_time_of_day = self.passed + self.off_by;
        match (trusted_then, trusted_now) {
            (false, false) => Gap::Unknown(WhyUnknown::ClockNeverTrusted),
            (false, true) => Gap::Unknown(WhyUnknown::ClockNotTrustedThen),
            (true, false) => Gap::Unknown(WhyUnknown::ClockNotTrustedNow),
            _ if by_the_time_of_day < 0 => Gap::Unknown(WhyUnknown::ClockReadsEarlier),
            _ => known(by_the_time_of_day + until_due),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// A check comes after each event, and each is held against the truth of its own moment.
    #[test]
    fn a_gap_is_the_true_one_where_the_clocks_were_right_and_unknown_exactly_where_the_design_says_so(
        starts_at in prop_oneof![Just(0_i64), -500_000_000..500_000_000_i64, Just(1_800_000_000_000_000)],
        trusted_then in prop::bool::weighted(0.8),
        history in vec((event(), micros()), 1..12),
    ) {
        let far = Duration::from_micros(starts_at.unsigned_abs());
        let civil = if starts_at < 0 { UNIX_EPOCH - far } else { UNIX_EPOCH + far };
        let mut machine = Machine::running("run-0", civil, trusted_then);
        let mark = Mark::try_from(MarkRow::from(&machine.mark())).unwrap();
        let mut trusted_now = trusted_then;
        let mut truth = Truth::default();
        let mut lost = LostTime::NOTHING;
        for (number, (event, due_in)) in history.into_iter().enumerate() {
            let now = machine.clock.clock().now().civil();
            let micros = |time: u32| Duration::from_micros(time.into());
            match event {
                Event::Runs(time) => {
                    machine.clock.advance(micros(time));
                    truth.passed += i64::from(time);
                }
                Event::IsPaused(time, is_certain) => {
                    machine.clock.set_civil(now + micros(time));
                    truth.passed += i64::from(time);
                    if is_certain {
                        lost.confirmed += micros(time);
                    } else {
                        lost.possible += micros(time);
                        truth.not_told += i64::from(time);
                    }
                }
                Event::StartsAgain(time) => {
                    let boot = format!("run-{}", number + 1);
                    machine = Machine::running(&boot, now + micros(time), trusted_now);
                    truth.passed += i64::from(time);
                    truth.has_started_again = true;
                }
                Event::IsSet(by) => {
                    let far = micros(by.unsigned_abs());
                    machine.clock.set_civil(if by < 0 { now - far } else { now + far });
                    truth.off_by += i64::from(by);
                }
                Event::BecomesTrusted(is_trusted) => {
                    machine.trusts_its_clock(is_trusted);
                    trusted_now = is_trusted;
                }
            }
            let gap = machine.check(&mark, micros(due_in), lost);
            prop_assert_eq!(gap, truth.expects(trusted_then, trusted_now, due_in));

            let were_right = truth.off_by == 0 && (truth.has_started_again || truth.not_told == 0);
            if let Gap::Known(gap) = gap && were_right {
                let true_gap = truth.passed + i64::from(due_in);
                prop_assert!(gap.as_micros() >= true_gap.unsigned_abs().into());
            }
        }
    }
}
