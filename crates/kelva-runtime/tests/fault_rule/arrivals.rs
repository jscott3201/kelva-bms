//! How long an input was silent. That is counted from the arrival of one reading to the arrival of the next, and not from
//! frame to frame. A rule with three inputs that report by change of value is in the tests of the crate itself.

use std::time::Duration;

use kelva_points::table::Quality;
use kelva_runtime::frame::{Frame, HoldCause, RunStart};

use crate::support::{CLEAR, COMMAND, Fan, PERIOD, RESTARTED, STATUS, held};

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// A rule that has settled in its run of this number, on inputs that are stale after `stale_after`. The next frame is due
/// in `phase`, which is a period at most.
fn settled(run: u64, stale_after: Duration, phase: Duration) -> Fan {
    let mut fan = Fan::with_stale_after([stale_after; 2]);
    fan.until_clear();
    for _ in 1..run {
        // One frame is missed.
        fan.clock.advance(PERIOD);
        fan.until_clear();
    }
    fan.take(COMMAND, true);
    fan.take(STATUS, true);
    assert_eq!(fan.step().unwrap().answer, CLEAR);
    fan.clock.advance(PERIOD - phase);
    fan
}

/// Gives the frames of a rule that has settled, up to the one that is on the last of these readings of the status. They
/// arrive that many milliseconds after the first of them. The next frame after that one is due in `phase`, and the
/// command is new in every frame.
fn frames_on(run: u64, readings: &[u64], stale_after: Duration, phase: u64) -> Vec<Frame> {
    let mut fan = settled(run, stale_after, ms(phase));
    let mut readings = readings.iter().copied().peekable();
    let mut now = 0;
    let mut go_to = |fan: &Fan, then: u64| {
        fan.clock.advance(ms(then - now));
        now = then;
    };
    let mut frames = Vec::new();
    let mut due = phase;
    while readings.peek().is_some() {
        while let Some(arrives) = readings.next_if(|arrives| *arrives <= due) {
            go_to(&fan, arrives);
            fan.take(STATUS, true);
        }
        go_to(&fan, due);
        fan.take(COMMAND, true);
        frames.push(fan.step().unwrap());
        due += 5000;
    }
    frames
}

/// The number of the run, the place of the frame in it, and why it began.
fn began(frame: &Frame) -> (u64, u64, RunStart) {
    (frame.run.number, frame.number, frame.run.cause)
}

/// The frames that are on the two readings are 15 s apart, which is not too long. In a later run the times count from its
/// own first frame.
#[test]
fn a_silence_of_19_9_s_between_two_frames_that_are_15_s_apart_ends_the_run() {
    for (run, cause) in [(1, RunStart::Load), (2, RunStart::FrameMissed)] {
        let frames = frames_on(run, &[0, 19_900], seconds(15), 4950);
        let [first, second, third, last] = &frames[..] else {
            panic!("{frames:?}");
        };
        for (frame, number) in [first, second, third].into_iter().zip(5..) {
            assert_eq!(began(frame), (run, number, cause));
            assert_eq!(frame.answer, CLEAR);
        }
        assert_eq!(last.due, first.due.saturating_add(seconds(15)));
        assert_eq!(began(last), (run + 1, 0, RunStart::InputGap));
        assert_eq!(last.answer, RESTARTED);
        // It is the silence that counts: a millisecond less than it may last, and one more.
        for (next, is_too_long) in [(14_999, false), (15_001, true)] {
            let frames = frames_on(run, &[0, next], seconds(15), 4950);
            let ran = frames.last().unwrap().run.number;
            assert_eq!(ran, run + u64::from(is_too_long), "{next}");
        }
    }
}

/// In how many of 100 places of the frames between the reads the rule starts fresh, and in how many a frame is on every
/// one of the readings. A place where the two do not exclude each other fails the test.
fn fresh_starts(readings: &[u64]) -> (usize, usize) {
    let (mut fresh, mut all_used) = (0, 0);
    for phase in (50..=5000).step_by(50) {
        let is_on = |due: u64, reading: &[u64]| reading[0] <= due && due < reading[1];
        let has_a_frame = |reading: &[u64]| {
            let mut frames = (0..10).map(|number| phase + number * 5000);
            frames.any(|due| is_on(due, reading))
        };
        let is_each_used = readings.windows(2).all(has_a_frame);
        let frames = frames_on(1, readings, seconds(14), phase);
        // The gate held none of them, whatever the tracker says.
        assert!(frames.iter().all(|frame| !frame.outputs.is_empty()));
        let is_fresh = frames.last().unwrap().run.number > 1;
        assert_ne!(is_fresh, is_each_used, "{phase}");
        fresh += usize::from(is_fresh);
        all_used += usize::from(is_each_used);
    }
    (fresh, all_used)
}

/// The status is read every 5 s and is stale after 14 s. The read at 5 s is missed, and from then on each answer takes
/// a second. So there are 11 s from one reading to the next, and up to 15 s from the one frame to the other.
#[test]
fn one_missed_read_and_a_slow_answer_do_not_start_the_rule_fresh_when_a_frame_is_on_every_reading()
{
    assert_eq!(fresh_starts(&[0, 11_000, 16_000, 21_000]), (0, 100));
}

/// The same, but only the answer after the missed read is slow. In every fifth place the next one comes before a frame
/// was on it. This is the known cost of asking the frames for the readings, and AIO-1145 ends it.
#[test]
fn one_missed_read_starts_the_rule_fresh_when_no_frame_was_on_the_reading_after_it() {
    assert_eq!(fresh_starts(&[0, 11_000, 15_000, 20_000]), (20, 80));
}

/// The status is read every 2 s at most, and the frames are on the first reading and on the last, which are 6.9 s apart.
/// This is the same known cost, and it needs no missed read when the stale-after is shorter than a period and the time
/// between two reads together.
#[test]
fn a_rule_can_start_fresh_although_every_read_was_answered_when_its_stale_after_is_short() {
    for (stale_after, runs) in [(6, 2), (7, 1)] {
        let readings = [0, 1950, 3900, 5400, 6900];
        let frames = frames_on(1, &readings, seconds(stale_after), 1900);
        let ran: Vec<_> = frames.iter().map(|frame| frame.run.number).collect();
        assert_eq!(ran, [1, runs], "{stale_after}");
    }
}

/// The boot clock loses 16 s, so by it the reading is 48 s old in a frame in which it is 64 s old in truth.
#[test]
fn a_reading_from_before_a_step_counts_in_no_frame_although_it_looks_young_enough() {
    let mut fan = settled(1, seconds(60), seconds(3));
    fan.take(STATUS, true);
    let read = fan.now();
    let frame_after = |fan: &mut Fan, wait: u64| {
        fan.clock.advance(seconds(wait));
        fan.take(COMMAND, true);
        fan.step().unwrap()
    };
    for wait in [3, 5, 5, 5] {
        assert_eq!(frame_after(&mut fan, wait).answer, CLEAR);
    }
    // It is 20 s after the reading.
    fan.clock.advance(seconds(2));
    fan.lose(seconds(16));
    let mut last = None;
    for wait in [3, 5, 5, 5, 5, 5] {
        let waits = frame_after(&mut fan, wait);
        assert_eq!(waits.answer, held(STATUS, HoldCause::Stale));
        let status = waits.inputs.iter().find(|input| &*input.name == STATUS);
        assert_eq!(status.unwrap().quality, Some(Quality::Ok));
        last = Some(waits.read_at);
    }
    let last = last.unwrap();
    let by_the_clock = last.monotonic().checked_duration_since(read.monotonic());
    let in_truth = last.civil().duration_since(read.civil());
    assert_eq!(
        (by_the_clock, in_truth.ok()),
        (Some(seconds(48)), Some(seconds(64)))
    );
    // A reading that arrived after the report is all that the rule waits for.
    fan.take(STATUS, true);
    let after = frame_after(&mut fan, 5);
    assert_eq!(began(&after), (2, 0, RunStart::ClockStep));
    for answer in [RESTARTED, RESTARTED, CLEAR] {
        assert_eq!(frame_after(&mut fan, 5).answer, answer);
    }
}
