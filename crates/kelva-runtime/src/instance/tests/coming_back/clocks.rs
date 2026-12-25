//! What the clocks can say against a stored state, when the rule is started and again at its first frame.

use super::*;

/// A fresh start because nobody can tell how long the gap is, at the first frame of all.
const UNKNOWN: (RunStart, u64, f64, &str, Option<Duration>) =
    (RunStart::Load, 0, 0.0, "gap_unknown", None);

/// Somebody sets the time of day, by this many milliseconds.
fn set_by(table: &Table, millis: i64) {
    let (now, by) = (
        table.now().civil(),
        Duration::from_millis(millis.unsigned_abs()),
    );
    table
        .clock
        .set_civil(if millis < 0 { now - by } else { now + by });
}

fn trusts(table: &Table, is_trusted: bool) {
    let state = if is_trusted {
        SimulatedTrust::trusted()
    } else {
        SimulatedTrust::untrusted()
    };
    table.trust.set(state.trust().now());
}

/// The machine may have been paused for as long as the time of day went ahead, however it came to agree again.
#[test]
fn a_time_of_day_that_went_further_than_the_boot_clock_means_a_fresh_start_whenever_it_did() {
    for (millis, goes_on) in [
        (3_600_000, false),
        (3_000, false),
        (2_001, false),
        (2_000, true),
        (1_000, true),
        (-3_000, true),
        (-3_600_000, true),
    ] {
        let expected = if goes_on {
            (RunStart::Restored, 0, 15.0, "restored", Some(PERIOD))
        } else {
            UNKNOWN
        };
        // Between the two processes.
        let stopped = Stopped::after(3);
        let mut back = stopped.back_after_all(PERIOD, |table| set_by(table, millis));
        back.book.work_off();
        assert_eq!(says(back.next()), expected, "{millis}");

        // Between the start of the rule and its first frame.
        let mut back = Stopped::after(3).back_after(PERIOD).loaded();
        set_by(&back.table, millis);
        assert_eq!(says(back.next()), expected, "{millis}");

        // While that frame copies its inputs.
        let mut back = Stopped::after(3).back_after(PERIOD).loaded();
        back.wait_for_the_next();
        back.table.take(HIGH, None);
        let mut readings = 0;
        let table = &back.table;
        let now = || {
            readings += 1;
            if readings == 2 {
                set_by(table, millis);
            }
            table.reads()
        };
        let frame = back.instance.step(now, &table.latest);
        assert_eq!(says(frame), expected, "{millis}");
    }
}

/// By trusted time the gap is known, whatever the time of day did in it.
#[test]
fn after_the_machine_started_again_only_the_length_of_the_gap_counts() {
    for (millis, gap) in [(3_000, 303), (-3_000, 297), (-60_000, 240)] {
        let mut back = Stopped::of_five_minutes()
            .rebooted_after(SECOND * 300)
            .loaded();
        set_by(&back.table, millis);
        let gap = Some(SECOND * gap);
        let restored = (RunStart::Restored, 0, 600.0, "restored", gap);
        assert_eq!(says(back.next()), restored, "{millis}");
    }
}

#[test]
fn a_clock_that_is_not_trusted_yet_can_be_until_the_first_frame_with_every_input() {
    let boots = |first: u64| {
        let stopped = Stopped::of_five_minutes();
        let back = stopped.rebooted_after_all(SECOND * first as u32, |table| trusts(table, false));
        back.loaded()
    };
    let restored = |number, gap: u32| {
        let gap = Some(SECOND * gap);
        (RunStart::Restored, number, 600.0, "restored", gap)
    };
    let mut back = boots(300);
    trusts(&back.table, true);
    assert_eq!(says(back.next()), restored(0, 300));

    // It measures the gap as always, and an instant can still come too soon.
    let mut back = boots(40);
    trusts(&back.table, true);
    assert!(back.next().is_none());
    assert_eq!(says(back.next()), restored(0, 340));

    // Nobody can tell yet that this instant comes too soon. It is held for its input, and says so.
    let mut back = boots(40);
    let held = back.next_on(f64::NAN).unwrap();
    assert!(warms(&held));
    trusts(&back.table, true);
    let first = back.next();
    assert_eq!(first.as_ref().unwrap().run.number, held.run.number + 1);
    assert_eq!(first.as_ref().unwrap().skipped, 0);
    assert_eq!(says(first), restored(0, 340));
}

/// The clock was ahead when nobody trusted it yet. The second instant comes a minute after the last frame, by the right time.
#[test]
fn an_instant_that_comes_too_soon_after_one_that_was_held_is_left_out_and_ends_no_run() {
    let stopped = Stopped::of_five_minutes();
    let back = stopped.rebooted_after_all(SECOND * 100, |table| trusts(table, false));
    let mut back = back.loaded();
    let held = back.next_on(f64::NAN).unwrap();
    set_by(&back.table, -340_000);
    trusts(&back.table, true);
    let due = back.instance.next_due();
    assert!(back.next().is_none());
    assert_eq!(back.instance.next_due(), due.saturating_add(SECOND * 300));

    let first = back.next().unwrap();
    assert_eq!((first.run.number, first.skipped), (held.run.number + 1, 0));
    assert_eq!(first.run.origin, first.due);
    // Whoever compares when the two frames were due learns that nothing is lost between them.
    assert_eq!(first.left_out, 1);
    let restored = (RunStart::Restored, 0, 600.0, "restored", Some(SECOND * 360));
    assert_eq!(says(Some(first)), restored);
    assert_eq!(back.next().unwrap().left_out, 0);
}

/// The clock was ahead by more, and the thread did not look at the first of the two.
#[test]
fn an_instant_that_nobody_looked_at_before_one_that_is_left_out_counts_as_left_out_too() {
    let stopped = Stopped::of_five_minutes();
    let back = stopped.rebooted_after_all(SECOND * 100, |table| trusts(table, false));
    let mut back = back.loaded();
    assert_eq!(back.next_on(f64::NAN).unwrap().left_out, 0);
    set_by(&back.table, -640_000);
    trusts(&back.table, true);
    back.table.clock.advance(SECOND * 600);
    let second = held_up(&mut back.instance, &back.table, HIGH, Duration::ZERO);
    assert!(second.is_none());
    // A frame that is held tells of them as well. Its input has passed before.
    let held = back.next_on(f64::NAN).unwrap();
    assert!(matches!(
        held.answer,
        Answer::NotEvaluated(NotEvaluated::InputHeld(_))
    ));
    assert_eq!((held.skipped, held.left_out), (0, 2));
}

#[test]
fn a_rule_does_not_wait_for_a_clock_that_is_not_trusted_at_its_first_frame() {
    // Never, or not any more.
    for at_the_start in [false, true] {
        let stopped = Stopped::of_five_minutes();
        let mut back = stopped.rebooted_after_all(SECOND * 40, |table| trusts(table, at_the_start));
        back.book.work_off();
        trusts(&back.table, false);
        let first = back.next();
        assert_eq!(first.as_ref().unwrap().due.since_origin(), SECOND);
        assert_eq!(says(first), UNKNOWN);
        // It stays fresh, although the next instant would have been the right one.
        trusts(&back.table, true);
        let next = back.next().unwrap();
        assert_eq!((next.number, told(&next)), (1, 300.0));
        assert_eq!(next.run.decided.unwrap().code, "gap_unknown");
    }

    // The same frame decides when the loader is still at work.
    let stopped = Stopped::of_five_minutes();
    let mut back = stopped.rebooted_after_all(SECOND * 40, |table| trusts(table, false));
    assert_eq!(back.next().unwrap().answer, LOADING);
    back.book.work_off();
    trusts(&back.table, true);
    assert_eq!(says(back.next()), UNKNOWN);
}

/// Nothing makes up for any of these later. The clocks are right again at the first frame, and it is an instant that
/// could have had the state.
#[test]
fn whatever_else_hides_the_gap_drops_the_state_before_the_loader_has_it() {
    let five_minutes = SECOND * 300;
    let untrusted = || {
        let mut stopped = Stopped::of_five_minutes();
        trusts(&stopped.table, false);
        stopped.table.clock.advance(five_minutes);
        frame(&mut stopped.instance, &stopped.table, HIGH);
        stopped
    };
    let told = |back: &Table| {
        let before = back.now().civil();
        back.lose_an_hour();
        back.clock.set_civil(before);
    };
    let same_boot = || {
        let stopped = Stopped::of_five_minutes();
        let (table, found) = (Table::new(), stopped.found(BOOT));
        Back::start(table, stopped.binds, found, None)
    };
    let cases: [(&str, Back); 6] = [
        ("then", untrusted().rebooted_after(five_minutes)),
        (
            "never",
            untrusted().rebooted_after_all(five_minutes, |table| trusts(table, false)),
        ),
        (
            "earlier",
            Stopped::of_five_minutes().rebooted_after_all(five_minutes, |it| set_by(it, -600_000)),
        ),
        ("the boot clock", same_boot()),
        (
            "ahead",
            Stopped::after(3).back_after_all(PERIOD, |table| set_by(table, 3_000)),
        ),
        ("told", Stopped::after(3).back_after_all(PERIOD, told)),
    ];
    for (why, mut back) in cases {
        back.faults().panic_at(&[Place::Restore]);
        back.book.work_off();
        assert_eq!(back.faults().panics_left(), 1, "{why}");
        match why {
            "earlier" => set_by(&back.table, 600_000),
            "ahead" => set_by(&back.table, -3_000),
            _ => trusts(&back.table, true),
        }
        assert_eq!(says(back.next()), UNKNOWN, "{why}");
    }
}

/// The hour is lost between the start and the first frame, and the time of day agrees again by then.
#[test]
fn a_loss_that_is_told_before_the_first_frame_drops_the_state_when_no_clock_shows_it() {
    let mut back = Stopped::after(3).back_after(PERIOD).loaded();
    let before = back.table.now().civil();
    back.table.lose_an_hour();
    back.table.clock.set_civil(before);
    let (cause, number, time, code, gap) = says(back.next());
    assert_eq!((number, time, code, gap), (0, 0.0, "gap_unknown", None));
    assert_eq!(cause, RunStart::ClockStep);
}
