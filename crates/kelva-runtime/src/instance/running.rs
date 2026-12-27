//! The program of an instance: the run that it is in, its engine, and why the next run begins.

use kelva_points::sample::Arrival;

use crate::boundary::drop_inside;
use crate::continuity::{Continuity, Judged, Placed};
use crate::frame::{Run, RunStart};
use crate::rule::Made;

/// One run of the program.
pub(super) struct Running {
    pub(super) run: Run,
    /// The instant of the grid that is frame 0 of the run. It does not move while the run lasts.
    pub(super) first: u64,
    /// The instant of the program's time that is frame 0. It is 0 unless the run goes on from a stored state.
    pub(super) from: u64,
    pub(super) continuity: Continuity,
    /// Whether its last frame was late. Then it was its only one, and the next frame begins another run.
    pub(super) is_late: bool,
    /// Without one there is no state to go on from, and the next frame that runs begins another run.
    pub(super) engine: Option<Made>,
    /// Why the next run begins, while there is no engine.
    pub(super) begins: RunStart,
    /// The engine for the next run, when there is one already: the loader's, or that of a run whose first frame did not
    /// run. It has run no frame.
    pub(super) next: Option<Made>,
}

impl Running {
    /// Judges the frame that lies there. `readings` is what the gate let through.
    pub(super) fn judge(&mut self, placed: &Placed, readings: &[Option<Arrival>]) -> Judged {
        // No run goes on from a late frame. It can have run past this one's instant, and an engine takes no time before its
        // last.
        let goes_on = self.engine.as_ref().filter(|_| !self.is_late);
        let last = goes_on.and_then(|made| made.engine.last_frame_time());
        self.continuity.judge(placed, last, readings)
    }

    /// Drops the engine when the frame that was `judged` may not go on from it, and so has to begin another run. `skipped`
    /// is how many frames were missed since the last.
    pub(super) fn end_after(&mut self, judged: &Judged, skipped: u64) {
        // The host's own fresh start, because the tracker finds nothing lost after a late frame.
        if self.is_late && self.engine.is_some() {
            self.lose(if skipped == 0 {
                RunStart::FrameLate
            } else {
                RunStart::FrameMissed
            });
        }
        // Without an engine nothing goes on, so frames without one and a silence are no loss. A report still is.
        let lost = if self.engine.is_some() {
            judged.lost
        } else {
            judged.reported
        };
        if let Some(lost) = lost {
            self.lose(lost);
        }
    }

    /// Drops the engine, and the state in it. The next run begins because of `cause`, or because of what ended the run
    /// before that is [given first](RunStart::or_before). An engine that has run no frame has no state yet, and is for
    /// that run.
    pub(super) fn lose(&mut self, cause: RunStart) {
        let is_fresh = |made: &Made| made.engine.last_frame_time().is_none();
        self.begins = match self.engine.take() {
            Some(made) => {
                if is_fresh(&made) {
                    self.next = Some(made);
                }
                cause
            }
            None => self.begins.or_before(cause),
        };
    }

    /// Drops every engine, each in a boundary of its own. The next run begins because of `cause`.
    pub(super) fn drop_engines(&mut self, cause: RunStart) {
        self.begins = cause;
        let _ = drop_inside(self.engine.take());
        let _ = drop_inside(self.next.take());
    }
}
