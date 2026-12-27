//! How many commands the node has been given in the last minute.

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use kelva_base::clock::MonotonicTime;

const MINUTE: Duration = Duration::from_secs(60);

/// The commands of the last minute, from all callers together, and how many of them there may be.
///
/// All clones are one count. Whoever starts the API keeps one and gives a clone to each API that it starts, so the
/// limit holds over all of them: an API that fails again and again lets no more commands through than one that runs.
#[derive(Clone, Debug)]
pub struct CommandCount {
    most: NonZeroU32,
    /// When each was handed on, the oldest first.
    taken: Arc<Mutex<VecDeque<MonotonicTime>>>,
}

impl CommandCount {
    /// Nothing is counted yet, and `most` commands may be handed on in a minute.
    /// [`COMMANDS_PER_MINUTE`](crate::COMMANDS_PER_MINUTE) unless the settings of the node say otherwise.
    #[must_use]
    pub fn new(most: NonZeroU32) -> Self {
        let taken = Arc::default();
        Self { most, taken }
    }

    pub(crate) const fn most(&self) -> NonZeroU32 {
        self.most
    }

    /// How long the next one has to wait at `now`. `None` when it need not.
    pub(crate) fn wait(&self, now: MonotonicTime) -> Option<Duration> {
        self.ask(now, false)
    }

    /// The same, and counts it when it need not wait.
    pub(crate) fn take(&self, now: MonotonicTime) -> Option<Duration> {
        self.ask(now, true)
    }

    fn ask(&self, now: MonotonicTime, is_taken: bool) -> Option<Duration> {
        let left = |taken: &MonotonicTime| taken.saturating_add(MINUTE).checked_duration_since(now);
        let is_past = |taken: &mut MonotonicTime| left(taken).is_none_or(|left| left.is_zero());
        // Nothing under the lock can panic halfway.
        let mut taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        while taken.pop_front_if(is_past).is_some() {}
        let most = usize::try_from(self.most.get()).unwrap_or(usize::MAX);
        let is_full = taken.len() >= most;
        let wait = taken.front().and_then(left).filter(|_| is_full);
        if is_taken && wait.is_none() {
            taken.push_back(now);
        }
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_minute_has_more_commands_than_it_may_wherever_it_begins() {
        let at = |seconds: u64| MonotonicTime::from_origin(Duration::from_secs(seconds));
        let count = CommandCount::new(NonZeroU32::MIN.saturating_add(2));
        let len = || {
            count
                .taken
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len()
        };
        for (now, wait) in [
            (0, None),
            (20, None),
            (50, None),
            (59, Some(1)),
            (60, None),
            (61, Some(19)),
            (79, Some(1)),
            (80, None),
            (80, Some(30)),
            (110, None),
            (1000, None),
        ] {
            let expected = wait.map(Duration::from_secs);
            assert_eq!(count.wait(at(now)), expected, "{now}");
            assert_eq!(count.take(at(now)), expected, "{now}");
            assert!(len() <= 3);
        }
        assert_eq!(len(), 1);
    }
}
