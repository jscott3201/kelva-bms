//! What a gap is by each clock, and when nobody can tell. A real instance is in the crate's test of the fault rule.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::collections::BTreeSet;

use kelva_base::cases::{self, Failure, UnderTest, after, at_once};
use kelva_base::clock::trust::{BootWait, ClockState, SimulatedTrust, TrustReason};
use kelva_base::clock::{Clock, SimulatedClock};

use super::*;

mod model;

const HOUR: Duration = Duration::from_secs(3600);
const MICRO: Duration = Duration::from_micros(1);

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

const fn known(count: u64) -> Gap {
    Gap::Known(seconds(count))
}

/// A morning in January 2027.
fn morning() -> SystemTime {
    UNIX_EPOCH + seconds(1_800_000_000)
}

/// A machine in one run of its boot clock. Two with the same name are in the same run.
struct Machine {
    boot: BootId,
    clock: SimulatedClock,
    trust: SimulatedTrust,
}

impl Machine {
    /// One that has run for an hour when it is `civil`.
    fn running(boot: &str, civil: SystemTime, is_trusted: bool) -> Self {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        clock.advance(HOUR);
        clock.set_civil(civil);
        Self {
            boot: BootId::new(boot).unwrap(),
            clock,
            trust: SimulatedTrust::new(state(is_trusted)),
        }
    }

    /// The same machine in its next run. Its boot clock reads an hour here too, so only the name tells the runs apart.
    fn starts_again(&self, civil: SystemTime, is_trusted: bool) -> Self {
        let again = Self::running("two", civil, is_trusted);
        assert_ne!(again.boot, self.boot);
        again
    }

    fn trusts_its_clock(&self, is_trusted: bool) {
        self.trust.set(state(is_trusted));
    }

    fn sets_the_clock_back(&self, by: Duration) {
        self.clock.set_civil(self.clock.clock().now().civil() - by);
    }

    /// The reading that a check or a frame takes for itself.
    fn read(&self) -> Reading {
        self.trust.trust().read(&self.clock.clock())
    }

    /// The mark of a frame that runs now.
    fn mark(&self) -> Mark {
        Mark::of(&self.boot, self.read())
    }

    /// A check for an instance whose next frame is due in this time.
    fn check(&self, mark: &Mark, due_in: Duration, lost: LostTime) -> Gap {
        let next_due = self.clock.clock().now().monotonic();
        let next_due = next_due.saturating_add(due_in);
        mark.gap_until(next_due, &self.boot, self.read(), lost)
    }

    /// A check at the frame itself, with nothing lost.
    fn check_now(&self, mark: &Mark) -> Gap {
        self.check(mark, Duration::ZERO, LostTime::NOTHING)
    }
}

fn state(is_trusted: bool) -> ClockState {
    let reason = if is_trusted {
        TrustReason::Synchronised
    } else {
        TrustReason::NoBatteryBackedClock
    };
    ClockState {
        reason,
        wait: BootWait::Untrusted,
    }
}

const TRUSTED_OR_NOT: [bool; 2] = [true, false];

#[test]
fn within_one_boot_the_boot_clock_measures_whatever_the_time_of_day_says() {
    for (then, now) in TRUSTED_OR_NOT
        .map(|then| TRUSTED_OR_NOT.map(|now| (then, now)))
        .concat()
    {
        for civil in [
            UNIX_EPOCH - HOUR,
            morning() - HOUR,
            morning(),
            morning() + HOUR,
        ] {
            let machine = Machine::running("one", morning(), then);
            let mark = machine.mark();
            machine.clock.advance(seconds(20));
            machine.clock.set_civil(civil);
            machine.trusts_its_clock(now);
            assert_eq!(
                machine.check_now(&mark),
                known(20),
                "{then} {now} {civil:?}"
            );
        }
    }
}

#[test]
fn across_a_reboot_the_time_of_day_measures_only_when_it_was_trusted_at_both_ends() {
    let rows = [
        (true, true, known(20)),
        (false, true, Gap::Unknown(WhyUnknown::ClockNotTrustedThen)),
        (true, false, Gap::Unknown(WhyUnknown::ClockNotTrustedNow)),
        (false, false, Gap::Unknown(WhyUnknown::ClockNeverTrusted)),
    ];
    for (then, now, gap) in rows {
        let before = Machine::running("one", morning(), then);
        let mark = before.mark();
        let after = before.starts_again(morning() + seconds(20), now);
        assert_eq!(after.check_now(&mark), gap, "{then} {now}");
    }
}

/// The boot clock of the new run reads just what the old one did, and later than that, so only the name tells them apart.
#[test]
fn after_a_boot_with_an_untrusted_clock_no_gap_is_known() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    for civil in [UNIX_EPOCH, morning() - HOUR, morning(), morning() + HOUR] {
        let after = before.starts_again(civil, false);
        for _ in 0..3 {
            for due_in in [Duration::ZERO, seconds(4), HOUR] {
                let gap = after.check(&mark, due_in, LostTime::NOTHING);
                assert_eq!(gap, Gap::Unknown(WhyUnknown::ClockNotTrustedNow));
            }
            after.clock.advance(seconds(5));
        }
    }
}

#[test]
fn a_confirmed_loss_is_added_to_a_gap_by_the_boot_clock() {
    let machine = Machine::running("one", morning(), true);
    let mark = machine.mark();
    machine.clock.advance(seconds(20));
    let lost = LostTime {
        confirmed: seconds(10),
        ..LostTime::NOTHING
    };
    assert_eq!(machine.check(&mark, Duration::ZERO, lost), known(30));
    assert_eq!(machine.check(&mark, seconds(5), lost), known(35));
}

/// The machine was paused for 10 s before the stop. The time of day was put right after that, so it has them in it.
#[test]
fn a_gap_of_20_s_by_the_time_of_day_stays_20_s_with_a_confirmed_loss_of_10_s_before_the_stop() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    before.clock.set_civil(morning() + seconds(10));
    let lost = LostTime {
        confirmed: seconds(10),
        ..LostTime::NOTHING
    };
    let after = before.starts_again(morning() + seconds(20), true);
    assert_eq!(after.check(&mark, Duration::ZERO, lost), known(20));
}

#[test]
fn a_possible_loss_adds_nothing_by_either_clock() {
    let lost = LostTime {
        possible: HOUR,
        ..LostTime::NOTHING
    };
    let machine = Machine::running("one", morning(), true);
    let mark = machine.mark();
    machine.clock.advance(seconds(20));
    assert_eq!(machine.check(&mark, Duration::ZERO, lost), known(20));
    let after = machine.starts_again(morning() + seconds(20), true);
    assert_eq!(after.check(&mark, Duration::ZERO, lost), known(20));
    let both = LostTime {
        confirmed: seconds(1),
        ..lost
    };
    assert_eq!(machine.check(&mark, Duration::ZERO, both), known(21));
}

#[test]
fn a_trusted_clock_that_reads_earlier_than_the_last_accepted_frame_measures_nothing() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    let earlier = Gap::Unknown(WhyUnknown::ClockReadsEarlier);
    let after = before.starts_again(morning() - seconds(40), true);
    assert_eq!(after.check_now(&mark), earlier);
    // Not 7 s: the frame that comes next is after the mark, and the clock that would say so is behind.
    let after = before.starts_again(morning() - seconds(3), true);
    assert_eq!(after.check(&mark, seconds(10), LostTime::NOTHING), earlier);
    let lost = LostTime {
        confirmed: HOUR,
        possible: HOUR,
    };
    assert_eq!(after.check(&mark, HOUR, lost), earlier);
}

/// It cannot happen, so the mark in the store is not to be believed. It is the reading of the boot clock that somebody
/// altered, or that of another run under the same name.
#[test]
fn a_boot_clock_that_reads_earlier_in_the_same_run_measures_nothing() {
    let machine = Machine::running("one", morning(), true);
    machine.clock.advance(MICRO);
    let mark = machine.mark();
    let lost = LostTime {
        confirmed: HOUR,
        possible: HOUR,
    };
    for civil in [morning(), morning() + HOUR] {
        let earlier = Machine::running("one", civil, true);
        for (due_in, lost) in [
            (Duration::ZERO, LostTime::NOTHING),
            (HOUR, LostTime::NOTHING),
            (HOUR, lost),
        ] {
            let gap = earlier.check(&mark, due_in, lost);
            assert_eq!(gap, Gap::Unknown(WhyUnknown::BootClockReadsEarlier));
        }
    }
}

#[test]
fn the_same_instant_is_a_gap_of_nothing_and_a_microsecond_earlier_is_none() {
    // Before 1970 too: that is where a clock that nobody has set can be.
    for then in [
        morning(),
        UNIX_EPOCH,
        UNIX_EPOCH + MICRO,
        UNIX_EPOCH - MICRO,
        UNIX_EPOCH - HOUR,
    ] {
        let before = Machine::running("one", then, true);
        let mark = before.mark();
        assert_eq!(before.check_now(&mark), known(0));
        let at = |civil| before.starts_again(civil, true).check_now(&mark);
        assert_eq!(at(then), known(0), "{then:?}");
        assert_eq!(at(then + MICRO), Gap::Known(MICRO), "{then:?}");
        assert_eq!(at(then + HOUR), Gap::Known(HOUR), "{then:?}");
        let earlier = Gap::Unknown(WhyUnknown::ClockReadsEarlier);
        assert_eq!(at(then - MICRO), earlier, "{then:?}");
        assert_eq!(at(then - HOUR), earlier, "{then:?}");
    }
}

/// The mark has whole microseconds. What it leaves out makes the gap longer.
#[test]
fn a_time_between_two_microseconds_never_makes_a_gap_shorter() {
    for around in [morning(), UNIX_EPOCH, UNIX_EPOCH - HOUR] {
        for nanos in 0..=2100 {
            let then = around + Duration::from_nanos(nanos);
            let before = Machine::running("one", then, true);
            let after = before.starts_again(then + seconds(20), true);
            let Gap::Known(gap) = after.check_now(&before.mark()) else {
                panic!("{then:?}");
            };
            assert!(gap >= seconds(20) && gap < seconds(20) + MICRO, "{gap:?}");
        }
    }
}

#[test]
fn the_time_from_the_check_to_the_next_frame_counts_by_either_clock() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    before.clock.advance(seconds(20));
    let after = before.starts_again(morning() + seconds(20), true);
    for machine in [&before, &after] {
        let gap = |due_in| machine.check(&mark, due_in, LostTime::NOTHING);
        assert_eq!(gap(seconds(4)), known(24));
        assert_eq!(gap(MICRO), Gap::Known(seconds(20) + MICRO));
        assert_eq!(gap(Duration::ZERO), known(20));
        // The instance runs the frame now, however long ago it was due.
        let long_ago = MonotonicTime::from_origin(MICRO);
        let gap = mark.gap_until(long_ago, &machine.boot, machine.read(), LostTime::NOTHING);
        assert_eq!(gap, known(20));
    }
}

/// The instance is loaded, and waits for an input. Its first frame is 5 s later.
#[test]
fn a_gap_that_was_known_at_load_is_unknown_at_the_first_frame_when_the_clock_was_set_back_since() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    let after = before.starts_again(morning() + seconds(20), true);
    assert_eq!(after.check(&mark, seconds(5), LostTime::NOTHING), known(25));
    after.clock.advance(seconds(5));
    assert_eq!(after.check_now(&mark), known(25));
    after.sets_the_clock_back(seconds(40));
    let earlier = Gap::Unknown(WhyUnknown::ClockReadsEarlier);
    assert_eq!(after.check_now(&mark), earlier);
}

/// Nothing in the reading shows it. The node's next look at the clock ends the trust, and then the gap is unknown.
#[test]
fn a_trusted_clock_that_was_set_back_but_not_to_before_the_mark_makes_the_gap_short_by_as_much() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    let after = before.starts_again(morning() + seconds(25), true);
    after.sets_the_clock_back(seconds(22));
    assert_eq!(after.check_now(&mark), known(3));
    after.trusts_its_clock(false);
    let not_now = Gap::Unknown(WhyUnknown::ClockNotTrustedNow);
    assert_eq!(after.check_now(&mark), not_now);
}

#[test]
fn the_check_at_the_first_frame_goes_by_the_trust_of_its_own_moment() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    let not_now = Gap::Unknown(WhyUnknown::ClockNotTrustedNow);
    let after = before.starts_again(morning() + seconds(20), true);
    assert_eq!(after.check(&mark, seconds(5), LostTime::NOTHING), known(25));
    after.clock.advance(seconds(5));
    after.trusts_its_clock(false);
    assert_eq!(after.check_now(&mark), not_now);
    // And the other way round. Whoever asked twice has one no, and starts fresh.
    after.trusts_its_clock(true);
    assert_eq!(after.check_now(&mark), known(25));
}

/// The clock of the new boot is an hour ahead. It is put right and trusted as soon as somebody has read it.
#[test]
fn a_wrong_time_never_goes_with_the_trust_that_came_right_after_it() {
    let before = Machine::running("one", morning(), true);
    let mark = before.mark();
    let after = before.starts_again(morning() + HOUR, false);
    let (clock, trust) = (after.clock.clone(), after.trust.clone());
    after.clock.after_reading(1, move || {
        clock.set_civil(morning() + seconds(20));
        trust.set(state(true));
    });
    let now = after.read();
    let gap = mark.gap_until(now.moment.monotonic(), &after.boot, now, LostTime::NOTHING);
    assert_eq!(gap, Gap::Unknown(WhyUnknown::ClockNotTrustedNow));
    assert_eq!(after.check_now(&mark), known(20));
}

#[test]
fn no_time_is_too_long_to_be_measured() {
    let last = UNIX_EPOCH + seconds(i64::MAX as u64);
    let machine = Machine::running("one", morning(), true);
    let mark = machine.mark();
    let lost = LostTime {
        confirmed: Duration::MAX,
        possible: Duration::MAX,
    };
    let longest = Gap::Known(Duration::MAX);
    machine.clock.advance(MICRO);
    // The boot clock read an hour at the mark, and the last instant that it has is due.
    let until_the_last = machine.check(&mark, Duration::MAX, LostTime::NOTHING);
    assert_eq!(until_the_last, Gap::Known(Duration::MAX - HOUR));
    assert_eq!(machine.check(&mark, Duration::ZERO, lost), longest);
    assert_eq!(machine.check(&mark, Duration::MAX, lost), longest);
    let mut row = MarkRow::from(&mark);
    row.at_utc_us = i64::MIN;
    let first = Mark::try_from(row).unwrap();
    let after = machine.starts_again(last, true);
    let Gap::Known(gap) = after.check_now(&first) else {
        panic!("it is measured");
    };
    assert!(gap > seconds(i64::MAX as u64));
    assert_eq!(
        after.check(&first, Duration::MAX, LostTime::NOTHING),
        longest
    );
}

#[test]
fn a_mark_comes_back_from_its_row_as_it_was() {
    let rows = [
        (morning(), true, 1_800_000_000_000_000),
        (
            morning() + Duration::from_nanos(1999),
            false,
            1_800_000_000_000_001,
        ),
        (UNIX_EPOCH, true, 0),
        (UNIX_EPOCH - Duration::from_nanos(1), true, -1),
        (UNIX_EPOCH - Duration::from_nanos(1001), false, -2),
    ];
    for (civil, is_trusted, at_utc_us) in rows {
        let machine = Machine::running("one", civil, is_trusted);
        let mark = machine.mark();
        let row = MarkRow::from(&mark);
        let expected = MarkRow {
            boot: "one".into(),
            boot_ns: 3_600_000_000_000,
            at_utc_us,
            clock_trusted: is_trusted.into(),
        };
        assert_eq!(row, expected);
        assert_eq!(Mark::try_from(row), Ok(mark));
    }
}

/// The mark is then from before the frame, so the gap can only be longer.
#[test]
fn a_boot_clock_of_more_than_292_years_is_stored_as_the_last_time_that_the_column_holds() {
    let machine = Machine::running("one", UNIX_EPOCH, true);
    machine.clock.advance(300 * 366 * 24 * HOUR);
    let row = MarkRow::from(&machine.mark());
    assert_eq!(row.boot_ns, i64::MAX);
}

/// The time of day at which a column has its last number, or its first.
const FURTHEST: Duration = Duration::from_micros(i64::MAX as u64);

/// The mark of a frame at `civil` by a trusted clock, and what a trusted clock says of it 20 s later, after a reboot.
fn marked_far_away(civil: SystemTime) -> (MarkRow, Gap) {
    let before = Machine::running("one", civil, true);
    let mark = before.mark();
    let after = before.starts_again(civil + seconds(20), true);
    (MarkRow::from(&mark), after.check_now(&mark))
}

#[test]
fn a_time_of_day_after_the_last_one_that_the_column_holds_is_stored_as_not_trusted() {
    let last = UNIX_EPOCH + FURTHEST;
    let (row, gap) = marked_far_away(last);
    assert_eq!((row.at_utc_us, row.clock_trusted), (i64::MAX, 1));
    assert_eq!(gap, known(20));
    for later in [last + MICRO, UNIX_EPOCH + seconds(i64::MAX as u64 - 20)] {
        let (row, gap) = marked_far_away(later);
        assert_eq!((row.at_utc_us, row.clock_trusted), (i64::MAX, 0));
        assert_eq!(gap, Gap::Unknown(WhyUnknown::ClockNotTrustedThen));
    }
}

/// Its nearest number would be a later time, and the gap too short.
#[test]
fn a_time_of_day_before_the_first_one_that_the_column_holds_is_stored_as_not_trusted() {
    let first = UNIX_EPOCH - FURTHEST - MICRO;
    let (row, gap) = marked_far_away(first);
    assert_eq!((row.at_utc_us, row.clock_trusted), (i64::MIN, 1));
    assert_eq!(gap, known(20));
    let earlier = [Duration::from_nanos(1), MICRO, HOUR].map(|by| first - by);
    for earlier in earlier {
        let (row, gap) = marked_far_away(earlier);
        assert_eq!((row.at_utc_us, row.clock_trusted), (i64::MIN, 0));
        assert_eq!(gap, Gap::Unknown(WhyUnknown::ClockNotTrustedThen));
    }
}

#[test]
fn a_row_that_can_be_no_mark_is_refused_with_what_is_wrong() {
    let good = MarkRow {
        boot: "one".into(),
        boot_ns: 0,
        at_utc_us: 0,
        clock_trusted: 0,
    };
    assert!(Mark::try_from(good.clone()).is_ok());
    type Alter = fn(&mut MarkRow);
    let rows: [(Alter, NotAMark); 9] = [
        (|row| row.boot.clear(), NotAMark::Boot),
        (|row| row.boot = "a b".into(), NotAMark::Boot),
        (|row| row.boot = "one\0".into(), NotAMark::Boot),
        (|row| row.boot = "b".repeat(1 << 20), NotAMark::Boot),
        (|row| row.boot_ns = -1, NotAMark::BootClock),
        (|row| row.boot_ns = i64::MIN, NotAMark::BootClock),
        (|row| row.clock_trusted = 2, NotAMark::Trust),
        (|row| row.clock_trusted = -1, NotAMark::Trust),
        (|row| row.clock_trusted = i64::MAX, NotAMark::Trust),
    ];
    let mut texts = BTreeSet::new();
    for (alter, why) in rows {
        let mut row = good.clone();
        alter(&mut row);
        assert_eq!(Mark::try_from(row), Err(why));
        texts.insert(why.to_string());
    }
    assert_eq!(texts.len(), 3, "each says what is wrong: {texts:?}");
}

/// Each number that a column can hold is a time, and a row with it gives a gap or none, whatever the clock says.
#[test]
fn an_altered_time_in_a_row_gives_a_gap_or_none_and_never_a_panic() {
    let machine = Machine::running("one", morning(), true);
    let after = machine.starts_again(morning(), true);
    for (boot_ns, at_utc_us) in [(0, i64::MIN), (0, -1), (i64::MAX, i64::MAX)] {
        let row = MarkRow {
            boot: "one".into(),
            boot_ns,
            at_utc_us,
            clock_trusted: 1,
        };
        let mark = Mark::try_from(row).unwrap();
        let is_later = boot_ns == i64::MAX;
        let gaps = [machine.check_now(&mark), after.check_now(&mark)];
        let unknown = [
            Gap::Unknown(WhyUnknown::BootClockReadsEarlier),
            Gap::Unknown(WhyUnknown::ClockReadsEarlier),
        ];
        if is_later {
            assert_eq!(gaps, unknown);
        } else {
            assert_eq!(gaps[0], Gap::Known(HOUR));
            assert!(matches!(gaps[1], Gap::Known(gap) if gap > HOUR));
        }
    }
}

/// The journal keeps them for good.
#[test]
fn each_cause_keeps_its_spelling() {
    let codes = [
        "clock_not_trusted_then",
        "clock_not_trusted_now",
        "clock_never_trusted",
        "clock_reads_earlier",
        "boot_clock_reads_earlier",
        "time_may_be_lost",
    ];
    assert_eq!(WhyUnknown::ALL.map(WhyUnknown::code), codes);
}

/// A program that stores the mark of each frame, and measures the gap in the first step after a start.
struct Program {
    machine: (BootId, Clock),
    stored: Option<MarkRow>,
    has_run: bool,
}

/// Whether the clock is trusted. Nobody has said so at first.
#[derive(Default)]
struct Trusted(bool);

impl UnderTest for Program {
    type Stored = Option<MarkRow>;
    type Inputs = Trusted;
    type Output = Gap;

    fn start(stored: Option<MarkRow>, clock: Clock, boot: BootId) -> Self {
        Self {
            machine: (boot, clock),
            stored,
            has_run: false,
        }
    }

    fn stop(self) -> Option<MarkRow> {
        self.stored
    }

    fn step(&mut self, trusted: &mut Trusted) -> Option<Gap> {
        let (boot, clock) = &self.machine;
        let now = SimulatedTrust::new(state(trusted.0)).trust().read(clock);
        let mark = self.stored.take().filter(|_| !self.has_run);
        self.has_run = true;
        self.stored = Some(MarkRow::from(&Mark::of(boot, now)));
        let mark = Mark::try_from(mark?).unwrap();
        Some(mark.gap_until(now.moment.monotonic(), boot, now, LostTime::NOTHING))
    }
}

#[test]
fn a_mark_in_the_store_is_worth_something_after_each_kind_of_restart_only_by_its_own_clock()
-> Result<(), Failure> {
    let trusted = |is_trusted| move |now: &mut Trusted| now.0 = is_trusted;
    let unknown = Gap::Unknown;
    let rows = [
        at_once().expect_nothing(),
        after(seconds(5)).expect_nothing(),
        after(seconds(20))
            .restart()
            .expect(known(20))
            .because("the boot clock needs no trust"),
        after(seconds(20))
            .power_returns()
            .expect(unknown(WhyUnknown::ClockNeverTrusted)),
        after(seconds(20))
            .power_returns()
            .set(trusted(true))
            .expect(unknown(WhyUnknown::ClockNotTrustedThen)),
        after(seconds(20)).power_returns().expect(known(20)),
        after(seconds(5)).expect_nothing(),
        after(HOUR).restart().expect(Gap::Known(HOUR)),
        after(seconds(20))
            .restart()
            .set_civil(morning() - HOUR)
            .expect(known(20))
            .because("nobody sets the boot clock"),
        after(seconds(20))
            .power_returns()
            .set_civil(morning() - 2 * HOUR)
            .expect(unknown(WhyUnknown::ClockReadsEarlier)),
        after(seconds(20))
            .power_returns()
            .set(trusted(false))
            .expect(unknown(WhyUnknown::ClockNotTrustedNow)),
    ];
    cases::run::<Program>(morning(), None, rows)
}

/// The time of day against the boot clock between the last frame and the capture. A step back of exactly 2 s is the
/// longest that a trusted clock may make.
#[test]
fn a_time_of_day_that_went_back_by_more_than_2_s_since_the_frame_is_not_trusted_any_more() {
    let (none, nano) = (Duration::ZERO, Duration::from_nanos(1));
    let boot = BootId::new("boot-1").unwrap();
    let after = |trust: &SimulatedTrust, passed, back, forward| {
        let clock = SimulatedClock::starting_at(morning());
        let frame = trust.trust().read(&clock.clock());
        clock.advance(passed);
        clock.set_civil(clock.clock().now().civil() - back + forward);
        let mark = Mark::saved_at(&boot, frame, clock.clock().now());
        let mut of_the_frame = Mark::of(&boot, frame);
        of_the_frame.clock_trusted = mark.clock_trusted;
        assert_eq!(mark, of_the_frame);
        mark.clock_trusted
    };
    let (trusted, untrusted) = (SimulatedTrust::trusted(), SimulatedTrust::untrusted());
    for passed in [none, seconds(1), seconds(299)] {
        for (back, forward, stays) in [
            (none, none, true),
            (seconds(2), none, true),
            (seconds(2) + nano, none, false),
            (HOUR, none, false),
            (none, HOUR, true),
        ] {
            let found = after(&trusted, passed, back, forward);
            assert_eq!(found, stays, "{passed:?}, {back:?}, {forward:?}");
            assert!(!after(&untrusted, passed, back, forward));
        }
    }
}

/// The boot clock never goes back, so nobody knows what happened when it did.
#[test]
fn a_boot_clock_that_went_back_since_the_frame_ends_the_trust_too() {
    let clock = SimulatedClock::starting_at(morning());
    let before = clock.clock().now();
    clock.advance(Duration::from_nanos(1));
    let frame = SimulatedTrust::trusted().trust().read(&clock.clock());
    let boot = BootId::new("boot-1").unwrap();
    assert!(Mark::saved_at(&boot, frame, frame.moment).clock_trusted);
    assert!(!Mark::saved_at(&boot, frame, before).clock_trusted);
}
