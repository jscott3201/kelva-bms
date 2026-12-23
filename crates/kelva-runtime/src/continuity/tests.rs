//! The times that the engine's cadence is given, and what its tracker says of them. That the tracker is
//! right is tested in the engine's repository.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use proptest::prelude::*;

use super::*;

const ON_TIME: Duration = Duration::ZERO;

/// The frames are due each 5 s, so that 1.25 s is on time.
fn grid() -> Grid {
    Grid::new(Period::for_fault_rule(5.0).unwrap()).unwrap()
}

const fn ms(count: u64) -> Duration {
    Duration::from_millis(count)
}

/// A tracker with the engine that it belongs to, of which only the time of its last frame counts.
struct Tracked {
    continuity: Continuity,
    last_frame_time: Option<f64>,
    /// What the gate let through for the next frame.
    readings: Vec<Option<u64>>,
}

impl Tracked {
    fn new() -> Self {
        Self {
            continuity: Continuity::new(grid(), []),
            last_frame_time: None,
            readings: Vec::new(),
        }
    }

    /// One that also tracks two inputs, each of which may be silent for 12 s.
    fn with_inputs() -> Self {
        let period = grid().period();
        let gap = longest_silence(Duration::from_secs(12), period).unwrap();
        Self {
            continuity: Continuity::new(grid(), [gap; 2]),
            readings: vec![None; 2],
            ..Self::new()
        }
    }

    /// Runs the frames of these instants, all on time. In each of them the first input has a new reading, and the other
    /// keeps the one that it has.
    fn ran_on_one_input(&mut self, instants: impl IntoIterator<Item = u64>) {
        for instant in instants {
            self.readings[0] = Some(instant + 100);
            self.readings[1].get_or_insert(1);
            assert_eq!(self.frame(instant, ON_TIME), None, "{instant}");
        }
    }

    /// One that has run the frames of these instants, all on time.
    fn ran(instants: impl IntoIterator<Item = u64>) -> Self {
        let mut tracked = Self::new();
        for instant in instants {
            assert_eq!(tracked.frame(instant, ON_TIME), None);
        }
        tracked
    }

    fn judge(&mut self, instant: u64, late_by: Duration) -> Judged {
        let placed = grid().place(instant, late_by).unwrap();
        self.continuity
            .judge(&placed, self.last_frame_time, &self.readings)
    }

    /// Runs a frame that the engine accepts. Gives what was lost before it.
    fn frame(&mut self, instant: u64, late_by: Duration) -> Option<RunStart> {
        let judged = self.judge(instant, late_by);
        let lost = judged.lost;
        assert_eq!(judged.continuous, lost.is_none());
        self.last_frame_time = Some(grid().place(instant, late_by).unwrap().seconds);
        self.continuity.accept();
        lost
    }
}

#[test]
fn every_period_of_a_fault_rule_has_a_grid_that_lasts_a_century() {
    let years = |count: u64| count * 365 * 24 * 3600;
    for &seconds in Period::FOR_FAULT_RULES {
        let grid = Grid::new(Period::of_seconds(seconds)).unwrap();
        assert_eq!(grid.period().seconds(), seconds);
        let far = years(100) / seconds;
        for index in [0, 1, 2, 720, far] {
            let placed = grid.place(index, ON_TIME).unwrap();
            assert_eq!(placed.seconds, (index * seconds) as f64);
            assert_eq!(placed.engine_time, Duration::from_secs(index * seconds));
            assert!(placed.is_on_time());
        }
        let too_far = years(101) / seconds;
        let nowhere = Err(CadenceError::PastHorizon);
        assert_eq!(grid.place(too_far, ON_TIME), nowhere);
        assert_eq!(grid.place(0, Duration::from_secs(years(101))), nowhere);
        // Past the end of the types there is an answer too, and no panic.
        assert_eq!(grid.place(u64::MAX, Duration::MAX), nowhere);
        assert_eq!(grid.last_due(Duration::MAX), u64::MAX / seconds);
    }
}

#[test]
fn a_frame_has_the_time_of_its_instant_up_to_a_quarter_of_the_period_late_and_then_its_own() {
    let a_nanosecond = Duration::from_nanos(1);
    for (late_by, seconds, passed) in [
        (ON_TIME, 15.0, 0),
        (ms(1250), 15.0, 0),
        (ms(1250) + a_nanosecond, 16.250_000_001, 1),
        (ms(2500), 17.5, 1),
        // From here on the next instant is the nearest one, and the frame is not given its time.
        (ms(3750), 18.75, 1),
        (ms(4900), 19.9, 1),
        (ms(5000), 20.0, 1),
        (ms(6250), 21.25, 1),
        (ms(6500), 21.5, 2),
        (ms(16_000), 31.0, 3),
    ] {
        let placed = grid().place(3, late_by).unwrap();
        assert_eq!((placed.seconds, placed.passed), (seconds, passed));
        assert_eq!(placed.is_on_time(), late_by <= ms(1250), "{late_by:?}");
    }
}

#[test]
fn the_instant_that_is_due_is_the_last_one_that_has_come() {
    for (since_first, due) in [(0, 0), (4999, 0), (5000, 1), (9999, 1), (10_000, 2)] {
        assert_eq!(grid().last_due(ms(since_first)), due);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// The two forms of a frame's time are one time, and it is the one that the node worked out by itself
    /// before it had the engine's cadence.
    #[test]
    fn the_time_in_the_record_has_the_same_bits_as_the_time_that_the_program_is_told(
        seconds in prop::sample::select(Period::FOR_FAULT_RULES),
        index in 0..10_000_000_u64,
        late_by_us in 0..1_000_000_000_u64,
    ) {
        let grid = Grid::new(Period::of_seconds(seconds)).unwrap();
        let late_by = Duration::from_micros(late_by_us);
        let placed = grid.place(index, late_by).unwrap();
        prop_assert_eq!(placed.seconds.to_bits(), placed.engine_time.as_secs_f64().to_bits());

        let instant = Duration::from_secs(seconds * index);
        let is_on_time = late_by <= ms(seconds * 250);
        let expected = if is_on_time { instant } else { instant + late_by };
        prop_assert_eq!((placed.engine_time, placed.is_on_time()), (expected, is_on_time));
    }
}

#[test]
fn after_a_late_frame_that_it_was_told_of_the_tracker_finds_nothing_lost() {
    for late_by in [1300, 2500, 3750, 4900, 5000].map(ms) {
        let mut tracked = Tracked::ran(0..2);
        assert_eq!(tracked.frame(2, late_by), Some(RunStart::FrameLate));
        assert_eq!(tracked.frame(3, ON_TIME), None, "{late_by:?}");

        // Had the host kept quiet about it, the engine would have a frame that the tracker knows nothing of.
        let mut tracked = Tracked::ran(0..2);
        tracked.judge(2, late_by);
        tracked.last_frame_time = Some(grid().place(2, late_by).unwrap().seconds);
        let lost = tracked.frame(3, ON_TIME);
        assert_eq!(lost, Some(RunStart::NotContinuous), "{late_by:?}");
    }
}

#[test]
fn a_late_frame_is_the_cause_only_when_no_instant_before_it_is_empty() {
    for late_by in [1300, 4900, 5000, 16_000].map(ms) {
        let late = Some(RunStart::FrameLate);
        assert_eq!(Tracked::new().frame(0, late_by), late);
        assert_eq!(Tracked::ran(0..2).frame(2, late_by), late);
        let missed = Some(RunStart::FrameMissed);
        assert_eq!(Tracked::new().frame(1, late_by), missed);
        assert_eq!(Tracked::ran(0..2).frame(3, late_by), missed);
    }
    // One late frame after another. Whichever window the first ran in, none is without a frame.
    for first in [1300, 4900].map(ms) {
        let mut tracked = Tracked::ran(0..2);
        tracked.frame(2, first);
        assert_eq!(tracked.frame(3, ms(2500)), Some(RunStart::FrameLate));
    }
}

#[test]
fn an_instant_whose_frame_was_refused_is_empty() {
    let mut tracked = Tracked::ran(0..2);
    assert!(tracked.judge(2, ON_TIME).continuous);
    // The engine refused it, and is as it was.
    let lost = tracked.frame(3, ON_TIME);
    assert_eq!(lost, Some(RunStart::FrameMissed));
    assert_eq!(tracked.frame(4, ON_TIME), None);
}

#[test]
fn a_reported_loss_breaks_every_frame_until_one_is_accepted() {
    for cause in Break::ALL {
        let mut tracked = Tracked::ran(0..2);
        tracked.continuity.report(cause, None);
        let lost = match cause {
            Break::ClockStep => RunStart::ClockStep,
            Break::LapsedSubscription => RunStart::InputGap,
            _ => RunStart::NotContinuous,
        };
        assert_eq!(tracked.judge(2, ON_TIME).lost, Some(lost));
        assert_eq!(tracked.frame(2, ON_TIME), Some(lost));
        assert_eq!(tracked.frame(3, ON_TIME), None);
    }
}

#[test]
fn a_frame_that_the_tracker_refuses_to_judge_is_not_continuous() {
    // The engine has run past it.
    let mut tracked = Tracked::ran(0..4);
    let judged = tracked.judge(1, ON_TIME);
    assert!(!judged.continuous && tracked.continuity.frames.token.is_none());
    assert_eq!(judged.lost, Some(RunStart::NotContinuous));
}

#[test]
fn an_input_is_tracked_only_when_it_may_be_silent_for_longer_than_a_period() {
    let a_nanosecond = Duration::from_nanos(1);
    for &seconds in Period::FOR_FAULT_RULES {
        let period = Period::of_seconds(seconds);
        let seconds = Duration::from_secs(seconds);
        for (age_limit, is_tracked) in [
            (Duration::ZERO, false),
            (seconds, false),
            (seconds + a_nanosecond, true),
            (Duration::MAX, true),
        ] {
            let gap = longest_silence(age_limit, period).unwrap();
            assert_eq!(gap.is_some(), is_tracked, "{period:?}, {age_limit:?}");
        }
    }
}

/// The reading of each frame counts from that frame on. So 10 s are within the 12 s and 15 s are not.
#[test]
fn a_frame_after_a_silence_of_one_input_is_not_continuous_however_often_the_other_is_read() {
    for (new_reading_at, lost) in [(2, None), (3, Some(RunStart::InputGap))] {
        let mut tracked = Tracked::with_inputs();
        tracked.ran_on_one_input(0..new_reading_at);
        tracked.readings = vec![Some(100 + new_reading_at), Some(2)];
        assert_eq!(tracked.frame(new_reading_at, ON_TIME), lost);
        // It was told once.
        assert_eq!(tracked.frame(new_reading_at + 1, ON_TIME), None);
    }
}

/// The gate can still let it through: it came up to a quarter of the period after the instant of its first frame.
#[test]
fn a_reading_that_was_there_already_does_not_end_the_silence_of_its_input() {
    let mut tracked = Tracked::with_inputs();
    tracked.ran_on_one_input(0..3);
    tracked.readings[0] = Some(200);
    assert_eq!(tracked.frame(3, ON_TIME), Some(RunStart::InputGap));
}

#[test]
fn an_input_that_the_gate_held_leaves_its_silence_to_the_next_frame_that_has_a_reading() {
    let mut tracked = Tracked::with_inputs();
    tracked.ran_on_one_input(0..1);
    for (instant, reading, lost) in [
        (1, None, None),
        (2, None, None),
        (3, Some(2), Some(RunStart::InputGap)),
    ] {
        tracked.readings = vec![Some(instant + 100), reading];
        let judged = tracked.judge(instant, ON_TIME);
        // No frame has run since the first, so the instants of these are empty too.
        let is_first = instant == 1;
        assert_eq!(judged.continuous, is_first && lost.is_none());
        assert_eq!(judged.reported, None);
        let silent = &tracked.continuity.inputs[1].as_ref().unwrap().tracker;
        let sighting = silent.continuity.last_sighting();
        assert_eq!(sighting, Some(if reading.is_some() { 15.0 } else { 0.0 }));
    }
}

/// Nobody looked for a reading then.
#[test]
fn where_frames_were_missed_or_late_that_is_the_cause_and_not_the_silence_of_an_input() {
    for (instant, late_by, lost) in [
        (6, ON_TIME, RunStart::FrameMissed),
        (6, ms(2000), RunStart::FrameMissed),
        (2, ms(4000), RunStart::FrameLate),
    ] {
        let mut tracked = Tracked::with_inputs();
        tracked.ran_on_one_input(0..2);
        tracked.readings = vec![Some(200), Some(2)];
        assert_eq!(tracked.frame(instant, late_by), Some(lost));
    }
}

#[test]
fn a_lapse_leaves_what_is_known_of_the_other_inputs_and_a_step_leaves_nothing() {
    let sightings = |tracked: &Tracked| {
        let inputs = tracked.continuity.inputs.iter();
        inputs
            .map(|it| it.as_ref().unwrap().tracker.continuity.last_sighting())
            .collect::<Vec<_>>()
    };
    let mut tracked = Tracked::with_inputs();
    tracked.ran_on_one_input(0..2);
    assert_eq!(sightings(&tracked), [Some(5.0), Some(0.0)]);
    let report = |tracked: &mut Tracked, cause, input| tracked.continuity.report(cause, input);
    report(&mut tracked, Break::LapsedSubscription, Some(0));
    assert_eq!(sightings(&tracked), [None, Some(0.0)]);
    report(&mut tracked, Break::ClockStep, None);
    assert_eq!(sightings(&tracked), [None, None]);
}

/// A reported loss says why, whatever else the trackers find.
#[test]
fn what_was_reported_is_the_cause_before_what_the_times_show() {
    for (cause, input, lost) in [
        (Break::ClockStep, None, RunStart::ClockStep),
        (Break::LapsedSubscription, Some(0), RunStart::InputGap),
    ] {
        for instant in [3, 6] {
            let mut tracked = Tracked::with_inputs();
            tracked.ran_on_one_input(0..3);
            tracked.continuity.report(cause, input);
            tracked.readings = vec![Some(200), Some(2)];
            let judged = tracked.judge(instant, ON_TIME);
            assert_eq!((judged.lost, judged.reported), (Some(lost), Some(lost)));
        }
    }
}
