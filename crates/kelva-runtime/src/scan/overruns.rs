//! A run of overruns: from the first loss that is seen until the thread has caught up and waits again.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use tracing::warn;

use super::meter::ThreadMeter;

/// How long a run goes on before the log has it. A thread that never catches up has to be told of too.
const LONGEST_UNTOLD: Duration = Duration::from_secs(60);

/// Counts the overruns of one thread, and writes one line in the log for each run of them.
#[derive(Debug)]
pub(super) struct Overruns {
    /// The name of the thread.
    thread: String,
    meter: ThreadMeter,
    run: Option<Run>,
}

#[derive(Debug)]
struct Run {
    /// When the first loss was seen.
    began: MonotonicTime,
    /// How many instants were lost, and so how many frames there are not.
    lost: u64,
    longest_delay: Duration,
    /// Whether the log has it.
    is_told: bool,
}

/// How far a run of overruns has come when the log tells of it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Stage {
    /// The thread has caught up.
    Ended,
    /// It has not, for as long as [`LONGEST_UNTOLD`]. No other line follows.
    GoesOn,
    /// The thread stops before it has.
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

impl Overruns {
    /// None yet, on the thread of this name.
    pub(super) const fn on(thread: String, meter: ThreadMeter) -> Self {
        Self {
            thread,
            meter,
            run: None,
        }
    }

    /// A frame begins at `now`, for which its instance has waited for the thread for as long as `delay`. `lost`
    /// is how many instants it has lost meanwhile.
    pub(super) fn frame(&mut self, now: MonotonicTime, delay: Duration, lost: u64) {
        if lost > 0 {
            self.meter.count_overruns(lost);
            self.run.get_or_insert(Run {
                began: now,
                lost: 0,
                longest_delay: Duration::ZERO,
                is_told: false,
            });
        }
        let Some(run) = &mut self.run else {
            return;
        };
        run.lost = run.lost.saturating_add(lost);
        run.longest_delay = run.longest_delay.max(delay);
        let lasts = now.checked_duration_since(run.began).unwrap_or_default();
        if lasts >= LONGEST_UNTOLD {
            run.tell(&self.thread, Stage::GoesOn);
        }
    }

    /// Ends the run, if there is one.
    pub(super) fn end(&mut self, stage: Stage) {
        if let Some(mut run) = self.run.take() {
            run.tell(&self.thread, stage);
        }
    }
}

impl Run {
    /// Writes the line, unless the log has it.
    fn tell(&mut self, thread: &str, stage: Stage) {
        if self.is_told {
            return;
        }
        self.is_told = true;
        let (frames, longest_delay_s) = (self.lost, self.longest_delay.as_secs_f64());
        let run = stage.code();
        warn!(
            thread,
            run, frames, longest_delay_s, "a scan thread fell behind"
        );
    }
}
