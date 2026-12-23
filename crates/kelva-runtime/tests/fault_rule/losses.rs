//! What was lost and shows in no frame: an input that was silent for too long, a subscription that lapsed, and a clock
//! that stood still.

use std::time::{Duration, SystemTime};

use kelva_points::sample::Value;
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::binding::InputBinding;
use kelva_runtime::frame::{Answer, Frame, HoldCause, NotEvaluated, RunStart};
use proptest::collection::vec;
use proptest::prelude::*;

use crate::support::{
    CLEAR, COMMAND, Fan, HOUR, ON_TIME, PERIOD, RESTARTED, STALE_AFTER, STATUS, TICK, answer_at,
    held, point, start,
};

/// The shortest time after which a sample is from after a loss.
const A_MOMENT: Duration = Duration::from_millis(1);

/// A stale-after that ends between two frames. The gate finds a silence only when a frame comes in the rest of it.
const BETWEEN_FRAMES: Duration = Duration::from_secs(12);

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// Takes a new sample of the command only, and runs the frame that is due.
fn frame_without_the_status(fan: &mut Fan) -> Frame {
    fan.take(COMMAND, true);
    fan.frame_as_is()
}

/// The place of the frame in its run, and why that run began.
fn began(frame: &Frame) -> (u64, RunStart) {
    (frame.number, frame.run.cause)
}

/// What the frame saw of the status.
fn quality_of_the_status(frame: &Frame) -> Option<Quality> {
    let status = frame.inputs.iter().find(|input| &*input.name == STATUS);
    status.unwrap().quality
}

/// No frame came while the status was stale, so the gate held none of them.
#[test]
fn a_silence_that_was_too_long_ends_the_run_although_no_frame_saw_the_input_stale() {
    let mut fan = Fan::with_stale_after([BETWEEN_FRAMES; 2]);
    fan.until_clear();
    for number in 4..6 {
        let frame = frame_without_the_status(&mut fan);
        assert_eq!((frame.number, frame.answer), (number, CLEAR));
    }
    // The last status is 15 s old.
    let after = fan.frame(true, true);
    assert_eq!(began(&after), (0, RunStart::InputGap));
    assert_eq!((after.run.number, after.answer), (2, RESTARTED));
    assert_eq!(fan.answers(3, true, true), [RESTARTED, RESTARTED, CLEAR]);
}

/// The status was off before the silence and is off after it. Nobody knows that it was off all the time.
#[test]
fn a_mismatch_before_and_after_a_silence_is_no_proof_of_a_fault() {
    let mut fan = Fan::with_stale_after([BETWEEN_FRAMES; 2]);
    fan.until_clear();
    assert_eq!(fan.frame(true, false).answer, CLEAR);
    for _ in 0..2 {
        assert_eq!(frame_without_the_status(&mut fan).answer, CLEAR);
    }
    // It would be 15 s of mismatch.
    let answers = fan.answers(4, true, false);
    assert_eq!(answers, [RESTARTED, RESTARTED, RESTARTED, Answer::Fault]);
}

#[test]
fn a_silence_is_measured_by_the_shorter_of_the_two_age_limits_of_an_input() {
    // That of the point is 15 s, and this is the binding's.
    for (max_age, cause) in [
        (Some(BETWEEN_FRAMES), RunStart::InputGap),
        (None, RunStart::Load),
    ] {
        let mut fan = Fan::with_status_bound(|binding| InputBinding { max_age, ..binding });
        fan.until_clear();
        for _ in 0..2 {
            frame_without_the_status(&mut fan);
        }
        let after = fan.frame(true, true);
        assert_eq!(after.run.cause, cause, "{max_age:?}");
    }
}

/// Each row: what happens to the status, how many frames pass meanwhile, and why the run after it begins.
#[test]
fn a_run_after_a_silence_or_a_lapse_says_so_and_one_after_a_hold_says_that_the_inputs_are_back() {
    type Row = (&'static str, fn(&Fan), usize, RunStart);
    let rows: [Row; 6] = [
        ("silent", |_| {}, 2, RunStart::InputGap),
        // The gate sees this one, in the frame in which the status is 15 s old.
        ("silent, and stale", |_| {}, 3, RunStart::InputsBack),
        (
            "lapsed",
            |fan| fan.losses.lapsed([point(STATUS)]),
            1,
            RunStart::InputGap,
        ),
        (
            "lapsed, and stale",
            |fan| fan.losses.lapsed([point(STATUS)]),
            5,
            RunStart::InputGap,
        ),
        (
            "disabled",
            |fan| fan.set_enabled(STATUS, false),
            2,
            RunStart::InputsBack,
        ),
        (
            "down",
            |fan| {
                let reason = FieldText::new("no answer");
                let down = fan.intake.mark_down(point(STATUS), reason, fan.now());
                down.unwrap();
            },
            2,
            RunStart::InputsBack,
        ),
    ];
    for (row, happens, frames, cause) in rows {
        let mut fan = Fan::with_stale_after([BETWEEN_FRAMES; 2]);
        fan.until_clear();
        happens(&fan);
        for _ in 0..frames {
            frame_without_the_status(&mut fan);
        }
        fan.set_enabled(STATUS, true);
        let after = fan.frame(true, true);
        assert_eq!(began(&after), (0, cause), "{row}");
        assert_eq!(after.answer, RESTARTED, "{row}");
        fan.answers(2, true, true);
        assert_eq!(fan.frame(true, true).answer, CLEAR, "{row}");
    }
}

#[test]
fn a_run_after_a_silence_waits_until_every_input_is_back_and_still_says_so() {
    let mut fan = Fan::with_stale_after([BETWEEN_FRAMES; 2]);
    fan.until_clear();
    for _ in 0..2 {
        frame_without_the_status(&mut fan);
    }
    // The status is there again, and the command is not.
    fan.set_enabled(COMMAND, false);
    for _ in 0..3 {
        fan.take(STATUS, true);
        let waits = fan.frame_as_is();
        assert_eq!(waits.answer, held(COMMAND, HoldCause::Disabled));
        assert_eq!(waits.outputs, []);
    }
    fan.set_enabled(COMMAND, true);
    let after = fan.frame(true, true);
    assert_eq!(began(&after), (0, RunStart::InputGap));
}

/// The value is ok for its point and young enough. Nobody knows whether it changed since.
#[test]
fn after_a_lapse_the_rule_waits_for_a_new_reading_of_that_input_alone() {
    let mut fan = Fan::new();
    fan.until_clear();
    fan.take(COMMAND, true);
    fan.take(STATUS, true);
    fan.losses.lapsed([point(STATUS)]);
    fan.clock.advance(A_MOMENT);
    let waits = fan.frame_as_is();
    assert_eq!(waits.answer, held(STATUS, HoldCause::Stale));
    assert_eq!(quality_of_the_status(&waits), Some(Quality::Ok));
    // The command was not lost, and no new one comes.
    fan.take(STATUS, true);
    let after = fan.frame_as_is();
    assert_eq!(began(&after), (0, RunStart::InputGap));
}

/// An input whose stale-after is no longer than a period has no tracker.
#[test]
fn after_a_step_of_the_clock_no_reading_from_before_it_reaches_the_rule_tracked_or_not() {
    for stale_after in [STALE_AFTER, BETWEEN_FRAMES, PERIOD] {
        let mut fan = Fan::with_stale_after([stale_after; 2]);
        fan.until_clear();
        for input in [COMMAND, STATUS] {
            fan.take(input, true);
        }
        fan.lose_an_hour();
        fan.clock.advance(A_MOMENT);
        let waits = fan.frame_as_is();
        assert_eq!(waits.answer, held(STATUS, HoldCause::Stale));
        // Nor does it do with one of the two.
        fan.take(STATUS, true);
        let waits = fan.frame_as_is();
        assert_eq!(waits.answer, held(COMMAND, HoldCause::Stale));
        let after = fan.frame(true, true);
        assert_eq!(began(&after), (0, RunStart::ClockStep));
        assert_eq!((after.run.number, after.answer), (2, RESTARTED));
        // It was one step, and it starts the rule fresh once.
        assert_eq!(fan.answers(3, true, true), [RESTARTED, RESTARTED, CLEAR]);
    }
}

#[test]
fn a_sample_counts_as_new_only_when_it_arrived_after_the_loss_was_told() {
    let mut fan = Fan::new();
    fan.until_clear();
    fan.clock.advance(A_MOMENT);
    let before = fan.now();
    fan.clock.advance(A_MOMENT);
    let at_the_moment = fan.now();
    fan.lose_an_hour();
    fan.clock.advance(A_MOMENT);
    // The one from before was on its way to the table all the time.
    for arrived in [before, at_the_moment] {
        for input in [COMMAND, STATUS] {
            answer_at(arrived, &fan.intake, input, Ok(Value::Boolean(true)), None);
        }
        let waits = fan.frame_as_is();
        assert_eq!(waits.answer, held(STATUS, HoldCause::Stale));
    }
    assert_eq!(began(&fan.frame(true, true)), (0, RunStart::ClockStep));
}

/// The trackers of the engine keep no time of a report. So every reading is held against it, in whichever frame of a run
/// it comes, and one that arrived at the very time of the report is too old. After a missed frame it is the first one of a
/// run.
#[test]
fn a_late_reading_from_before_a_lapse_counts_in_no_frame_of_a_run() {
    let places = (1..=6).flat_map(|frames| [(frames, false), (frames, true)]);
    for (frames, one_is_missed) in places {
        let mut fan = Fan::with_stale_after([BETWEEN_FRAMES; 2]);
        fan.answers(frames, true, true);
        if one_is_missed {
            fan.clock.advance(PERIOD);
        }
        let before = fan.now();
        fan.clock.advance(A_MOMENT);
        let lapsed = fan.now();
        fan.losses.lapsed([point(STATUS)]);
        fan.clock.advance(A_MOMENT);
        for arrived in [before, lapsed] {
            answer_at(arrived, &fan.intake, STATUS, Ok(Value::Boolean(true)), None);
            fan.take(COMMAND, true);
            let waits = fan.frame_as_is();
            assert_eq!(waits.answer, held(STATUS, HoldCause::Stale), "{frames}");
        }
        for number in 0..3 {
            let runs = fan.frame(true, true);
            assert_eq!(began(&runs), (number, RunStart::InputGap), "{frames}");
            assert_eq!(runs.run.number, 2, "{frames}");
        }
    }
}

/// The frame is told the time of its instant, which was before the loss. The samples are from after it all the same.
#[test]
fn a_sample_from_after_a_loss_counts_also_when_both_came_after_the_instant_of_the_frame() {
    let mut fan = Fan::new();
    fan.until_clear();
    fan.clock.advance(TICK);
    fan.lose_an_hour();
    fan.clock.advance(TICK);
    for input in [COMMAND, STATUS] {
        fan.take(input, true);
    }
    let after = fan.step().unwrap();
    assert_eq!(
        (after.late_by(), after.engine_time),
        (TICK * 2, Duration::ZERO)
    );
    assert_eq!(began(&after), (0, RunStart::ClockStep));
}

/// A bad sample from before the loss says as little about now as a good one.
#[test]
fn a_bad_sample_from_before_a_loss_is_stale_and_one_from_after_it_is_bad() {
    let mut fan = Fan::new();
    fan.until_clear();
    let bad = || Err(FieldText::new("device busy"));
    fan.answer(STATUS, bad(), None);
    fan.lose_an_hour();
    fan.clock.advance(A_MOMENT);
    fan.take(COMMAND, true);
    assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Stale));
    fan.answer(STATUS, bad(), None);
    assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Bad));
}

/// The boot clock stood still, so each frame has its instant and none was missed.
#[test]
fn a_machine_that_was_paused_for_an_hour_starts_fresh_and_makes_up_for_no_frame() {
    let mut fan = Fan::new();
    fan.until_clear();
    fan.lose_an_hour();
    fan.clock.advance(A_MOMENT);
    for input in [COMMAND, STATUS] {
        fan.take(input, true);
    }
    let after = fan.step().unwrap();
    assert_eq!(began(&after), (0, RunStart::ClockStep));
    assert_eq!((after.skipped, after.answer), (0, RESTARTED));
    let went_on = after.read_at.civil().duration_since(start());
    assert_eq!(went_on.unwrap(), PERIOD * 4 + HOUR + A_MOMENT);
    assert_eq!(fan.step(), None);
}

#[test]
fn a_time_of_day_that_goes_back_or_a_little_forward_starts_no_rule_fresh() {
    let back = |fan: &Fan| fan.now().civil() - HOUR;
    let a_little = |fan: &Fan| fan.now().civil() + seconds(2);
    let steps: [fn(&Fan) -> SystemTime; 2] = [back, a_little];
    for step in steps {
        let mut fan = Fan::new();
        fan.until_clear();
        let before = fan.now();
        fan.clock.set_civil(step(&fan));
        fan.losses.clock_stepped(before, fan.now());
        // The readings are those of the frame before.
        let next = fan.frame_as_is();
        assert_eq!((next.number, next.answer), (4, CLEAR));
    }
}

/// Of two losses the step is why the run begins, in whichever order they are told.
#[test]
fn of_a_step_and_a_lapse_before_one_frame_the_rule_tells_the_step_and_starts_fresh_once() {
    let step = Fan::lose_an_hour;
    let lapse = |fan: &Fan| fan.losses.lapsed([point(STATUS)]);
    let orders: [[fn(&Fan); 2]; 2] = [[step, lapse], [lapse, step]];
    for order in orders {
        let mut fan = Fan::new();
        fan.until_clear();
        for loss in order {
            loss(&fan);
            fan.clock.advance(A_MOMENT);
        }
        let after = fan.frame(true, true);
        assert_eq!(began(&after), (0, RunStart::ClockStep));
        assert_eq!(after.run.number, 2);
        assert_eq!(fan.answers(3, true, true), [RESTARTED, RESTARTED, CLEAR]);
    }
}

#[test]
fn a_second_loss_asks_for_a_reading_of_its_own_while_the_rule_waits_for_the_first() {
    // Whether the second one is a step, which asks for both inputs, or a lapse of the status alone.
    for is_step in [true, false] {
        let mut fan = Fan::new();
        fan.until_clear();
        fan.losses.lapsed([point(STATUS), point(COMMAND)]);
        fan.clock.advance(A_MOMENT);
        fan.take(COMMAND, true);
        assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Stale));
        for input in [COMMAND, STATUS] {
            fan.take(input, true);
        }
        if is_step {
            fan.lose_an_hour();
        } else {
            fan.losses.lapsed([point(STATUS)]);
        }
        fan.clock.advance(A_MOMENT);
        assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Stale));
        fan.take(STATUS, true);
        let next = fan.frame_as_is();
        if is_step {
            assert_eq!(next.answer, held(COMMAND, HoldCause::Stale));
            assert_eq!(began(&fan.frame(true, true)), (0, RunStart::ClockStep));
        } else {
            assert_eq!(began(&next), (0, RunStart::InputGap));
        }
    }
}

/// Their stale-after is 12 s in one row, where a tracker looks at each, and a multiple of the period in the other.
#[test]
fn two_inputs_whose_samples_never_come_in_one_frame_settle_and_go_on() {
    for stale_after in [BETWEEN_FRAMES, STALE_AFTER] {
        let mut fan = Fan::with_stale_after([stale_after; 2]);
        fan.take(COMMAND, true);
        for number in 0..200 {
            let input = if number % 2 == 0 { STATUS } else { COMMAND };
            fan.take(input, true);
            let frame = fan.frame_as_is();
            assert_eq!((frame.run.number, frame.number), (1, number));
            let answer = if number < 3 { RESTARTED } else { CLEAR };
            assert_eq!(frame.answer, answer, "{number}");
        }
    }
}

#[test]
fn an_input_that_is_read_faster_than_the_frames_come_never_starts_the_rule_fresh() {
    let mut fan = Fan::with_stale_after([BETWEEN_FRAMES; 2]);
    let every = Duration::from_millis(700);
    for number in 0..HOUR.as_secs() / PERIOD.as_secs() {
        for input in [COMMAND, STATUS] {
            fan.take(input, true);
        }
        let frame = fan.step().unwrap();
        assert_eq!((frame.run.number, frame.number), (1, number));
        assert!(frame.continuous);
        for _ in 0..5 {
            fan.clock.advance(every);
            fan.take(COMMAND, true);
            fan.take(STATUS, true);
        }
        fan.clock.advance(PERIOD - every * 5);
    }
}

/// What happens in the period before a frame, and how late that one is. Every time is in steps of [`TICK`].
#[derive(Clone, Copy, Debug)]
struct Before {
    late_by: u32,
    /// The samples of the command, and those of the status: when each comes, after the last instant, and what it says. Of
    /// two the frame sees only the later one.
    samples: [[Option<(u32, bool)>; 2]; 2],
    loss: Option<(u32, Loss)>,
}

#[derive(Clone, Copy, Debug)]
enum Loss {
    Step,
    /// Of the command, or of the status.
    Lapse(usize),
}

const INPUTS: [&str; 2] = [COMMAND, STATUS];

/// From just after the frame before to just before the frame looks, both of which can be after their instants. Some are
/// taken from a few, so that a sample and a loss often come at the same one.
fn moment() -> impl Strategy<Value = u32> {
    const LAST: u32 = 5 * ON_TIME;
    prop_oneof![
        0..=LAST,
        prop::sample::select(&[0, ON_TIME, ON_TIME + 1, 3 * ON_TIME, LAST][..]),
    ]
}

fn before_a_frame() -> impl Strategy<Value = Before> {
    let sample = || prop::option::weighted(0.3, (moment(), prop::bool::weighted(0.8)));
    let samples = || [sample(), sample()];
    let loss = prop_oneof![
        2 => Just(Loss::Step),
        1 => Just(Loss::Lapse(0)),
        1 => Just(Loss::Lapse(1)),
    ];
    let loss = prop::option::weighted(0.05, (moment(), loss));
    let late_by = prop::sample::select(vec![0, 0, 1, ON_TIME]);
    (late_by, [samples(), samples()], loss).prop_map(|(late_by, samples, loss)| Before {
        late_by,
        samples,
        loss,
    })
}

/// What is known of one input. Every time is since the first frame.
#[derive(Clone, Copy, Default)]
struct Known {
    /// How many samples have come.
    samples: u64,
    /// When the last one came, and what it said.
    last: Option<(Duration, bool)>,
    lost_at: Option<Duration>,
    /// The number of the sample that the run used last, and the time that counts for it.
    used: Option<(u64, Duration)>,
}

impl Known {
    /// The time that counts for the sample of the frame of `instant`: when it came, or the instant of the first frame that
    /// uses it when that is earlier.
    fn counts_at(&self, instant: Duration) -> Option<Duration> {
        let of_this_one = self.used.filter(|(used, _)| *used == self.samples);
        let first_use = || Some(self.last?.0.min(instant));
        of_this_one.map(|(_, at)| at).or_else(first_use)
    }

    /// Whether the input was silent for longer than `longest`, between the sample that the run used last and this one or
    /// since this one.
    fn was_silent(&self, instant: Duration, longest: Duration) -> bool {
        self.used
            .zip(self.counts_at(instant))
            .is_some_and(|((_, last), at)| at - last > longest || instant - at > longest)
    }
}

/// What the rule and the host promise together, worked out from the times alone.
struct Model {
    stale_after: [Duration; 2],
    known: [Known; 2],
    /// Why the run began, or why the next one will while there is none.
    begins: RunStart,
    /// The mismatch, if any, that each frame of the run has seen. Empty while there is no run.
    run: Vec<Option<&'static str>>,
}

impl Model {
    /// The place in its run of the frame of `instant` that runs at `now`, why that run began and what the answer is, or
    /// `None` when an input holds it. `told` is what was told of since the frame before.
    fn frame(
        &mut self,
        instant: Duration,
        now: Duration,
        told: Option<RunStart>,
    ) -> Option<((u64, RunStart), Answer)> {
        let usable: Vec<_> = { self.known.iter().zip(self.stale_after) }
            .map(|(known, stale_after)| {
                known.last.filter(|(came, _)| {
                    now - *came < stale_after && known.lost_at.is_none_or(|lost| *came > lost)
                })
            })
            .collect();
        // An input that is held was not silent, whatever else is wrong with it.
        let inputs = self.known.iter().zip(self.stale_after).zip(&usable);
        let mut inputs = inputs.filter(|(_, usable)| usable.is_some());
        let was_silent = inputs.any(|((known, stale_after), _)| {
            stale_after > PERIOD && known.was_silent(instant, stale_after)
        });
        // In the order in which they are given.
        let is_held = usable.contains(&None);
        let causes = [
            (told == Some(RunStart::ClockStep), RunStart::ClockStep),
            (told.is_some() || was_silent, RunStart::InputGap),
            (is_held, RunStart::InputsBack),
        ];
        if let Some((_, cause)) = causes.into_iter().find(|(is_so, _)| *is_so) {
            // What ended the run before counts too, while no other one has begun.
            let place = |cause| causes.iter().position(|(_, it)| *it == cause);
            if !self.run.is_empty() || place(cause) < place(self.begins) {
                self.begins = cause;
            }
            self.run.clear();
            self.known.iter_mut().for_each(|known| known.used = None);
        }
        let [Some((_, command)), Some((_, status))] = usable[..] else {
            return None;
        };
        for known in &mut self.known {
            known.used = known.counts_at(instant).map(|at| (known.samples, at));
        }
        self.run.push(match (command, status) {
            (true, false) => Some("yFailToStart"),
            (false, true) => Some("yUnexpectedRun"),
            _ => None,
        });
        let answer = match self.run.last_chunk::<4>() {
            None => RESTARTED,
            Some(seen) if seen[0].is_some() && seen.iter().all(|it| *it == seen[0]) => {
                Answer::Fault
            }
            Some(_) => CLEAR,
        };
        Some(((self.run.len() as u64 - 1, self.begins), answer))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Every answer rests on four frames in a row that used only readings from after the last loss, with no silence
    /// between two readings of an input that was longer than its stale-after. The run says what broke the one before.
    #[test]
    fn no_answer_rests_on_frames_from_both_sides_of_a_loss(
        stale_after in prop::array::uniform2(prop::sample::select(vec![4_u64, 5, 7, 12, 14, 15])),
        trace in vec(before_a_frame(), 1..80),
    ) {
        let stale_after = stale_after.map(seconds);
        let mut fan = Fan::with_stale_after(stale_after);
        // The first frame waits for the inputs.
        fan.step().unwrap();
        let mut model = Model {
            stale_after,
            known: [Known::default(); 2],
            begins: RunStart::InputsBack,
            run: Vec::new(),
        };
        let mut now = Duration::ZERO;
        for (before, number) in trace.into_iter().zip(1..) {
            let instant = PERIOD * number;
            let frame_at = instant + TICK * before.late_by;
            let mut told = None;
            // Nothing comes before the frame before this one, nor after this one.
            let since = |moment| (PERIOD * (number - 1) + TICK * moment).clamp(now, frame_at);
            let mut happens = Vec::new();
            for (which, samples) in before.samples.iter().enumerate() {
                let samples = samples.iter().flatten();
                happens.extend(samples.map(|&(moment, on)| (since(moment), Ok((which, on)))));
            }
            happens.extend(before.loss.map(|(moment, loss)| (since(moment), Err(loss))));
            // Of a sample and a loss at the same moment the sample is first.
            happens.sort_by_key(|(when, _)| *when);
            for (when, what) in happens {
                fan.clock.advance(when - now);
                now = when;
                match what {
                    Ok((which, on)) => {
                        fan.take(INPUTS[which], on);
                        model.known[which].last = Some((now, on));
                        model.known[which].samples += 1;
                    }
                    Err(Loss::Step) => {
                        fan.lose_an_hour();
                        model.known.iter_mut().for_each(|known| known.lost_at = Some(now));
                        told = Some(RunStart::ClockStep);
                    }
                    Err(Loss::Lapse(which)) => {
                        fan.losses.lapsed([point(INPUTS[which])]);
                        model.known[which].lost_at = Some(now);
                        told = Some(RunStart::InputGap);
                    }
                }
            }
            fan.clock.advance(frame_at - now);
            now = frame_at;
            let frame = fan.step().unwrap();
            let Some((place, answer)) = model.frame(instant, now, told) else {
                prop_assert!(
                    matches!(
                        frame.answer,
                        Answer::NotEvaluated(NotEvaluated::InputHeld(_) | NotEvaluated::NotRunning(_))
                    ),
                    "{frame:?}"
                );
                continue;
            };
            prop_assert_eq!((began(&frame), &frame.answer), (place, &answer), "{:?}", frame);
        }
    }
}
