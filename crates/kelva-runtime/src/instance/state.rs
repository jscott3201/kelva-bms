//! The states of an instance.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::frame::{Answer, NotEvaluated, NotRunning};

/// Where an instance is on its way. It is what its last frame [said](Answer), without the reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstanceState {
    /// It waits for its engine, the first one or the one after a panic.
    Loading,
    /// It has its engine, and an input has not passed the gate once since the instance started.
    Warming,
    /// The engine takes its frames.
    Running,
    /// Its last frame was refused, by the gate or by the engine. It tries again at the next one.
    Holding,
    /// It runs no frame any more ([`Parked`](crate::frame::Parked)).
    Parked,
    /// It is gone from its thread for good.
    Retired,
}

impl InstanceState {
    const ALL: [Self; 6] = [
        Self::Loading,
        Self::Warming,
        Self::Running,
        Self::Holding,
        Self::Parked,
        Self::Retired,
    ];

    /// The state of an instance after a frame with this answer.
    pub(crate) const fn after(answer: &Answer) -> Self {
        match answer {
            Answer::Fault | Answer::Clear | Answer::NotEvaluated(NotEvaluated::Restarted) => {
                Self::Running
            }
            Answer::NotEvaluated(NotEvaluated::NotRunning(why)) => match why {
                NotRunning::Loading => Self::Loading,
                NotRunning::Warming { .. } => Self::Warming,
                NotRunning::Parked(_) => Self::Parked,
            },
            Answer::NotEvaluated(NotEvaluated::InputHeld(_) | NotEvaluated::EngineRefused(_)) => {
                Self::Holding
            }
        }
    }
}

/// The state that an instance shows to others. A clone shows the same, and nobody waits to read it.
#[derive(Clone, Debug)]
pub(crate) struct Shown(Arc<AtomicU8>);

impl Shown {
    pub(super) fn new(state: InstanceState) -> Self {
        Self(Arc::new(AtomicU8::new(state as u8)))
    }

    pub(super) fn set(&self, state: InstanceState) {
        self.0.store(state as u8, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> InstanceState {
        let state = usize::from(self.0.load(Ordering::Relaxed));
        // Only `new` and `set` write it, so it is always one of them.
        let state = InstanceState::ALL.get(state).copied();
        state.unwrap_or(InstanceState::Retired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_reads_the_state_finds_the_one_that_was_set() {
        let shown = Shown::new(InstanceState::Loading);
        let read = shown.clone();
        for state in InstanceState::ALL {
            shown.set(state);
            assert_eq!(read.get(), state);
        }
    }
}
