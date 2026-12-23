//! The one supervisor: it holds the state of every part, finds the one that hangs, and ends the process when the node
//! cannot go on.
//!
//! A part is started with its [specification](super::specs) and a [`Heartbeat`]. The supervisor looks at the heartbeats
//! once a second. One that was silent for the stall limit makes its part stalled, and the next mark makes it run again.
//! A part that is starting or stopping is not judged by its heartbeat. One that has several threads has a heartbeat for
//! each, and is as silent as the most silent of them.
//!
//! # A core part that fails
//!
//! When a [core](Class::Core) part is stalled, or has ended without being asked, the process [ends](CoreFault) at once.
//! No claim is released: whoever would do that may be the one that failed. The thread of the supervisor takes that
//! [exit](Exit) itself, after the line that names the part. Whoever sees that a part has ended tells it, and it looks at
//! once. Nothing happens to a service that is stalled, and when one ends the node stops in order.
//!
//! # A stop goes before that
//!
//! From the look that sees that a stop was asked for, or as soon as the node begins one by itself, no part that fails
//! ends the process. The stop goes on without it and releases every claim that it still can. In the look that sees both,
//! the stop goes first. The supervisor counts the time of the whole stop instead, up to the last lines of the log. One
//! that takes [longer than all of its steps may](specs::whole_stop) ends in the same way. While the node still starts,
//! the step that is under way ends first, and has its own limit for that.
//!
//! # What a look does not do
//!
//! It reads the counts of the heartbeats and nothing else. It asks no part how it does, because one that hangs can hold
//! the lock of its answer, and it does not wait for the store. It has a thread of its own, so it goes on when every task
//! of the node hangs. It [wakes](wake) the runtime of those tasks each time, so that one of them which blocks its worker
//! does not stop the timers of the others.
//!
//! # Its own lateness
//!
//! From one look to the next a silence grows by the time between two looks and no more, however late the look comes, and
//! so does the time of a stop. A machine that slept, or that was busy with something else, had the parts sleep as well.
//! The log says that a look came late.
//!
//! # What is told of a change
//!
//! Every change of a state has one line in the log, with its cause. Those that belong to no ordinary start or stop of
//! the node have an [entry in the journal](super::entries) too, but for a part that keeps changing, which has [one a
//! minute](pace). When the store does not take an entry, there is another one a minute later, with the state of then.
//! When a part ends without being asked, the line says so in words, because only the log has the text of the cause.
//!
//! Each look also reads what the [scan threads](kelva_runtime::scan) have told of the frames that they lost. That has an
//! entry of its own, at the same pace for each thread. A scan thread writes the lines of the log itself. What has no entry
//! when the node stops has one more line. That one has every such frame, also those of a run that a thread which hangs has
//! not told of.
//!
//! # When it ends itself
//!
//! Nobody would see a part that hangs. So its end counts like that of a core part, and the task of the node ends the
//! process then. Whoever waits for the supervisor to end the process sees that end too, and ends it in its place. A stop
//! does not wait for it: that goes on, and nobody ends one that hangs any more. Each step still has a limit of its own, and
//! what is left after that is the limit of the service manager.

mod ending;
mod pace;
mod wake;

use std::convert::Infallible;
use std::fmt;
use std::io;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::supervision::{ChildSpec, ChildState, Class, Heartbeat, Pulse};
use kelva_runtime::scan::Overran;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tracing::field::display;
use tracing::{error, info};

use self::ending::Stop;
pub use self::ending::{CoreFault, Exit};
use self::pace::Pace;
use self::wake::Wake;
use super::codes::codes;
use super::entries::{Entries, Telling};
use super::journal::Journal;
use super::start::is_asked;
use super::untold::Untold;
use super::{Ended, Part, specs};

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

codes! {
    /// Its one spelling, in the log and in the journal.
    Cause {
        Started => "started",
        NodeStops => "node_stops",
        Silent => "silent",
        MovedAgain => "moved_again",
        EndedUnasked => "ended_unasked",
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
    exit: Exit,
    /// Has the thread look now. It ends when this is gone.
    now: Sender<()>,
    /// Nothing is ever sent here. The thread has the other end, for as long as it runs.
    looks: watch::Receiver<()>,
}

impl fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Supervisor").finish_non_exhaustive()
    }
}

impl Supervisor {
    /// Starts one without a part, for a node that starts in `runtime`. `clock` tells it how late a look comes, and how
    /// long a stop takes. `asked` tells it that a stop was asked for, and it takes `exit` when the node cannot go on.
    ///
    /// # Errors
    ///
    /// What the operating system says when it gives no thread.
    pub(super) fn start(
        clock: Clock,
        runtime: Handle,
        asked: watch::Receiver<bool>,
        exit: Exit,
    ) -> io::Result<Self> {
        let children = Arc::new(Mutex::new(Children {
            entries: Some(Entries::start(clock.clone())?),
            is_starting: true,
            ..Children::default()
        }));
        let (now, looks_now) = channel::<()>();
        let (is_there, looks) = watch::channel(());
        let (watched, by_clock, ends) = (Arc::clone(&children), clock.clone(), exit.clone());
        let mut wake = Wake::of(runtime);
        let look = move || {
            // It goes when the thread ends, also by a panic.
            let _is_there = is_there;
            let mut answers = None;
            loop {
                match looks_now.recv_timeout(LOOK) {
                    Ok(()) => {}
                    // The last one had the time of a whole look.
                    Err(RecvTimeoutError::Timeout) => answers = Some(wake.has_run()),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                wake.send();
                let now = by_clock.now().monotonic();
                let fault = lock(&watched).round(now, || is_asked(&asked));
                if let Some(fault) = fault {
                    fault.tell(answers);
                    match ends.take(fault) {}
                }
            }
        };
        let name = "kelva-watch".to_owned();
        thread::Builder::new().name(name).spawn(look)?;
        Ok(Self {
            children,
            clock,
            exit,
            now,
            looks,
        })
    }

    /// Has the thread look at once, and does not wait for that.
    fn look_now(&self) {
        // When the thread is gone, whoever waits for its end ends the process.
        let _ = self.now.send(());
    }

    /// Ends the process because the thread of the supervisor has ended. It is for the task of the node.
    pub(super) fn is_gone(&self) -> Infallible {
        CoreFault::Unwatched.tell(None);
        self.exit.take(CoreFault::Unwatched)
    }

    /// Waits for the thread of the supervisor to end the process. It has seen why, or is about to. When it ends itself
    /// before it has done that, this ends the process in its place.
    pub(super) async fn ends_the_process(&self) -> Infallible {
        self.end().await;
        self.is_gone()
    }

    /// The same for a thread that runs no task.
    pub(super) fn ends_the_process_without_a_runtime(&self) -> Infallible {
        while self.looks.has_changed().is_ok() {
            thread::sleep(LOOK / 10);
        }
        self.is_gone()
    }

    /// Every part is up. A stop does not wait for a step of the start any more.
    pub(super) fn is_up(&self) {
        lock(&self.children).is_starting = false;
    }

    /// The node begins to stop, whatever the reason. From here on the supervisor counts how long that takes, and a part
    /// that fails does not end the process.
    ///
    /// Gives false when the process is ending already, because the node could not go on. Nothing is to be stopped then.
    #[must_use]
    pub(super) fn begins_to_stop(&self) -> bool {
        let mut children = lock(&self.children);
        children.is_starting = false;
        children.stop.get_or_insert_default();
        !children.is_ending
    }

    /// The node has stopped, and whoever runs it ends the process now. The time of the stop is not counted any more.
    ///
    /// Gives false when the process is ending already, because the stop took too long.
    #[must_use]
    pub(super) fn has_stopped(&self) -> bool {
        !std::mem::replace(&mut lock(&self.children).is_ending, true)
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

    /// Has the journal tell of the overruns of the scan thread with this name. `take` gives what the thread has told since
    /// it was asked last, and after that how many frames it has lost in all. It waits for nothing.
    pub(super) fn reads(&self, thread: &str, take: impl FnMut() -> Lost + Send + 'static) {
        lock(&self.children).scans.push(Scan::of(thread, take));
    }

    /// The part is up. It is judged by its heartbeat from now on.
    pub(super) fn runs(&self, part: Part) {
        lock(&self.children).go(part, ChildState::Running, Cause::Started);
    }

    /// The part is told to stop. Its heartbeat says nothing any more.
    pub(super) fn stops(&self, part: Part) {
        let mut children = lock(&self.children);
        children.go(part, ChildState::Stopping, Cause::NodeStops);
        children.stopping = Some(part);
    }

    /// A part has ended without being asked, and nobody has asked for a stop yet. This writes the line that has the cause.
    ///
    /// Gives whether it is a core part. The thread of the supervisor ends the process for one, unless it sees that a stop
    /// was asked for.
    pub(super) fn ended_unasked(&self, ended: &Ended) -> bool {
        let Ended { part, cause } = ended;
        let before = self.ended(*part).map(display);
        let is_core = specs::class(*part) == Class::Core;
        if is_core {
            error!(%part, before, cause, "a part ended without being asked, and the node cannot go on without it");
            // Not before the line with the cause. The one that the thread writes has none.
            lock(&self.children).failed = Some(*part);
            self.look_now();
        } else {
            error!(%part, before, cause, "a part ended without being asked, and the node stops");
            // Whoever stops the node asks this again.
            let _ = self.begins_to_stop();
        }
        is_core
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
    /// this has an entry, and neither has one that is held back now. What the scan threads have told since the last look
    /// still gets its entry, when their minute allows it.
    pub(super) fn take_entries(&self) -> Option<Entries> {
        let now = self.clock.now().monotonic();
        let mut children = lock(&self.children);
        children.read_the_scans(now);
        children.entries.take_if(|entries| entries.has_journal())
    }

    /// Says in the log how many changes of each part, and how many lost frames of each scan thread, have no entry that is
    /// stored. It is for after the end of the journal: one of which nobody knows by now is among them.
    ///
    /// The frames are all of those that the thread has lost, also in a run that it has not told of. When nobody knows whether
    /// an entry is stored, its frames are among them, so the number can be too high.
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
    pace: Pace<Change>,
}

/// What a scan thread has told of its overruns since it was asked last, and how many frames it has lost in all. The number
/// has those that it has not told of, too.
type Lost = (Option<Overran>, u64);

/// A scan thread, as far as the journal tells of it.
struct Scan {
    /// Its name.
    thread: String,
    take: Box<dyn FnMut() -> Lost + Send>,
    /// How many frames it has told of.
    told: u64,
    pace: Pace<Overran>,
}

impl Scan {
    fn of(thread: &str, take: impl FnMut() -> Lost + Send + 'static) -> Self {
        Self {
            thread: thread.to_owned(),
            take: Box::new(take),
            told: 0,
            pace: Pace::default(),
        }
    }

    fn take(&mut self) -> Lost {
        let (news, lost) = (self.take)();
        let frames = news.map_or(0, |news| news.frames);
        self.told = self.told.saturating_add(frames);
        (news, lost)
    }

    /// Takes what no stored entry has: how many runs that the thread has told of, and how many frames, told of or not.
    fn left(&mut self) -> Option<(u64, u64)> {
        // One that did not end in time can have told more since.
        let (last, lost) = self.take();
        let left = self.pace.left();
        let left = last.map(|last| Untold::of(last).after(left)).or(left);
        let (runs, frames) = left.map_or((0, 0), |left| (left.news.runs, left.news.frames));
        // What it has told of is stored or left.
        let stored = self.told.saturating_sub(frames);
        let frames = lost.saturating_sub(stored);
        (runs > 0 || frames > 0).then_some((runs, frames))
    }
}

/// Every part that was started.
#[derive(Default)]
struct Children {
    list: Vec<Child>,
    scans: Vec<Scan>,
    /// When the last look was.
    looked: Option<MonotonicTime>,
    entries: Option<Entries>,
    /// Whether a step of the start can be under way.
    is_starting: bool,
    /// The core part that ended without being asked, once the log has why.
    failed: Option<Part>,
    /// The stop, from when it was asked for or has begun.
    stop: Option<Stop>,
    /// The part that was told to stop last.
    stopping: Option<Part>,
    /// Whether it is settled how the process ends: by the supervisor, or after the stop. There is no other end then.
    is_ending: bool,
}

impl Children {
    /// Looks at every part, and gives why the process has to end now, if it has to. It does so once.
    ///
    /// Whether somebody `is_asked` for a stop is read after everything else, so that a stop which was asked for at the last
    /// moment goes first.
    fn round(&mut self, now: MonotonicTime, is_asked: impl FnOnce() -> bool) -> Option<CoreFault> {
        self.look(now);
        if self.stop.is_none() && is_asked() {
            self.stop = Some(Stop::default());
        }
        let fault = self.fault().filter(|_| !self.is_ending);
        self.is_ending |= fault.is_some();
        fault
    }

    fn fault(&self) -> Option<CoreFault> {
        if let Some(stop) = &self.stop {
            return stop
                .is_over()
                .then_some(CoreFault::StopTooLong(self.stopping));
        }
        let ended = self.failed.map(CoreFault::Ended);
        ended.or_else(|| {
            let mut children = self.list.iter();
            let silent = children.find(|child| {
                child.spec.class == Class::Core && child.state == ChildState::Stalled
            });
            silent.map(|child| CoreFault::Silent(child.part))
        })
    }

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
        if let Some(stop) = &mut self.stop {
            // One look counts for a second at most, whatever the clock says. When that jumps, because the machine slept or
            // was too busy for the node, the steps of the stop have not had that time either.
            stop.goes_on(passed.min(LOOK), self.is_starting);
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
                entries.put(Telling::Part(message));
            }
        }
        self.read_the_scans(now);
    }

    /// Takes what each scan thread has told of its overruns, and never waits for one.
    fn read_the_scans(&mut self, now: MonotonicTime) {
        for scan in &mut self.scans {
            let (news, _) = scan.take();
            let message = scan.pace.look(news, now);
            if let (Some(message), Some(entries)) = (message, &mut self.entries) {
                entries.put(Telling::Scan(scan.thread.clone(), message));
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
            entries.put(Telling::Part(message));
        }
        Some(change.before)
    }

    fn tell_of_the_untold(&mut self) {
        for Child { part, pace, .. } in &mut self.list {
            if let Some(Untold { count, .. }) = pace.left() {
                info!(%part, count, "the last changes of a part have no entry in the journal");
            }
        }
        for scan in &mut self.scans {
            if let Some((runs, frames)) = scan.left() {
                let thread = &scan.thread;
                info!(
                    thread,
                    runs, frames, "the last overruns of a scan thread have no entry in the journal"
                );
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
pub(super) mod tests;
