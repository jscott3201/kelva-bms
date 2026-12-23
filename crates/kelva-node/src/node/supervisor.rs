//! The one supervisor: it holds the state of every part, and finds the one that hangs.
//!
//! A part is started with its [specification](super::specs) and a [`Heartbeat`]. The supervisor looks at the heartbeats
//! once a second. One that was silent for the stall limit makes its part stalled, and the next mark makes it run again.
//! Nothing is stopped for that. A part that is starting or stopping is not judged by its heartbeat. One that has several
//! threads has a heartbeat for each, and is as silent as the most silent of them.
//!
//! # What a look does not do
//!
//! It reads the counts of the heartbeats and nothing else. It asks no part how it does, because one that hangs can hold
//! the lock of its answer, and it does not wait for the store. It has a thread of its own, so it goes on when every task
//! of the node hangs.
//!
//! # Its own lateness
//!
//! From one look to the next a silence grows by the time between two looks and no more, however late the look comes. A
//! machine that slept, or that was busy with something else, had the parts sleep as well. The log says that a look came
//! late.
//!
//! # What is told of a change
//!
//! Every change of a state has one line in the log, with its cause. Those that belong to no ordinary start or stop of
//! the node have an [entry in the journal](super::entries) too, but for a part that keeps changing, which has [one a
//! minute](pace). When the store does not take an entry, there is another one a minute later, with the state of then.
//! When a part ends without being asked, the line says so in words, because only the log has the text of the cause.
//!
//! # When it ends itself
//!
//! Nobody would see a part that hangs. So its end counts like that of a part, and the node stops.

mod pace;

use std::io;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::supervision::{ChildSpec, ChildState, Heartbeat, Pulse};
use tokio::sync::watch;
use tracing::{error, info};

use self::pace::Pace;
use super::Part;
use super::entries::Entries;
use super::journal::Journal;
use super::untold::Untold;

/// The time between two looks.
const LOOK: Duration = Duration::from_secs(1);

/// Why the state of a part changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cause {
    /// It was started.
    Started,
    /// The node stops, and it is the turn of this part.
    NodeStops,
    /// It did not mark its heartbeat for its stall limit.
    Silent,
    /// It marks its heartbeat again.
    MovedAgain,
    /// It ended, and nobody had asked it to.
    EndedUnasked,
}

impl Cause {
    /// Its one spelling, in the log and in the journal.
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::NodeStops => "node_stops",
            Self::Silent => "silent",
            Self::MovedAgain => "moved_again",
            Self::EndedUnasked => "ended_unasked",
        }
    }
}

/// A change of the state of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) part: Part,
    pub(super) before: ChildState,
    pub(super) after: ChildState,
    pub(super) cause: Cause,
}

/// The supervisor. Its thread ends when this is dropped.
pub(super) struct Supervisor {
    children: Arc<Mutex<Children>>,
    clock: Clock,
    /// Nothing is ever sent. The thread hears that it is gone.
    _stop: Sender<()>,
    /// Nothing is ever sent here either. The thread has the other end, for as long as it runs.
    looks: watch::Receiver<()>,
}

impl Supervisor {
    /// Starts one without a part. `clock` tells it how late a look comes, and how long a stop takes.
    ///
    /// # Errors
    ///
    /// What the operating system says when it gives no thread.
    pub(super) fn start(clock: Clock) -> io::Result<Self> {
        let children = Arc::new(Mutex::new(Children {
            entries: Some(Entries::start(clock.clone())?),
            ..Children::default()
        }));
        let (stop, stopped) = channel::<()>();
        let (is_there, looks) = watch::channel(());
        let (watched, by_clock) = (Arc::clone(&children), clock.clone());
        let look = move || {
            // It goes when the thread ends, also by a panic.
            let _is_there = is_there;
            while stopped.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
                lock(&watched).look(by_clock.now().monotonic());
            }
        };
        let name = "kelva-watch".to_owned();
        thread::Builder::new().name(name).spawn(look)?;
        Ok(Self {
            children,
            clock,
            _stop: stop,
            looks,
        })
    }

    /// Waits until nobody looks at the parts any more, which is not to happen. It can be asked again.
    pub(super) fn end(&self) -> impl Future<Output = ()> + use<> {
        let mut looks = self.looks.clone();
        async move { while looks.changed().await.is_ok() {} }
    }

    /// Takes a part that is being started, and gives the heartbeat for it.
    pub(super) fn watch(&self, part: Part, spec: ChildSpec) -> Heartbeat {
        self.add(part, spec);
        self.heartbeat(part)
    }

    /// Takes a part that is being started. Nobody sees when it hangs, unless it gets a [heartbeat](Self::heartbeat).
    pub(super) fn add(&self, part: Part, spec: ChildSpec) {
        lock(&self.children).add(part, spec);
    }

    /// Gives one more heartbeat for a part that was taken before.
    pub(super) fn heartbeat(&self, part: Part) -> Heartbeat {
        lock(&self.children).heartbeat(part)
    }

    /// The part is up. It is judged by its heartbeat from now on.
    pub(super) fn runs(&self, part: Part) {
        lock(&self.children).go(part, ChildState::Running, Cause::Started);
    }

    /// The part is told to stop. Its heartbeat says nothing any more.
    pub(super) fn stops(&self, part: Part) {
        lock(&self.children).go(part, ChildState::Stopping, Cause::NodeStops);
    }

    /// The part has ended without being asked. Whoever calls this has the text of the cause, and writes the line of the
    /// log. The second time this changes nothing.
    ///
    /// Gives the state from before. When the end was found only at the stop of the part, it is the one from before that.
    pub(super) fn ended(&self, part: Part) -> Option<ChildState> {
        let now = self.clock.now().monotonic();
        lock(&self.children).ended(part, now)
    }

    /// Lets the changes from now on have their entries in this journal.
    pub(super) fn keep(&self, journal: Journal) {
        if let Some(entries) = &mut lock(&self.children).entries {
            entries.keep(journal);
        }
    }

    /// Takes away what stores the entries, for the end of the journal. `None` when there is no journal. No change after
    /// this has an entry, and neither has one that is held back now.
    pub(super) fn take_entries(&self) -> Option<Entries> {
        let mut children = lock(&self.children);
        children.entries.take_if(|entries| entries.has_journal())
    }

    /// Says in the log how many changes of each part have no entry that is stored. It is for after the end of the
    /// journal: one of which nobody knows by now is among them.
    pub(super) fn tell_of_the_untold(&self) {
        lock(&self.children).tell_of_the_untold();
    }
}

/// What a panic left is as good as before: a state is changed in one step.
fn lock(children: &Mutex<Children>) -> MutexGuard<'_, Children> {
    children.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A part, as the supervisor sees it.
struct Child {
    part: Part,
    spec: ChildSpec,
    state: ChildState,
    /// One for each heartbeat that it marks.
    pulses: Vec<Pulse>,
    /// The state before the last change.
    before: ChildState,
    /// Whether it ended without being asked.
    has_ended: bool,
    pace: Pace,
}

/// Every part that was started.
#[derive(Default)]
struct Children {
    list: Vec<Child>,
    /// When the last look was.
    looked: Option<MonotonicTime>,
    entries: Option<Entries>,
}

impl Children {
    fn add(&mut self, part: Part, spec: ChildSpec) {
        self.list.push(Child {
            part,
            spec,
            state: ChildState::Starting,
            pulses: Vec::new(),
            before: ChildState::Starting,
            has_ended: false,
            pace: Pace::default(),
        });
    }

    fn heartbeat(&mut self, part: Part) -> Heartbeat {
        let heartbeat = Heartbeat::default();
        let child = self.list.iter_mut().find(|child| child.part == part);
        if let Some(child) = child {
            child.pulses.push(heartbeat.pulse());
        }
        heartbeat
    }

    /// Looks at every heartbeat once.
    fn look(&mut self, now: MonotonicTime) {
        let last = self.looked.replace(now);
        let passed = last.and_then(|last| now.checked_duration_since(last));
        let passed = passed.unwrap_or_default();
        if passed >= 2 * LOOK {
            let late_ms = (passed - LOOK).as_millis();
            info!(late_ms, "a look at the parts came late");
        }
        for child in &mut self.list {
            let change = child.judge(passed.min(LOOK));
            if let Some(change) = change {
                tell(change);
            }
            if child.state == ChildState::Stopping && !child.has_ended {
                // What is untold when the node stops the part is for the log.
                continue;
            }
            if let (Some(message), Some(entries)) =
                (child.pace.look(change, now), &mut self.entries)
            {
                entries.put(message);
            }
        }
    }

    /// A step of an ordinary start or stop, which has no entry in the journal.
    fn go(&mut self, part: Part, after: ChildState, cause: Cause) {
        let child = self.list.iter_mut().find(|child| child.part == part);
        if let Some(child) = child.filter(|child| child.state != after) {
            tell(child.go(after, cause));
        }
    }

    fn ended(&mut self, part: Part, now: MonotonicTime) -> Option<ChildState> {
        let child = self.list.iter_mut().find(|child| child.part == part)?;
        if child.has_ended {
            return Some(child.before);
        }
        child.has_ended = true;
        if child.state == ChildState::Stopping {
            // It was no ordinary stop.
            child.state = child.before;
        }
        let change = child.go(ChildState::Stopping, Cause::EndedUnasked);
        let message = child.pace.at_once(change, now);
        if let Some(entries) = &mut self.entries {
            entries.put(message);
        }
        Some(change.before)
    }

    fn tell_of_the_untold(&mut self) {
        for Child { part, pace, .. } in &mut self.list {
            if let Some(Untold { count, .. }) = pace.left() {
                info!(%part, count, "the last changes of a part have no entry in the journal");
            }
        }
    }
}

impl Child {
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
    fn silence(&mut self, passed: Duration) -> Option<Duration> {
        let pulses = self.pulses.iter_mut();
        pulses.map(|pulse| pulse.look(passed)).max()
    }

    fn go(&mut self, after: ChildState, cause: Cause) -> Change {
        self.before = std::mem::replace(&mut self.state, after);
        Change {
            part: self.part,
            before: self.before,
            after,
            cause,
        }
    }
}

/// The one line of a change.
fn tell(change: Change) {
    let Change {
        part,
        before,
        after,
        cause,
    } = change;
    let cause = cause.code();
    if after == ChildState::Stalled {
        error!(%part, %before, %after, cause, "a part has changed");
    } else {
        info!(%part, %before, %after, cause, "a part has changed");
    }
}

#[cfg(test)]
mod tests;
