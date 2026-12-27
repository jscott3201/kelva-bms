//! What a start decides at each limit, and which cause it gives when there are several.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod model;

use std::time::{SystemTime, UNIX_EPOCH};

use kelva_base::clock::SimulatedClock;
use kelva_base::clock::trust::SimulatedTrust;

use super::*;
use crate::gap::Mark;

const NANO: Duration = Duration::from_nanos(1);
const MICRO: Duration = Duration::from_micros(1);
const HOUR: Duration = Duration::from_secs(3600);

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn millis(count: u64) -> Duration {
    Duration::from_millis(count)
}

/// A clock that has run for `since_boot` when it is `civil`.
fn reading(since_boot: Duration, civil: SystemTime, is_trusted: bool) -> Reading {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    clock.advance(since_boot);
    clock.set_civil(civil);
    let trust = if is_trusted {
        SimulatedTrust::trusted()
    } else {
        SimulatedTrust::untrusted()
    };
    trust.trust().read(&clock.clock())
}

/// A stop of a rule, and the question that is asked after it. The last frame was an hour after a boot.
#[derive(Clone, Copy, Debug)]
struct Stop {
    class: RestartClass,
    period: u64,
    silence_left: Option<Duration>,
    /// Whether the machine started again too. Its boot clock then reads an hour once more, so only the name of the run tells
    /// the two apart.
    has_rebooted: bool,
    was_trusted: bool,
    is_trusted: bool,
    /// The time from the last frame to the question, by the clock that measures.
    passed: Duration,
    /// How much further, and how much less far, the time of day went in the same boot.
    ahead: Duration,
    behind: Duration,
    lost: LostTime,
    /// How long after the question the frame is due, or how late it is for its instant.
    due_in: Duration,
    late_by: Duration,
}

/// A rule that runs every 300 s, which is asked right away in the same boot.
const STOP: Stop = Stop {
    class: RestartClass::DelayAndWindow,
    period: 300,
    silence_left: None,
    has_rebooted: false,
    was_trusted: true,
    is_trusted: true,
    passed: Duration::ZERO,
    ahead: Duration::ZERO,
    behind: Duration::ZERO,
    lost: LostTime::NOTHING,
    due_in: Duration::ZERO,
    late_by: Duration::ZERO,
};

impl Stop {
    /// The run of the boot clock and the reading when somebody asks.
    fn asks(&self) -> (BootId, Reading) {
        let morning = UNIX_EPOCH + seconds(1_800_000_000);
        let (boot, on_boot_clock) = if self.has_rebooted {
            ("two", HOUR)
        } else {
            ("one", HOUR + self.passed)
        };
        let civil = morning + self.passed + self.lost.confirmed + self.ahead - self.behind;
        let now = reading(on_boot_clock, civil, self.is_trusted);
        (BootId::new(boot).unwrap(), now)
    }

    /// The last frame, as a stored snapshot has it.
    fn last_frame(&self) -> LastFrame {
        let morning = UNIX_EPOCH + seconds(1_800_000_000);
        let looked = reading(HOUR, morning, self.was_trusted);
        LastFrame {
            mark: Mark::of(&BootId::new("one").unwrap(), looked),
            silence_left: self.silence_left,
        }
    }

    fn due(&self) -> MonotonicTime {
        let now = self.asks().1.moment.monotonic().since_origin();
        MonotonicTime::from_origin(now + self.due_in - self.late_by)
    }

    fn decides_with(&self, found: Result<&LastFrame, Refusal>) -> Decision {
        let (boot, now) = self.asks();
        let next = NextFrame {
            period: Period::for_fault_rule(self.period as f64).unwrap(),
            due: self.due(),
            boot: &boot,
            now,
            lost: self.lost,
        };
        decide(self.class, found, &next)
    }

    fn decides(&self) -> Decision {
        self.decides_with(Ok(&self.last_frame()))
    }

    #[track_caller]
    fn goes_on(&self, gap: Duration, instants_left_out: u32) {
        let at = self
            .due()
            .saturating_add(seconds(self.period) * instants_left_out);
        assert_eq!(self.decides(), Decision::Restored { gap, at }, "{self:?}");
    }

    #[track_caller]
    fn is_too_long(&self, gap: Duration) {
        assert_eq!(self.decides(), Decision::GapTooLong(gap), "{self:?}");
    }

    #[track_caller]
    fn is_unknown(&self, why: WhyUnknown) {
        assert_eq!(self.decides(), Decision::GapUnknown(why), "{self:?}");
    }
}

/// A period of 300 s, and the machine started again. The question is asked at the instant itself and also before it, as the
/// loader asks it.
#[test]
fn an_instant_less_than_three_quarters_of_a_period_after_the_last_frame_is_left_out() {
    // The first instant after the last frame, and the gap to the one that counts: that one or the next.
    for (first, gap) in [
        // By a clock that is behind.
        (Duration::ZERO, seconds(300)),
        (seconds(40), seconds(340)),
        (seconds(75), seconds(375)),
        // The next one comes too late from here on. So the rule starts fresh, and at the first of all.
        (seconds(75) + MICRO, seconds(375) + MICRO),
        (seconds(100), seconds(400)),
        (millis(224_999), millis(524_999)),
        (seconds(225) - MICRO, seconds(525) - MICRO),
        (seconds(225), seconds(225)),
        (seconds(230), seconds(230)),
        (seconds(375), seconds(375)),
        (seconds(375) + MICRO, seconds(375) + MICRO),
        (HOUR * 2, HOUR * 2),
    ] {
        for due_in in [Duration::ZERO, first / 3, first] {
            let stop = Stop {
                has_rebooted: true,
                passed: first - due_in,
                due_in,
                ..STOP
            };
            if gap <= seconds(375) {
                stop.goes_on(gap, u32::from(gap > first));
            } else {
                stop.is_too_long(gap);
            }
        }
    }
}

/// The frame after the first one is due a period after the instant, and not after the moment at which that one ran.
#[test]
fn it_is_the_instant_that_comes_too_soon_and_not_the_frame_that_runs_late_for_it() {
    let late = |instant, late_by| Stop {
        has_rebooted: true,
        passed: instant + late_by,
        late_by,
        ..STOP
    };
    // It runs at 230 s, but for the instant at 200 s. The next one is at 500 s.
    late(seconds(200), seconds(30)).is_too_long(seconds(500));
    late(seconds(225) - MICRO, MICRO).is_too_long(seconds(525) - MICRO);
    late(seconds(225), seconds(30)).goes_on(seconds(255), 0);
    // Late by more than a quarter of a period, and still inside the limit.
    late(seconds(290), seconds(85)).goes_on(seconds(375), 0);
    late(seconds(290), seconds(85) + MICRO).is_too_long(seconds(375) + MICRO);
    // It is left out also when it runs late, and the gap goes on to the next one.
    late(seconds(40), seconds(70)).goes_on(seconds(340), 1);
    // That one can be over too when somebody asks. The frame for it runs at once, so the gap ends now.
    late(seconds(40), seconds(305)).goes_on(seconds(345), 1);
    late(seconds(40), seconds(335)).goes_on(seconds(375), 1);
    late(seconds(40), seconds(335) + MICRO).is_too_long(seconds(375) + MICRO);
}

/// Each period that a rule can have. In the same boot the times are exact to the nanosecond.
#[test]
fn a_gap_of_a_period_and_a_quarter_goes_on_and_one_that_is_a_nanosecond_longer_does_not() {
    for period in Period::FOR_FAULT_RULES {
        let longest = seconds(*period) * 5 / 4;
        let stop = |passed| Stop {
            period: *period,
            passed,
            ..STOP
        };
        stop(seconds(*period)).goes_on(seconds(*period), 0);
        stop(longest).goes_on(longest, 0);
        stop(longest + NANO).is_too_long(longest + NANO);
        let shortest = seconds(*period) * 3 / 4;
        stop(shortest).goes_on(shortest, 0);
        stop(shortest - NANO).is_too_long(shortest - NANO + seconds(*period));
    }
}

/// A period of 5 s and an age limit of 15 s.
#[test]
fn a_gap_is_no_longer_than_the_silence_that_the_inputs_had_left() {
    let stop = |age: u64, passed| Stop {
        period: 5,
        silence_left: Some(seconds(15 - age)),
        passed,
        ..STOP
    };
    // The last frame was on a reading of 14 s, and then on one of 10 s.
    stop(14, seconds(5)).is_too_long(seconds(5));
    stop(10, seconds(5)).goes_on(seconds(5), 0);
    stop(10, seconds(5) + NANO).is_too_long(seconds(5) + NANO);
    stop(10, seconds(6)).is_too_long(seconds(6));
    // Nothing left is not the same as no such input, and much of it does not make the other limit longer.
    stop(15, seconds(5)).is_too_long(seconds(5));
    let no_check = Stop {
        silence_left: None,
        ..stop(0, seconds(6))
    };
    no_check.goes_on(seconds(6), 0);
    stop(0, millis(6_250)).goes_on(millis(6_250), 0);
    stop(0, millis(6_250) + NANO).is_too_long(millis(6_250) + NANO);
    // An instant that comes too soon is left out first, and the silence lasts until the next one.
    let after_a_reboot = |age| Stop {
        has_rebooted: true,
        ..stop(age, seconds(1))
    };
    after_a_reboot(9).goes_on(seconds(6), 1);
    after_a_reboot(10).is_too_long(seconds(6));
}

#[test]
fn a_time_of_day_that_went_more_than_two_seconds_ahead_of_the_boot_clock_makes_the_gap_unknown() {
    let ahead = |ahead| Stop {
        passed: seconds(300),
        ahead,
        ..STOP
    };
    for trusted in [(true, true), (true, false), (false, true), (false, false)] {
        let trusts = |stop| Stop {
            was_trusted: trusted.0,
            is_trusted: trusted.1,
            ..stop
        };
        for less in [Duration::ZERO, seconds(1), seconds(2)] {
            trusts(ahead(less)).goes_on(seconds(300), 0);
        }
        for more in [seconds(2) + MICRO, seconds(3), HOUR] {
            trusts(ahead(more)).is_unknown(WhyUnknown::TimeMayBeLost);
        }
    }
    for behind in [seconds(1), seconds(3), HOUR * 24 * 365] {
        let set_back = Stop {
            behind,
            ..ahead(Duration::ZERO)
        };
        set_back.goes_on(seconds(300), 0);
    }
    // After a reboot the time of day measures, and nothing is there to hold it against.
    let rebooted = Stop {
        has_rebooted: true,
        passed: seconds(297),
        ..ahead(seconds(3))
    };
    rebooted.goes_on(seconds(300), 0);
}

#[test]
fn a_confirmed_loss_is_in_the_gap_and_explains_as_much_of_a_step_and_a_possible_one_ends_the_state()
{
    let lost = |confirmed, possible| Stop {
        passed: seconds(300),
        lost: LostTime {
            confirmed,
            possible,
        },
        ..STOP
    };
    let ahead = |ahead, stop| Stop { ahead, ..stop };
    let (none, minute) = (Duration::ZERO, seconds(60));
    lost(minute, none).goes_on(seconds(360), 0);
    lost(seconds(75), none).goes_on(seconds(375), 0);
    lost(seconds(75) + NANO, none).is_too_long(seconds(375) + NANO);
    ahead(seconds(2), lost(minute, none)).goes_on(seconds(360), 0);
    ahead(seconds(3), lost(minute, none)).is_unknown(WhyUnknown::TimeMayBeLost);
    // The clock was set back again since, so the two of them do not show it.
    lost(none, minute).is_unknown(WhyUnknown::TimeMayBeLost);
    lost(minute, NANO).is_unknown(WhyUnknown::TimeMayBeLost);
    // A first synchronisation after a reboot is such a step. The time of day is right after it, and has all of the gap.
    let synchronised = Stop {
        has_rebooted: true,
        ..lost(none, HOUR)
    };
    synchronised.goes_on(seconds(300), 0);
}

#[test]
fn a_gap_that_no_clock_can_measure_starts_the_rule_fresh() {
    let rebooted = |was_trusted, is_trusted| Stop {
        has_rebooted: true,
        passed: seconds(300),
        was_trusted,
        is_trusted,
        ..STOP
    };
    rebooted(true, true).goes_on(seconds(300), 0);
    rebooted(false, true).is_unknown(WhyUnknown::ClockNotTrustedThen);
    rebooted(true, false).is_unknown(WhyUnknown::ClockNotTrustedNow);
    rebooted(false, false).is_unknown(WhyUnknown::ClockNeverTrusted);
    let behind = Stop {
        passed: Duration::ZERO,
        behind: MICRO,
        ..rebooted(true, true)
    };
    behind.is_unknown(WhyUnknown::ClockReadsEarlier);
}

/// A later look can find nothing against the state, and it is gone all the same. Only trust in the clock can still come.
#[test]
fn every_no_ends_the_state_but_that_of_a_clock_that_is_not_trusted_yet() {
    for why in WhyUnknown::ALL {
        let waits = why == WhyUnknown::ClockNotTrustedNow;
        assert_eq!(
            Decision::GapUnknown(why).drops_the_state(),
            !waits,
            "{why:?}"
        );
    }
    for no in [
        Decision::ClassStartsFresh,
        Decision::Refused(Refusal::NoSnapshot),
        Decision::GapTooLong(HOUR),
    ] {
        assert!(no.drops_the_state(), "{no:?}");
    }
    let (gap, at) = (seconds(300), STOP.due());
    assert!(!Decision::Restored { gap, at }.drops_the_state());
}

/// Everything else is as good as it can be: the same boot, and a gap of a period.
#[test]
fn a_rule_that_counts_events_or_judges_a_day_does_not_go_on_and_the_others_do() {
    let stop = |class| Stop {
        class,
        passed: seconds(300),
        ..STOP
    };
    stop(RestartClass::DelayAndWindow).goes_on(seconds(300), 0);
    for class in [RestartClass::Counter, RestartClass::Daily] {
        assert_eq!(stop(class).decides(), Decision::ClassStartsFresh);
    }
}

/// Every set of what can be wrong at once. What is wrong with a snapshot has an order of its own, in its tests.
#[test]
fn of_several_causes_the_first_in_the_order_of_the_checks_counts() {
    for wrong in 0..16_u8 {
        let is_wrong = |which: u8| wrong & (1 << which) != 0;
        let mut stop = Stop {
            passed: seconds(300),
            ..STOP
        };
        if is_wrong(0) {
            stop.class = RestartClass::Counter;
        }
        if is_wrong(2) {
            stop.ahead = HOUR;
        }
        if is_wrong(3) {
            stop.passed = HOUR;
        }
        let last = stop.last_frame();
        let found = if is_wrong(1) {
            Err(Refusal::Altered)
        } else {
            Ok(&last)
        };
        let codes = [
            "class_starts_fresh",
            "damaged",
            "gap_unknown",
            "gap_too_long",
            "restored",
        ];
        let first = codes[wrong.trailing_zeros().min(4) as usize];
        assert_eq!(stop.decides_with(found).code(), first, "{wrong:04b}");
    }
}

/// The codes stay for good. Those of a snapshot are the refusals' own.
#[test]
fn each_of_the_ten_codes_is_given_and_two_of_them_have_the_length_of_the_gap() {
    let stop = |passed| Stop { passed, ..STOP };
    let refused = |why| STOP.decides_with(Err(why));
    let version = "0.12.0".to_owned();
    let counter = Stop {
        class: RestartClass::Counter,
        ..STOP
    };
    let stepped = Stop {
        ahead: HOUR,
        ..stop(seconds(300))
    };
    let decisions = [
        stop(seconds(300)).decides(),
        counter.decides(),
        refused(Refusal::NoSnapshot),
        refused(Refusal::Altered),
        refused(Refusal::NotTheLastStop(3)),
        refused(Refusal::OtherEngineVersion(version)),
        refused(Refusal::OtherInstance),
        stepped.decides(),
        stop(HOUR).decides(),
        // The engine says this one after the others were asked.
        Decision::Refused(Refusal::RefusedByEngine("a reason".to_owned())),
    ];
    let said = decisions.map(|decision| match decision.gap() {
        Some(gap) => format!("{} {}", decision.code(), gap.as_secs()),
        None => decision.code().to_owned(),
    });
    let expected = "restored 300
class_starts_fresh
no_snapshot
damaged
not_the_last_stop
other_engine_version
other_instance
gap_unknown
gap_too_long 3600
refused_by_engine";
    assert_eq!(said.join("\n"), expected);
}
