//! A run of overruns: from the first loss that is seen until the thread has caught up and waits again.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use serde::Serialize;
use tracing::warn;

use super::meter::ThreadMeter;

/// How long a run goes on before it is told of. A thread that never catches up has to be told of too.
const LONGEST_UNTOLD: Duration = Duration::from_secs(60);

/// Counts the overruns of one thread. It writes one line in the log for each run of them, and a second one for a run
/// that has gone on past [a minute](LONGEST_UNTOLD), and leaves the same in the meter of the thread for the journal.
#[derive(Debug)]
pub(super) struct Overruns {
    /// The name of the thread.
    thread: String,
    meter: ThreadMeter,
    run: Option<Run>,
    /// What the meter did not take, because somebody was just reading it.
    left: Option<Overran>,
}

#[derive(Debug)]
struct Run {
    /// When the first loss was seen.
    began: MonotonicTime,
    /// How many instants were lost, and so how many frames there are not, that nothing has told of yet.
    untold: u64,
    longest_delay: Duration,
    /// Whether it was told that it goes on.
    is_told: bool,
}

/// How far a run of overruns has come when it is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(test, derive(schemars::JsonSchema))]
pub enum Stage {
    /// The thread has caught up.
    Ended,
    /// It has not, for a minute. The end of the run is told of too.
    GoesOn,
    /// The thread was stopped before it had.
    Stopped,
}

impl Stage {
    const fn code(self) -> &'static str {
        match self {
            Self::Ended => "ended",
            Self::GoesOn => "goes_on",
            Self::Stopped => "stopped",
        }
    }
}

/// What a scan thread tells of its runs of overruns: of one, or of several [one after the other](Self::after).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overran {
    /// How far the newest of the runs has come.
    pub run: Stage,
    /// How many runs these are.
    pub runs: u64,
    /// How many frames were lost, without those that were told of before.
    pub frames: u64,
    /// The longest time that a frame has waited for the thread in all of the runs.
    pub longest_delay: Duration,
    /// When the first loss of the first run was seen.
    pub began: MonotonicTime,
}

impl Overran {
    /// These and those before them, of which nothing has told. When a run went on then, the first of these is its end.
    #[must_use]
    pub fn after(self, earlier: Self) -> Self {
        let is_the_same = earlier.run == Stage::GoesOn;
        Self {
            run: self.run,
            runs: earlier.runs.saturating_add(self.runs) - u64::from(is_the_same),
            frames: earlier.frames.saturating_add(self.frames),
            longest_delay: earlier.longest_delay.max(self.longest_delay),
            began: earlier.began,
        }
    }
}

impl Overruns {
    /// None yet, on the thread of this name.
    pub(super) const fn on(thread: String, meter: ThreadMeter) -> Self {
        Self {
            thread,
            meter,
            run: None,
            left: None,
        }
    }

    /// A frame begins at `now`, for which its instance has waited for the thread for as long as `delay`. `lost`
    /// is how many instants it has lost meanwhile.
    pub(super) fn frame(&mut self, now: MonotonicTime, delay: Duration, lost: u64) {
        self.leave(None);
        if lost > 0 {
            self.meter.count_overruns(lost);
            self.run.get_or_insert(Run {
                began: now,
                untold: 0,
                longest_delay: Duration::ZERO,
                is_told: false,
            });
        }
        let Some(run) = &mut self.run else {
            return;
        };
        run.untold = run.untold.saturating_add(lost);
        run.longest_delay = run.longest_delay.max(delay);
        let lasts = now.checked_duration_since(run.began).unwrap_or_default();
        if lasts >= LONGEST_UNTOLD && !run.is_told {
            run.is_told = true;
            let overran = run.tell(&self.thread, Stage::GoesOn);
            self.leave(Some(overran));
        }
    }

    /// The thread has caught up. Ends the run, if there is one.
    pub(super) fn end(&mut self) {
        let run = self.run.take();
        let overran = run.map(|mut run| run.tell(&self.thread, Stage::Ended));
        self.leave(overran);
    }

    /// The thread stops, and nothing holds it up any more when it waits.
    pub(super) fn stop(&mut self) {
        let run = self.run.take();
        let overran = run.map(|mut run| run.tell(&self.thread, Stage::Stopped));
        if let Some(all) = both(overran, self.left) {
            self.meter.leave_at_the_end(all);
        }
    }

    /// Leaves this in the meter, with what is left from before. It does not wait: what the meter does not take now is
    /// tried again with the next frame.
    fn leave(&mut self, overran: Option<Overran>) {
        self.left = both(overran, self.left);
        if self.left.is_some_and(|all| self.meter.leave(all)) {
            self.left = None;
        }
    }
}

/// What is there of the two, the first of which came after the other.
pub(super) fn both(newer: Option<Overran>, earlier: Option<Overran>) -> Option<Overran> {
    let all = newer.map(|newer| earlier.map_or(newer, |earlier| newer.after(earlier)));
    all.or(earlier)
}

impl Run {
    /// Writes the line, and gives the same for the journal. The frames in it are told of then.
    fn tell(&mut self, thread: &str, stage: Stage) -> Overran {
        let frames = std::mem::take(&mut self.untold);
        let longest_delay_s = self.longest_delay.as_secs_f64();
        let run = stage.code();
        warn!(
            thread,
            run, frames, longest_delay_s, "a scan thread fell behind"
        );
        Overran {
            run: stage,
            runs: 1,
            frames,
            longest_delay: self.longest_delay,
            began: self.began,
        }
    }
}
