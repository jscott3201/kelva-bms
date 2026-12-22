//! Late frames, missed frames and clocks that move.

use std::time::Duration;

use kelva_runtime::frame::{Answer, Frame, RunStart};

use crate::support::{CLEAR, COMMAND, Fan, PERIOD, RESTARTED, STATUS, is_on, start};

/// New samples of both points and the frame that is due now, and no wait after it.
fn frame_now(fan: &mut Fan, command: bool, status: bool) -> Frame {
    fan.take(COMMAND, command);
    fan.take(STATUS, status);
    fan.step().unwrap()
}

#[test]
fn a_frame_runs_once_and_not_before_it_is_due() {
    let mut fan = Fan::new();
    frame_now(&mut fan, true, true);
    assert_eq!(fan.step(), None);
    fan.clock.advance(PERIOD - Duration::from_nanos(1));
    assert_eq!(fan.step(), None);
    fan.clock.advance(Duration::from_nanos(1));
    assert_eq!(fan.instance.next_due(), fan.now().monotonic());
    assert_eq!(fan.step().unwrap().number, 1);
}

#[test]
fn a_late_frame_runs_with_its_own_time_and_the_program_cannot_tell() {
    let run = |late_by: Duration| -> Vec<Frame> {
        let mut fan = Fan::new();
        (0..8)
            .map(|number| {
                let late_by = if number == 5 { late_by } else { Duration::ZERO };
                fan.clock.advance(late_by);
                let frame = frame_now(&mut fan, true, number < 4);
                fan.clock.advance(PERIOD - late_by);
                frame
            })
            .collect()
    };
    let late_by = PERIOD / 4;
    let (on_time, late) = (run(Duration::ZERO), run(late_by));
    assert_eq!(late[5].late_by(), late_by);
    assert_eq!(late[7].answer, Answer::Fault);
    for (late, mut on_time) in late.into_iter().zip(on_time) {
        // Only the clock was read at another time.
        on_time.read_at = late.read_at;
        assert_eq!(late, on_time);
    }
}

#[test]
fn frames_late_by_a_varying_part_of_a_quarter_give_what_frames_on_the_tick_give() {
    let run = |late: bool| -> Vec<Frame> {
        let mut fan = Fan::new();
        (0..60_u32)
            .map(|number| {
                // 0 to 1.25 s in steps of 50 ms, in no order.
                let part = if late { number * 7 % 26 } else { 0 };
                let late_by = PERIOD / 100 * part;
                fan.clock.advance(late_by);
                // A start that fails, one that does not, and a fan that runs on.
                let (command, status) = match number {
                    0..10 => (true, false),
                    10..30 => (true, true),
                    _ => (false, true),
                };
                let frame = frame_now(&mut fan, command, status);
                fan.clock.advance(PERIOD - late_by);
                frame
            })
            .collect()
    };
    let (late, on_the_tick) = (run(true), run(false));
    assert!(late.iter().any(|frame| frame.late_by() == PERIOD / 4));
    let faults = late.iter().filter(|frame| frame.answer == Answer::Fault);
    assert_eq!(faults.count(), 7 + 27);
    for (late, mut on_the_tick) in late.into_iter().zip(on_the_tick) {
        on_the_tick.read_at = late.read_at;
        assert_eq!(late, on_the_tick);
    }
}

#[test]
fn a_frame_more_than_a_quarter_of_the_period_late_counts_for_no_tick() {
    let mut fan = Fan::new();
    fan.until_clear();
    let late_by = PERIOD / 4 + Duration::from_nanos(1);
    fan.clock.advance(late_by);
    let late = frame_now(&mut fan, true, true);
    assert_eq!((late.number, late.run.number, late.skipped), (0, 2, 0));
    assert_eq!(late.run.cause, RunStart::FrameLate);
    assert_eq!((late.engine_time, &late.answer), (late_by, &RESTARTED));
    assert_eq!(late.outputs.len(), 3);
    assert_eq!((late.run.origin, late.run.began), (late.due, late.read_at));

    // The next is due on the grid, and is the first of a run of its own.
    fan.clock.advance(PERIOD - late_by);
    let next = frame_now(&mut fan, true, true);
    assert_eq!((next.number, next.run.number, next.skipped), (0, 3, 0));
    // No instant was missed. The host starts fresh because the frame before was late.
    assert_eq!(next.run.cause, RunStart::FrameLate);
    assert_eq!(
        (next.engine_time, next.late_by()),
        (Duration::ZERO, Duration::ZERO)
    );
    // Only the late one was no observation of its tick.
    assert_eq!((late.continuous, next.continuous), (false, true));
}

#[test]
fn a_thread_held_up_before_it_copies_the_inputs_runs_a_late_frame() {
    let mut fan = Fan::new();
    fan.until_clear();
    // The thread looks at the clock on the tick. The mismatch is there when it copies the inputs.
    let held_up = Duration::from_millis(4900);
    let late = fan.step_held_up(held_up, true, false);
    assert_eq!((late.late_by(), late.read_at), (held_up, fan.now()));
    assert_eq!((late.number, late.engine_time), (0, held_up));
    assert_eq!(late.run.cause, RunStart::FrameLate);
    assert_eq!((&late.answer, late.continuous), (&RESTARTED, false));

    // So the 15 s count from the next tick, and not from the one that the thread looked at.
    fan.clock.advance(PERIOD - held_up);
    assert_eq!(fan.answers(3, true, false), [RESTARTED; 3]);
    let fault = fan.frame(true, false);
    assert_eq!(fault.answer, Answer::Fault);
    assert_eq!(fault.due, late.due.saturating_add(PERIOD * 4));
}

#[test]
fn a_thread_held_up_for_no_more_than_a_quarter_of_the_period_is_on_time() {
    let mut fan = Fan::new();
    fan.until_clear();
    let frame = fan.step_held_up(PERIOD / 4, true, true);
    assert_eq!(frame.late_by(), PERIOD / 4);
    assert_eq!((frame.number, frame.engine_time), (4, PERIOD * 4));
    assert_eq!((frame.answer, frame.continuous), (CLEAR, true));
}

#[test]
fn a_thread_held_up_into_a_later_tick_runs_a_late_frame_and_goes_on_from_that_tick() {
    let ms = Duration::from_millis;
    let (late, missed) = (RunStart::FrameLate, RunStart::FrameMissed);
    // How long it is held up, the frames that it misses altogether, how late the next then is, and why that
    // one starts fresh.
    for (held_up, skipped, next_late_by, cause) in [
        (ms(5_000), 0, ms(0), late),
        (ms(5_500), 0, ms(500), late),
        (ms(16_000), 2, ms(1_000), missed),
    ] {
        let mut fan = Fan::new();
        fan.until_clear();
        let frame = fan.step_held_up(held_up, true, true);
        assert_eq!((frame.late_by(), frame.engine_time), (held_up, held_up));
        assert_eq!((&frame.answer, frame.continuous), (&RESTARTED, false));
        assert_eq!((frame.run.number, frame.run.cause), (2, late));

        assert!(fan.instance.next_due() <= fan.now().monotonic());
        let next = fan.step().unwrap();
        assert_eq!((next.skipped, next.late_by()), (skipped, next_late_by));
        assert_eq!((next.number, next.engine_time), (0, Duration::ZERO));
        assert_eq!((next.run.number, next.continuous), (3, true));
        assert_eq!(next.run.cause, cause);
        assert_eq!(next.answer, RESTARTED);
        assert_eq!(fan.step(), None);
    }
}

#[test]
fn a_mismatch_first_seen_in_a_late_frame_is_proven_from_the_next_tick_on() {
    let mut fan = Fan::new();
    let late_by = Duration::from_secs(4);
    fan.clock.advance(late_by);
    let first = frame_now(&mut fan, true, false);
    assert_eq!((first.number, first.engine_time), (0, late_by));
    assert_eq!(first.answer, RESTARTED);

    // 15 s from this frame, and not 11.
    fan.clock.advance(PERIOD - late_by);
    let on_time = fan.frame(true, false);
    assert_eq!((on_time.number, on_time.engine_time), (0, Duration::ZERO));
    // The engine's tracker finds nothing lost since the late frame. The host starts fresh all the same.
    assert_eq!(on_time.run.number, first.run.number + 1);
    assert_eq!(on_time.run.cause, RunStart::FrameLate);
    assert_eq!(on_time.answer, RESTARTED);
    assert_eq!(fan.answers(2, true, false), [RESTARTED, RESTARTED]);
    let fault = fan.frame(true, false);
    assert_eq!(fault.answer, Answer::Fault);
    assert_eq!(fault.due, on_time.due.saturating_add(PERIOD * 3));
}

#[test]
fn a_first_frame_that_comes_two_ticks_late_does_not_move_the_grid() {
    let mut fan = Fan::new();
    let start = fan.now().monotonic();
    fan.clock.advance(PERIOD * 2);
    for tick in 2..8 {
        let frame = fan.frame(true, true);
        assert_eq!(frame.due, start.saturating_add(PERIOD * tick));
        assert_eq!(frame.late_by(), Duration::ZERO);
        assert_eq!(frame.skipped, if tick == 2 { 2 } else { 0 });
        assert_eq!(frame.engine_time, PERIOD * (tick - 2));
        assert_eq!(frame.run.origin, start.saturating_add(PERIOD * 2));
    }
}

#[test]
fn after_a_missed_frame_the_rule_is_fresh_and_its_run_says_why() {
    let mut fan = Fan::new();
    let first_due = fan.now().monotonic();
    fan.frame(true, true);
    assert!(fan.frame(true, true).continuous);
    // The frame at 10 s is missed.
    fan.clock.advance(PERIOD);
    let at_15 = fan.frame(true, true);
    assert_eq!(at_15.due, first_due.saturating_add(PERIOD * 3));
    // Nothing came before it in its run.
    assert_eq!((at_15.continuous, at_15.skipped), (true, 1));
    assert_eq!((at_15.number, at_15.engine_time), (0, Duration::ZERO));
    assert_eq!(at_15.run.cause, RunStart::FrameMissed);

    let at_20 = fan.frame(true, true);
    assert_eq!(at_20.due, first_due.saturating_add(PERIOD * 4));
    assert_eq!((at_20.continuous, at_20.skipped), (true, 0));
    assert_eq!((at_20.number, at_20.run), (1, at_15.run));
}

#[test]
fn ten_missed_frames_run_one_frame_and_no_more() {
    let mut fan = Fan::new();
    fan.until_clear();
    fan.clock.advance(PERIOD * 10);
    let after = frame_now(&mut fan, true, true);
    assert_eq!((after.skipped, after.number, after.run.number), (10, 0, 2));
    assert_eq!(after.late_by(), Duration::ZERO);
    assert_eq!(fan.step(), None);
}

#[test]
fn a_missed_frame_counts_towards_no_delay() {
    // The mismatch is there before the missed frame and after it. Nobody saw what was between.
    let mut fan = Fan::new();
    fan.until_clear();
    assert_eq!(fan.answers(3, true, false), [CLEAR; 3]);
    fan.clock.advance(PERIOD);
    for _ in 0..3 {
        let frame = fan.frame(true, false);
        assert_eq!(frame.answer, RESTARTED);
        assert!(!is_on(&frame, "yFault"));
    }
    assert_eq!(fan.frame(true, false).answer, Answer::Fault);
}

#[test]
fn a_machine_that_was_suspended_for_an_hour_starts_fresh() {
    let mut fan = Fan::new();
    fan.until_clear();
    // Both clocks went on. The frames of that hour are not made up for.
    let hour = Duration::from_secs(3600);
    fan.clock.advance(hour);
    let after = frame_now(&mut fan, true, true);
    assert_eq!((after.skipped, after.number, after.run.number), (720, 0, 2));
    assert_eq!(after.answer, RESTARTED);
    assert_eq!(after.read_at.civil(), start() + PERIOD * 4 + hour);
}

#[test]
fn a_step_of_the_civil_clock_changes_no_frame_and_no_age() {
    let run = |step_civil_clock: bool| -> Vec<Frame> {
        let mut fan = Fan::new();
        let hours = Duration::from_secs(7200);
        (0..40_u32)
            .map(|number| {
                match number {
                    5 if step_civil_clock => fan.clock.set_civil(start() - hours),
                    11 if step_civil_clock => fan.clock.set_civil(start() + hours),
                    _ => {}
                }
                fan.take(COMMAND, true);
                // The status comes every 10 s, so that an age that followed the civil clock would show.
                if number % 2 == 0 {
                    fan.take(STATUS, number < 20);
                }
                fan.frame_as_is()
            })
            .collect()
    };
    let (stepped, steady) = (run(true), run(false));
    assert_eq!(steady.last().unwrap().answer, Answer::Fault);
    assert_eq!(stepped.len(), steady.len());
    for (number, (stepped, mut steady)) in stepped.into_iter().zip(steady).enumerate() {
        assert_eq!(
            stepped.read_at.civil() != steady.read_at.civil(),
            number >= 5
        );
        assert_eq!(stepped.read_at.monotonic(), steady.read_at.monotonic());
        steady.read_at = stepped.read_at;
        assert_eq!(stepped, steady);
    }
}
