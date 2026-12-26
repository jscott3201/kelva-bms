//! How the process ends when the node cannot stop in order: at once, with every claim as it is.

use std::convert::Infallible;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use tracing::error;

use super::super::start::LONGEST_STEP;
use super::super::{Part, specs};
use super::Answers;

/// Why the process ends at once. Every claim stays in the ledger and on the equipment, and the next start goes on with
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreFault {
    /// This core part has not moved for its stall limit.
    Silent(Part),
    /// This core part ended without being asked.
    Ended(Part),
    /// The stop took longer than all of its steps may together. This part was the last one that was told to stop.
    StopTooLong(Option<Part>),
    /// What watches the parts ended without being asked, so nobody would see one that hangs.
    Unwatched,
}

impl CoreFault {
    /// Says it in the one line that the log has of it. `answers` is whether each runtime still ran something at the last look,
    /// for whoever looks for the cause.
    pub(in crate::node) fn tell(self, answers: Answers) {
        let (core_runtime_answers, service_runtime_answers) = (answers.core, answers.services);
        match self {
            Self::Silent(part) | Self::Ended(part) => {
                let cause = match self {
                    Self::Silent(_) => super::Cause::Silent,
                    _ => super::Cause::EndedUnasked,
                };
                error!(
                    %part, cause = cause.code(), core_runtime_answers, service_runtime_answers,
                    "the node cannot go on without a part that failed, so it ends now and keeps its claims; start it again"
                );
            }
            Self::StopTooLong(part) => {
                let part = part.map(tracing::field::display);
                let limit_s = specs::whole_stop().as_secs();
                error!(
                    part,
                    limit_s,
                    core_runtime_answers,
                    service_runtime_answers,
                    "the stop does not come to its end, so the node ends now and keeps the claims that are left; start it again"
                );
            }
            Self::Unwatched => error!(
                "nobody watches the parts of the node any more, so it ends now and keeps its claims; start it again"
            ),
        }
    }
}

/// What ends the process for a [`CoreFault`]. The node writes the line that says why, and then calls this from a thread
/// that waits for nothing else.
///
/// It gives the log [its time](super::super::LAST_LINES) and ends the process with a code of its own. It never comes back.
#[derive(Clone)]
pub struct Exit(Arc<dyn Fn(CoreFault) -> Infallible + Send + Sync>);

impl Exit {
    /// One that ends the process by `end`.
    #[must_use]
    pub fn new(end: impl Fn(CoreFault) -> Infallible + Send + Sync + 'static) -> Self {
        Self(Arc::new(end))
    }

    pub(in crate::node) fn take(&self, fault: CoreFault) -> Infallible {
        (self.0)(fault)
    }
}

impl fmt::Debug for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exit").finish_non_exhaustive()
    }
}

/// A stop that is to come or goes on, by the looks since the one that saw it.
#[derive(Debug, Default)]
pub(super) struct Stop {
    /// How long the step of the start that was under way has gone on.
    waited: Duration,
    /// How long the stop itself has.
    took: Duration,
}

impl Stop {
    /// The time that passed until the next look. While the node `is_starting`, the stop first waits for the step of the
    /// start that is under way, which has a limit of its own.
    pub(super) fn goes_on(&mut self, passed: Duration, is_starting: bool) {
        let time = if is_starting && self.waited < LONGEST_STEP {
            &mut self.waited
        } else {
            &mut self.took
        };
        *time = time.saturating_add(passed);
    }

    /// Whether it took all the time that it may.
    pub(super) fn is_over(&self) -> bool {
        self.took >= specs::whole_stop()
    }
}
