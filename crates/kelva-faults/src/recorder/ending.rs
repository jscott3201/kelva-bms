//! What a recorder says of its rule when it stops in order: one entry, as the last thing that it does.

use std::fmt;
use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::store::{ChangeError, Done, SERVICE_LIMIT};
use tracing::info;

use super::Recorder;
use crate::store::{self, StoreError};

/// How long whoever stops a recorder waits for that at most, from [`Recording::stop`](super::Recording::stop) on. It is what
/// the step of the recorder has in the stop of the node, without the time for the count at its end.
pub const STOP_LIMIT: Duration = Duration::from_secs(15);

/// How long the entry waits for a store that is busy. The releases of command authority wait behind it, and whoever reads the
/// journal can do without it.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// How long the one try can take: the wait, and a change that is slow and is ended for it. Only a commit that hangs takes
/// longer, and then nobody waits past [`STOP_LIMIT`].
pub(super) const LAST_TRY: Duration = LONGEST_WAIT.saturating_add(SERVICE_LIMIT);

/// Why the journal has no entry of the end of a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum NoEntry {
    /// The store has not said which session it is.
    NoSession,
    /// An event of the rule is not stored, so this would not be the last of it.
    EventWaits,
    /// The scan thread is still there, so a frame can come after this.
    FramesMayCome,
    /// The stop could be over before the one try is.
    NoTime,
    /// The store has no event of this session. The next one gets the same number.
    NoEvent,
    NotStored(StoreError),
    /// The next start may find it, as a whole or not at all.
    NotKnown(StoreError),
}

impl fmt::Display for NoEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSession => f.write_str("the session of the recorder is not known"),
            Self::EventWaits => f.write_str("an event of the rule is not stored"),
            Self::FramesMayCome => f.write_str("the scan thread has not ended"),
            Self::NoTime => f.write_str("the stop has no time left for it"),
            Self::NoEvent => f.write_str("the rule has no event since the recorder started"),
            Self::NotStored(error) => write!(f, "it is not stored: {error}"),
            Self::NotKnown(error) => write!(f, "nobody knows whether it is stored: {error}"),
        }
    }
}

impl Recorder {
    /// Says in the journal how things stand with the rule, for a stop that was asked for at `since`. Nothing may come after
    /// this. When there is nothing to say, or the one try fails, the log has the reason and the stop goes on.
    ///
    /// One whose turn is over says nothing at all: another recorder knows more.
    pub(super) fn says_how_it_ends(&mut self, since: MonotonicTime) {
        let Some(Err(why)) = self.stores_its_end(since) else {
            return;
        };
        let subject = self.turn.act(|held| held.changes.subject().clone());
        if let Some(subject) = subject {
            info!(
                rule = subject.rule, equipment = %subject.equipment, cause = %why,
                "the journal may not say when the fault rule last gave an answer before this stop"
            );
        }
    }

    /// `None` when the turn is over.
    fn stores_its_end(&mut self, since: MonotonicTime) -> Option<Result<(), NoEntry>> {
        let shared = &self.turn.backlog().0;
        let (dropped, now) = (
            shared.queue.dropped_at_end(),
            shared.clock.now().monotonic(),
        );
        let recorder = shared.id;
        let (end, stamp) = self
            .turn
            .act(|held| (held.end(dropped), held.changes.stamp()))?;
        let end = match end {
            Ok(end) => end,
            Err(why) => return Some(Err(why)),
        };
        let passed = now.checked_duration_since(since).unwrap_or_default();
        if STOP_LIMIT.saturating_sub(passed) < LAST_TRY {
            return Some(Err(NoEntry::NoTime));
        }
        let change = match store::ending(&end, stamp, recorder) {
            Ok(change) => change,
            Err(error) => return Some(Err(NoEntry::NotStored(error))),
        };
        self.writer.wait_at_most(LONGEST_WAIT);
        Some(match self.writer.change(&change) {
            Ok(Done::Stored(_)) => Ok(()),
            Ok(Done::AlreadyThere) => Err(NoEntry::NoEvent),
            Err(ChangeError::NotStored(error)) => Err(NoEntry::NotStored(error.into())),
            Err(ChangeError::NotKnown(error)) => Err(NoEntry::NotKnown(error.into())),
        })
    }
}
