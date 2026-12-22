//! Whether a frame follows the one before it, with nothing lost between them.
//!
//! A program that measures how long something lasts takes the time between two frames as one step. When
//! a frame was missed, nobody knows what happened in that step, and a delay would count it all the same.
//! So each run of a program has a tracker beside it that judges each frame before it runs, and the
//! [instance](crate::instance) does not go on from a frame that is not continuous.
//!
//! The tracker is the engine's own, from its crate `oce-cadence`, and nothing else in the node answers
//! that question. This module holds what a host owes it:
//!
//! - It gives the engine's times. They are seconds since the run began, and the node reads a boot clock.
//!   A frame has the time of its instant only when the engine finds it nearest to the very instant that
//!   the node ran it for: a frame that is due at 10 s and runs at 14 s is near the instant at 15 s, and
//!   is no observation of it.
//! - The time of the last accepted frame comes from the engine at each frame. The node keeps no copy.
//! - Every frame that the engine accepted, and whose answer the node took, is told to the tracker, a late
//!   one too. One that was refused is not, so its instant stays empty.
//! - What the times do not show is [reported](crate::instance::Instance::report) as a [`Break`].
//! - A tracker belongs to one engine. A fresh engine gets a new one, and none is copied or saved.
//!
//! The design is the runtime host note, `docs/design/runtime-host.md`, "Late and missed frames".

use std::time::Duration;

pub use oce_cadence::Break;
use oce_cadence::{
    Cadence, CadenceError, EngineMarks, FrameContinuity, Reason, Slot, Token, seconds_from_nanos,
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
                });
            }
            Slot::OnTime { index, .. } => index,
            Slot::Between { after, .. } => after + 1,
        };
        Ok(Placed {
            seconds,
            engine_time: reading,
            // The time is never before the instant, so at least the window of `index` has ended.
            passed: ended.saturating_sub(index),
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
}

impl Placed {
    /// Whether the frame counts as the observation of its instant. The engine allows it a quarter of the
    /// period.
    pub(crate) const fn is_on_time(&self) -> bool {
        self.passed == 0
    }
}

/// The continuity of the frames of one engine.
#[derive(Debug)]
pub(crate) struct Continuity(FrameContinuity);

/// What the tracker says of a frame before it runs.
#[derive(Debug)]
pub(crate) struct Judged {
    /// Whether nothing was lost since the frame before this one. A first frame has none before it, so it
    /// only has to be on time.
    pub(crate) continuous: bool,
    /// What was lost, in the word for a run that begins because of it. `None` when it is continuous.
    pub(crate) lost: Option<RunStart>,
    /// What the tracker takes when the frame was accepted. It gives none when it refuses to judge.
    token: Option<Token>,
}

impl Continuity {
    /// A tracker for an engine that has run no frame, whose frames are due on `grid`.
    pub(crate) fn new(grid: Grid) -> Self {
        Self(FrameContinuity::new(grid.cadence.into()))
    }

    /// Tells of a loss that the times of the frames do not show. No frame is continuous from now on, until
    /// one is accepted.
    pub(crate) fn report(&mut self, cause: Break) {
        self.0.report(cause);
    }

    /// Judges a frame that is about to run. `last_frame_time` is what the engine says of its last frame, and
    /// `None` without an engine. Nothing else may use the engine until the frame has run.
    pub(crate) fn judge(&mut self, placed: &Placed, last_frame_time: Option<f64>) -> Judged {
        let marks = EngineMarks::new(last_frame_time);
        let Ok(verdict) = self.0.verdict(placed.seconds, marks) else {
            return Judged {
                continuous: false,
                lost: Some(RunStart::NotContinuous),
                token: None,
            };
        };
        let lost = match verdict.reason {
            Reason::Continuous => None,
            Reason::Pending if verdict.breaks.contains(Break::ClockStep) => {
                Some(RunStart::ClockStep)
            }
            Reason::Pending => Some(RunStart::NotContinuous),
            // A late frame leaves the windows that it ran past empty itself.
            Reason::Missed if verdict.missed > placed.passed => Some(RunStart::FrameMissed),
            Reason::Missed | Reason::Unplaced => Some(RunStart::FrameLate),
        };
        Judged {
            continuous: verdict.continuous,
            lost,
            token: Some(verdict.token),
        }
    }

    /// The engine accepted the frame that was judged, at the time that it was judged for. Call it for every
    /// such frame, a late one too, and for no other.
    pub(crate) fn accept(&mut self, judged: Judged) {
        if let Some(token) = judged.token {
            // It is refused only when it is not that of the last verdict. The next frame is then not
            // continuous.
            let _ = self.0.accept(token);
        }
    }
}

#[cfg(test)]
mod tests;
