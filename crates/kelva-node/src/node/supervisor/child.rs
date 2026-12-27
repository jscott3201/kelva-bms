//! A part, as the supervisor sees it: what a look makes of it, and what follows.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::supervision::{
    ChildSpec, ChildState, Class, Heartbeat, Pulse, RestartLimit, RestartRule, RunsOn,
};
use tracing::error;

use super::super::Part;
use super::super::entries::{Entries, Telling};
use super::pace::Pace;
use super::restart::Next;
use super::service::Served;
use super::{Cause, Change};

/// A part, as the supervisor sees it.
pub(super) struct Child {
    pub(super) part: Part,
    pub(super) spec: ChildSpec,
    pub(super) state: ChildState,
    /// One for each heartbeat that it marks.
    pub(super) pulses: Vec<Pulse>,
    /// The state before the last change.
    pub(super) before: ChildState,
    /// Whether it ended without being asked.
    pub(super) has_ended: bool,
    pub(super) pace: Pace<Change>,
    /// What runs of a service that the supervisor starts again. It only watches the other parts.
    pub(super) served: Option<Served>,
}

impl Child {
    /// Looks at the part, and gives what has changed, one after the other. One that hangs is given up in the look that
    /// finds it, when it is started again.
    pub(super) fn look(&mut self, passed: Duration, now: MonotonicTime) -> [Option<Change>; 2] {
        if let Some(served) = &mut self.served {
            served.look_at_the_given_up(self.part, &self.spec, passed);
        }
        if let Some(cause) = self.failure() {
            return [self.fail(cause, now), None];
        }
        let change = self.judge(passed);
        let is_given_up = self.state == ChildState::Stalled && self.is_started_again();
        let given_up = is_given_up.then(|| self.fail(Cause::GivenUp, now));
        [change, given_up.flatten()]
    }

    /// Whether the supervisor has it, and its specification says that it is started again.
    pub(super) fn is_started_again(&self) -> bool {
        self.served.is_some() && self.spec.restart_rule != RestartRule::Never
    }

    /// Whether nobody can say anything of it while the runtime of the services does nothing. A core part has the other one,
    /// and is judged whatever that does: the node cannot go on without the part.
    pub(super) fn waits_for_the_service_runtime(&self) -> bool {
        self.spec.runs_on == RunsOn::ItsRuntime && self.spec.class != Class::Core
    }

    /// Whether what the supervisor has of it has ended.
    pub(super) fn has_ended_unasked(&self) -> bool {
        self.served.as_ref().is_some_and(Served::has_ended)
    }

    /// Why the run that the supervisor has is over, if it is. One that hangs is found by its heartbeat.
    pub(super) fn failure(&self) -> Option<Cause> {
        // This comes first. One that ends because it held the store has counted that before.
        let has_ended = self.has_ended_unasked();
        let own_trips = self.served.as_ref().map_or(0, Served::own_trips);
        if own_trips > 0 && self.is_started_again() {
            return Some(Cause::HeldTheStore);
        }
        has_ended.then_some(Cause::EndedUnasked)
    }

    /// It has failed. What follows is [decided](super::restart) by its specification.
    pub(super) fn fail(&mut self, cause: Cause, now: MonotonicTime) -> Option<Change> {
        let served = self.served.as_mut()?;
        match served.fail(&self.spec, now) {
            Next::StartAt(_) => {
                if served.is_without_a_limit(&self.spec) {
                    self.pace.fails_again(now);
                }
                if served.is_too_often(&self.spec, now) {
                    let RestartLimit { restarts, window } = RestartLimit::OF_A_SERVICE;
                    let (part, window_s) = (self.part, window.as_secs());
                    error!(
                        %part, restarts, window_s,
                        "a part fails more often than a service may, and is started again all the same"
                    );
                }
                Some(self.go(ChildState::BackingOff, cause))
            }
            Next::Park(why) => Some(self.go(ChildState::Parked, why)),
            Next::StopTheNode => None,
        }
    }

    /// Looks at the start that goes on, or begins one that is due.
    pub(super) fn look_at_the_start(
        &mut self,
        passed: Duration,
        now: MonotonicTime,
    ) -> Option<Change> {
        let part = self.part;
        let served = self.served.as_mut()?;
        let failed = match served.look_at_the_start(part, &self.spec, passed) {
            Some(Ok(())) => return Some(self.go(ChildState::Running, Cause::Started)),
            Some(Err(why)) => why,
            None if !served.is_due(&self.spec, now) => return None,
            None => {
                // Each start has its own. What was given up may still mark the one before.
                let heartbeat = Heartbeat::of(part.code());
                self.pulses = vec![heartbeat.pulse()];
                match served.start(&self.spec, heartbeat, now) {
                    Ok(()) => return Some(self.go(ChildState::Starting, Cause::BackOffOver)),
                    Err(error) => error.to_string(),
                }
            }
        };
        error!(%part, cause = failed, "a part was not started");
        self.fail(Cause::StartFailed, now)
    }

    /// Writes the line of a change, and has its entry stored when one is due. Without a change that can be the entry of
    /// what was held back.
    pub(super) fn tell(
        &mut self,
        change: Option<Change>,
        now: MonotonicTime,
        entries: &mut Option<Entries>,
    ) {
        change.iter().for_each(Change::tell);
        let message = match change {
            Some(change) if self.is_at_once(&change, now) => Some(self.pace.at_once(change, now)),
            change => self.pace.look(change, now),
        };
        if let (Some(message), Some(entries)) = (message, entries) {
            entries.put(Telling::Part(message));
        }
    }

    /// Whether this change has its entry now, however short ago the last one was.
    ///
    /// A failure that nothing parks the part for keeps the [pace](super::pace) of a part that fails again and again. One that
    /// counts toward a limit [never waits](Pace::hurries) for as long as that. A part without a limit never has a second
    /// entry that waits for the store.
    fn is_at_once(&mut self, change: &Change, now: MonotonicTime) -> bool {
        let is_at_once = change.is_at_once();
        if change.after != ChildState::BackingOff {
            return is_at_once;
        }
        if self.spec.restart_limit.is_none() {
            return is_at_once && !self.pace.keeps_failing(now) && !self.pace.has_one_on_its_way();
        }
        let served = self.served.as_ref();
        let counts = served.is_some_and(|served| !served.is_without_a_limit(&self.spec));
        self.pace.hurries(counts, now) || is_at_once
    }

    /// Looks at its heartbeats, and gives the change that this makes. A silence has grown by `passed`.
    fn judge(&mut self, passed: Duration) -> Option<Change> {
        let (ChildState::Running | ChildState::Stalled) = self.state else {
            return None;
        };
        let is_silent = self.silence(passed)? >= self.spec.stall_limit;
        match (self.state, is_silent) {
            (ChildState::Running, true) => Some(self.go(ChildState::Stalled, Cause::Silent)),
            (ChildState::Stalled, false) => Some(self.go(ChildState::Running, Cause::MovedAgain)),
            _ => None,
        }
    }

    /// Looks at each of its heartbeats, and gives how long the most silent one is silent. `None` when it has none.
    pub(super) fn silence(&mut self, passed: Duration) -> Option<Duration> {
        let pulses = self.pulses.iter_mut();
        pulses.map(|pulse| pulse.look(passed)).max()
    }

    pub(super) fn go(&mut self, after: ChildState, cause: Cause) -> Change {
        self.before = std::mem::replace(&mut self.state, after);
        Change {
            part: self.part,
            before: self.before,
            after,
            cause,
        }
    }
}
