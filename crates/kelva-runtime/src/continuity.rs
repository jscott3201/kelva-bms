//! Whether a frame follows the one before it, with nothing lost between them.
//!
//! A program that measures how long something lasts takes the time between two frames as one step. When
//! a frame was missed, nobody knows what happened in that step, and a delay would count it all the same.
//! So each run of a program has trackers beside it that judge each frame before it runs, and the
//! [instance](crate::instance) does not go on from a frame that is not continuous. A frame is continuous when
//! every one of them says so:
//!
//! - One tracks the frames, and finds the instants that have none.
//! - One more tracks each input that may stay silent for longer than a period, by the shorter of the stale-after of its
//!   point and the `max_age` of its [binding](crate::binding::InputBinding). That time is the longest gap from one
//!   reading to the next. Every other input needs none, because each frame asks for a reading that is younger than a
//!   period. So nothing has to be known of how a driver collects a point.
//!
//! The trackers are the engine's own, from its crate `oce-cadence`, and nothing else in the node answers
//! that question. This module holds what a host owes them:
//!
//! - It gives the engine's times. They are seconds since the run began, and the node reads a boot clock. In a run that goes
//!   on from a stored state they count from where that state was: its first frame comes a period after the last one before
//!   the stop, however long the node was away. The engine has a last frame then that no tracker of this process was told
//!   of. So they say of that first frame that it is not continuous, and go on from there.
//!   A frame has the time of its instant only when the engine finds it nearest to the very instant that
//!   the node ran it for: a frame that is due at 10 s and runs at 14 s is near the instant at 15 s, and
//!   is no observation of it.
//! - A reading counts at the time at which it arrived, once it has passed the gate for a frame. So the tracker measures
//!   the silence itself, and not how far apart the frames were that found its ends. The reading that the first frame of
//!   a run is on usually came before the run began, and its time is then below zero: a silence that began before the run
//!   did counts whole. Nothing is taken over from the trackers of the run before.
//! - One that arrived after the time that its frame is told counts at that time, because the engine would take a later one
//!   for a step of the clock. So a silence can seem shorter or longer than it was by what a frame ran after its instant:
//!   at most a quarter of a period. A frame can be held up until after the next instant. Then such a reading counts at the
//!   last instant that has come, and not at the time that the frame is told: the next frame can be told that instant, and
//!   would be from before the reading. No silence is measured by that, because no run goes on from such a frame.
//! - A reading that no frame is on is told to no tracker. An input that is read more often than its rule runs has such
//!   readings, so two that count can lie further apart than any silence lasted: up to a period and the time between two
//!   reads together. When the input may not be silent for that long, the rule can start fresh for nothing although every
//!   read was answered, and after a missed read also when it may be silent for longer. No answer is wrong for it, and
//!   AIO-1145 ends it.
//! - The time of the last accepted frame comes from the engine at each frame. The node keeps no copy.
//! - Every frame that the engine accepted, and whose answer the node took, is told to every tracker, a late
//!   one too. One that was refused is not, so its instant stays empty.
//! - What the times do not show is reported as a [`Break`]. Whoever finds such a loss [tells of it](crate::losses).
//! - The clock that all of these times come from never goes back. A tracker that is told a time from before an earlier one
//!   says that time went back, and that is told apart from what was lost.
//! - A tracker belongs to one engine. A fresh engine gets new ones, and none is copied or saved.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md`, "Late and missed frames".

use std::fmt;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_points::sample::Arrival;
pub(crate) use oce_cadence::Break;
use oce_cadence::{
    Cadence, CadenceError, ContinuityError, EngineMarks, FrameContinuity, MaxGap, Reason, Schedule,
    Slot, Token, Verdict, seconds_from_nanos,
};

use crate::frame::RunStart;
use crate::period::Period;

/// How long a run can last, in seconds: about 100 years. No time depends on it.
const HORIZON: f64 = 100.0 * 366.0 * 86_400.0;

/// The instants at which the frames of a run are due: instant `k` is `k` periods after its first.
///
/// The node finds on its own clock which instant has come, and the engine's cadence says which one a
/// reading belongs to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    period: Period,
    cadence: Cadence,
}

impl Grid {
    /// The grid of this period.
    ///
    /// # Errors
    ///
    /// When the engine can build no cadence of it. No period that a fault rule may run at is one of those.
    pub(crate) fn new(period: Period) -> Result<Self, CadenceError> {
        let cadence = Cadence::new(0.0, period.seconds() as f64, HORIZON)?;
        Ok(Self { period, cadence })
    }

    pub(crate) const fn period(self) -> Period {
        self.period
    }

    /// How long after the first instant `index` is. It is one multiplication, so that no error adds up
    /// from frame to frame. Past what the type can hold it is the longest time that it can.
    pub(crate) const fn instant(self, index: u64) -> Duration {
        Duration::from_secs(self.period.seconds().saturating_mul(index))
    }

    /// The last instant that had come at `since_first`. A frame never runs before its instant, so this
    /// is the one that is due, also when the next one is nearer.
    pub(crate) const fn last_due(self, since_first: Duration) -> u64 {
        since_first.as_secs() / self.period.seconds()
    }

    /// The time of a frame that ran `late_by` after instant `index`, by the node's clock.
    pub(crate) const fn reading(self, index: u64, late_by: Duration) -> Duration {
        self.instant(index).saturating_add(late_by)
    }

    /// The number of the instant that comes after a frame that was told this time. `None` when that is the time of no
    /// instant, or the next one is past the end of the grid.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "an instance asks this with the next part of AIO-685"
        )
    )]
    pub(crate) fn after(self, engine_time: Duration) -> Option<u64> {
        let next = self.last_due(engine_time).checked_add(1)?;
        let is_an_instant = self.instant(next - 1) == engine_time;
        (is_an_instant && self.place(next, Duration::ZERO).is_ok()).then_some(next)
    }

    /// Where a frame lies that ran `late_by` after instant `index`, for which it ran.
    ///
    /// # Errors
    ///
    /// When the cadence has no place for the time. The first instant is wrong then, or the clock is.
    pub(crate) fn place(self, index: u64, late_by: Duration) -> Result<Placed, CadenceError> {
        let reading = self.reading(index, late_by);
        let nanos = i128::try_from(reading.as_nanos()).unwrap_or(i128::MAX);
        let seconds = seconds_from_nanos(nanos);
        let ended = match self.cadence.locate(seconds)? {
            Slot::OnTime {
                index: nearest,
                instant,
                ..
            } if nearest == index => {
                return Ok(Placed {
                    seconds: instant,
                    engine_time: self.instant(index),
                    passed: 0,
                    readings_until: instant,
                });
            }
            Slot::OnTime { index, .. } => index,
            Slot::Between { after, .. } => after + 1,
        };
        let has_come = self.last_due(reading);
        Ok(Placed {
            seconds,
            engine_time: reading,
            // The time is never before the instant, so at least the window of `index` has ended.
            passed: ended.saturating_sub(index),
            readings_until: if has_come > index {
                self.instant(has_come).as_secs_f64()
            } else {
                seconds
            },
        })
    }
}

/// Where a frame lies in its run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    /// The time that the program is told, in seconds since the first instant of the run: that of the
    /// frame's instant when it is on time, and its own when it is late.
    pub(crate) seconds: f64,
    /// The same time for the record of the frame. In seconds it has the same bits as `seconds`.
    pub(crate) engine_time: Duration,
    /// How many instants the frame ran past, with its own: those whose window had ended when it ran.
    passed: u64,
    /// The latest time at which a reading of the frame counts. No frame after it is told an earlier one.
    readings_until: f64,
}

impl Placed {
    /// Whether the frame counts as the observation of its instant. The engine allows it a quarter of the
    /// period.
    pub(crate) const fn is_on_time(&self) -> bool {
        self.passed == 0
    }
}

/// The longest silence of an input that a frame may follow, when a reading of it counts for `age_limit`. `None` for one
/// that every frame needs a new reading of.
///
/// # Errors
///
/// When the engine cannot track such a silence. There is no age limit above zero for which that is so.
pub(crate) fn longest_silence(
    age_limit: Duration,
    period: Period,
) -> Result<Option<MaxGap>, CadenceError> {
    if age_limit <= Duration::from_secs(period.seconds()) {
        return Ok(None);
    }
    MaxGap::reported(0.0, age_limit.as_secs_f64()).map(Some)
}

/// The continuity of the frames of one engine: what every tracker together says.
#[derive(Debug)]
pub(crate) struct Continuity {
    /// When the first frame of the run was due.
    origin: MonotonicTime,
    /// The time that the program is told there. The times that the trackers are told are the program's.
    from: Duration,
    frames: Tracker,
    /// In the order of the rule's inputs. `None` for one that needs no tracker.
    inputs: Vec<Option<InputTracker>>,
}

/// One of the engine's trackers.
#[derive(Debug)]
struct Tracker {
    continuity: FrameContinuity,
    /// What it takes when the frame that it judged last was accepted. It gives none when it refuses to judge.
    token: Option<Token>,
}

/// The tracker of an input that may be silent for longer than a period.
#[derive(Debug)]
struct InputTracker {
    tracker: Tracker,
    /// The sequence number of the reading that it was told of last.
    reading: Option<u64>,
}

/// What the trackers say of a frame before it runs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Judged {
    /// Whether nothing was lost since the frame before this one. A first frame has none before it, so it
    /// only has to be on time.
    pub(crate) continuous: bool,
    /// What was lost, in the word for a run that begins because of it. `None` when it is continuous, and
    /// never otherwise.
    pub(crate) lost: Option<RunStart>,
    /// The same for what was reported alone.
    pub(crate) reported: Option<RunStart>,
    /// Whether time went back. The engine has one word for a step of the clock that was reported and one that it found, so
    /// this is there for both, until a frame is accepted. Who hears the reports knows which it is.
    pub(crate) went_back: Option<WentBack>,
}

/// How a tracker found that time went back. Its text is for the log and for a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WentBack {
    /// A reading or a frame has a time from before the last reading.
    Reading,
    /// The frame has a time from before the last one that the engine ran. No report explains that.
    Frame,
}

impl fmt::Display for WentBack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The engine has no words for it.
            Self::Reading => f.write_str("a time is from before the last reading"),
            Self::Frame => ContinuityError::Regression.fmt(f),
        }
    }
}

impl Continuity {
    /// The trackers for an engine that no tracker belongs to yet, whose frames are due on `grid`, the next of them at
    /// `origin` on the boot clock and at `from` for the program. That is zero for an engine that has run no frame. `gaps`
    /// has the [longest silence](longest_silence) of each input, in the order of the rule.
    pub(crate) fn new(
        grid: Grid,
        origin: MonotonicTime,
        from: Duration,
        gaps: impl IntoIterator<Item = Option<MaxGap>>,
    ) -> Self {
        let input = |gap: MaxGap| InputTracker {
            tracker: Tracker::new(gap),
            reading: None,
        };
        Self {
            origin,
            from,
            frames: Tracker::new(grid.cadence),
            inputs: gaps.into_iter().map(|gap| gap.map(input)).collect(),
        }
    }

    /// Tells of a loss that the times of the frames do not show. It concerns the input at this place of the rule, or
    /// every one of them when there is none. No frame is continuous from now on, until one is accepted.
    pub(crate) fn report(&mut self, cause: Break, input: Option<usize>) {
        self.frames.continuity.report(cause);
        for (at, tracked) in self.inputs.iter_mut().enumerate() {
            // The readings of another input are as good as before.
            if let Some(tracked) = tracked
                && input.is_none_or(|input| input == at)
            {
                tracked.tracker.continuity.report(cause);
            }
        }
    }

    /// Judges a frame that is about to run. `last_frame_time` is what the engine says of its last frame, and
    /// `None` without an engine. Nothing else may use the engine until the frame has run.
    ///
    /// `readings` says of the reading of each input how it came, and has `None` for one that did not pass the gate. Such a
    /// frame does not run, and that input is for the gate to tell of and not for its tracker.
    pub(crate) fn judge(
        &mut self,
        placed: &Placed,
        last_frame_time: Option<f64>,
        readings: &[Option<Arrival>],
    ) -> Judged {
        let marks = EngineMarks::new(last_frame_time);
        let mut inputs_go_on = true;
        let mut one_was_silent = false;
        let mut a_reading_was_later = false;
        // Each is asked, because each has to have a token of this frame.
        for (input, reading) in self.inputs.iter_mut().zip(readings) {
            if let (Some(input), Some(reading)) = (input, reading) {
                let arrived = seconds_after(self.from, self.origin, reading.received);
                let arrived = arrived.min(placed.readings_until);
                let verdict = input.judge(placed.seconds, marks, reading.stamp.sequence, arrived);
                inputs_go_on &= verdict.is_some_and(|verdict| verdict.continuous);
                // Its reading is that old, or a new one ended a silence of that length.
                one_was_silent |= verdict.is_some_and(|verdict| {
                    verdict.reason == Reason::Missed
                        || verdict.breaks.contains(Break::LapsedSubscription)
                });
                a_reading_was_later |=
                    verdict.is_some_and(|verdict| verdict.breaks.contains(Break::ClockStep));
            }
        }
        let verdict = self.frames.judge(placed.seconds, marks);
        let went_back = match verdict {
            Err(ContinuityError::Regression) => Some(WentBack::Frame),
            _ => a_reading_was_later.then_some(WentBack::Reading),
        };
        let Ok(verdict) = verdict else {
            return Judged {
                continuous: false,
                lost: Some(RunStart::NotContinuous),
                reported: None,
                went_back,
            };
        };
        let word = |cause, word| verdict.breaks.contains(cause).then_some(word);
        let reported = first_of([
            word(Break::ClockStep, RunStart::ClockStep),
            word(Break::LapsedSubscription, RunStart::InputGap),
        ]);
        let by_the_frames = match verdict.reason {
            Reason::Continuous | Reason::Pending => None,
            // A late frame leaves the windows that it ran past empty itself.
            Reason::Missed if verdict.missed > placed.passed => Some(RunStart::FrameMissed),
            Reason::Missed | Reason::Unplaced => Some(RunStart::FrameLate),
        };
        // Where a frame was missed or came late, that is the cause and not the silence: a reading that came for a frame
        // that was missed was seen by none, so nobody knows whether the input was silent.
        let by_time = by_the_frames.or(one_was_silent.then_some(RunStart::InputGap));
        let continuous = verdict.continuous && inputs_go_on;
        let without_a_word = (!continuous).then_some(RunStart::NotContinuous);
        Judged {
            continuous,
            lost: first_of([reported, by_time]).or(without_a_word),
            reported,
            went_back,
        }
    }

    /// Tells each input's tracker of a reading at this time of the run.
    #[cfg(test)]
    pub(crate) fn has_seen(&mut self, seconds: f64) {
        for input in self.inputs.iter_mut().flatten() {
            input.tracker.continuity.sighted(seconds).unwrap();
        }
    }

    /// The engine accepted the frame that was judged last, at the time that it was judged for. Call it for every
    /// such frame, a late one too, and for no other.
    pub(crate) fn accept(&mut self) {
        self.frames.accept();
        for input in self.inputs.iter_mut().flatten() {
            input.tracker.accept();
        }
    }
}

/// The cause that is [given first](RunStart::or_before), if there is any.
fn first_of(causes: [Option<RunStart>; 2]) -> Option<RunStart> {
    causes.into_iter().flatten().reduce(RunStart::or_before)
}

impl Tracker {
    fn new(schedule: impl Into<Schedule>) -> Self {
        Self {
            continuity: FrameContinuity::new(schedule.into()),
            token: None,
        }
    }

    /// An error when it refuses to judge. Nobody knows then, so the frame is not continuous.
    fn judge(&mut self, seconds: f64, marks: EngineMarks) -> Result<Verdict, ContinuityError> {
        let verdict = self.continuity.verdict(seconds, marks);
        self.token = verdict.ok().map(|verdict| verdict.token);
        verdict
    }

    fn accept(&mut self) {
        if let Some(token) = self.token.take() {
            // It is refused only when it is not that of the last verdict. The next frame is then not
            // continuous.
            let _ = self.continuity.accept(token);
        }
    }
}

impl InputTracker {
    /// What the tracker says of a frame that has the reading with this number, which counts at that time of the run.
    fn judge(
        &mut self,
        seconds: f64,
        marks: EngineMarks,
        reading: u64,
        counts_at: f64,
    ) -> Option<Verdict> {
        if self.reading.replace(reading) != Some(reading) {
            // Its answer says nothing of the input. It refuses only a time that is no number, and none from a clock is
            // that. A time below zero is as good as any other, and the gap that a reading ends is in the verdict.
            let _ = self.tracker.continuity.sighted(counts_at);
        }
        self.tracker.judge(seconds, marks).ok()
    }
}

/// What the program's time is at `time`, in seconds, when it is `from` at `origin`. Below zero when `time` is that much
/// earlier.
fn seconds_after(from: Duration, origin: MonotonicTime, time: MonotonicTime) -> f64 {
    let nanos = |time: Duration| i128::try_from(time.as_nanos()).unwrap_or(i128::MAX);
    // The sum is exact, and none of the three is near the end of the type. Only the seconds are rounded.
    let since = nanos(time.since_origin()) - nanos(origin.since_origin());
    seconds_from_nanos(nanos(from) + since)
}

#[cfg(test)]
mod tests;
