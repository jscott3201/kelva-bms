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
//! once.
//!
//! # A service that fails
//!
//! Its specification says whether it is [started again](service) in place. Then the supervisor has the part itself, and
//! looks once a second whether it has ended, or has held the store for too long by its own doing. When it has, or hangs, it
//! is given up in that look. A [back-off](restart) follows, then its next start. One that fails too often is parked, and so
//! is one of which too many threads hang, or that has held the store twice. A disk that is slow does none of that to it. One
//! that holds up a single call for the whole stall limit has the run given up like any other that hangs. That does not count
//! as [one failure too many](restart), and makes the next back-off longer.
//!
//! The specification can also say that it is never parked, as that of the API does. When a service is not started again at
//! all, nothing happens to it while it is stalled, and the node stops in order when it ends. No part is like that today.
//!
//! # A stop goes before that
//!
//! From the look that sees that a stop was asked for, or as soon as the node begins one by itself, no part that fails
//! ends the process, and none is started. The stop goes on without it and releases every claim that it still can. One that
//! waits for its next start, or is parked, has stopped in order. In the look that sees both,
//! the stop goes first. The supervisor counts the time of the whole stop instead, up to the last lines of the log. One
//! that takes [longer than all of its steps may](specs::whole_stop) ends in the same way. While the node still starts,
//! the step that is under way ends first, and has its own limit for that.
//!
//! # What a look does not do
//!
//! It reads the counts of the heartbeats, and whether a service has ended. It asks no part how it does, because one that
//! hangs can hold the lock of its answer. It does not wait for the store or for a part that starts. It has a thread of its
//! own, so it goes on when every task of the node hangs. It [wakes](wake) the two runtimes of those tasks each time, so that
//! one of them which blocks its worker does not stop the timers of the others.
//!
//! # Its own lateness
//!
//! From one look to the next a silence grows by the time between two looks and no more, however late the look comes, and
//! so does the time of a stop. A machine that slept, or that was busy with something else, had the parts sleep as well.
//! The log says that a look came late.
//!
//! # A runtime that does nothing
//!
//! A service that is a task can be silent because its runtime is: every worker of it may be blocked by somebody else. When
//! the runtime of the services has not run the [wake-up](wake) of the look before, a look passes over each service that [runs
//! there](kelva_base::supervision::RunsOn::ItsRuntime). No silence grows, nothing of the service is given up, aborted or
//! started, and nothing counts for anything. What the service did meanwhile is found in the next look for which the
//! runtime was in time. The core goes on without it: nothing of a service holds up a core part. The log [says
//! so](judged) after thirty seconds, and that a restart of the node helps.
//!
//! A service with threads of its own is judged all the time, and so is every core part, whatever its own runtime does: with
//! all workers of that one blocked the node cannot go on. That runtime has a [heartbeat of its own](judged) besides. When it is
//! silent for as long as a core part may be, the process ends for it too, so nobody has to find the cause in the
//! part that happened to be silent first.
//!
//! # What is told of a change
//!
//! Every change of a state has one line in the log, with its cause. Those that belong to no ordinary start or stop of
//! the node have an [entry in the journal](super::entries) too, but for a part that keeps changing, which has [one a
//! minute](pace), and one that keeps failing and is never parked for it, which has one an hour. A part that ends without
//! being asked, or is parked, has its entry at once, and beside the pace of an hour so has every failure that counts toward
//! the limit of the part. When the store does not take an entry, there is another one a minute later, with the state of
//! then.
//!
//! When the node cannot go on without a part that ended, the line says so in words and has the text of the cause, which
//! only the log has. The line of one that is started again has the code of the cause. If it panicked, the panic hook has
//! written the text of that before.
//!
//! Each look also reads what the [scan threads](kelva_runtime::scan) have told of the frames that they lost. That has an
//! entry of its own, at the same pace for each thread. A scan thread writes the lines of the log itself. What has no entry
//! when the node stops has one more line. That one has every such frame, also those of a run that a thread which hangs has
//! not told of.
//!
//! Each look asks [how the clock of the system stands](super::timekeeping) as well, because it comes once a second and
//! waits for nothing. When a scan thread looks at the clock at the stop, it passes that over, and [does not wait for the
//! thread](SharedWatch) either.
//!
//! # What the service manager is told
//!
//! Each look ends with a message to the [service manager](super::service_manager), when one has started the node. What it says
//! follows from what that look has found, so a core part that fails ends the pings in the look that finds it. No rule but that
//! of the exit decides it. The message comes after that exit, and after the lock of the parts is given back.
//!
//! # When it ends itself
//!
//! Nobody would see a part that hangs. So its end counts like that of a core part, and the task of the node ends the
//! process then. Whoever waits for the supervisor to end the process sees that end too, and ends it in its place. A stop
//! does not wait for it: that goes on, and nobody ends one that hangs any more. Each step still has a limit of its own, and
//! what is left after that is the limit of the service manager.

mod child;
mod ending;
mod judged;
pub(super) mod pace;
mod restart;
mod service;
mod wake;

use std::convert::Infallible;
use std::fmt;
use std::future::pending;
use std::io;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::supervision::{ChildSpec, ChildState, Class, Heartbeat};
use kelva_runtime::scan::Overran;
use tokio::sync::watch;
use tracing::field::display;
use tracing::{error, info, warn};

use self::child::Child;
use self::ending::Stop;
pub use self::ending::{CoreFault, Exit};
use self::judged::{Judged, Seen};
use self::pace::Pace;
use self::service::Served;
pub(super) use self::service::{End, Running, Service, Start};
use self::wake::{Answer, Answers, Wakes};
use super::codes::codes;
use super::entries::{Entries, Telling};
use super::journal::Journal;
use super::runtimes::{CoreRuntime, ServiceRuntime};
use super::service_manager::{Reporter, ServiceManager, Stage};
use super::start::is_asked;
use super::timekeeping::{SharedWatch, Watch};
use super::untold::Untold;
use super::{Ended, Part, specs};

/// The time between two looks, and so between two pings to the [service manager](super::service_manager).
pub(super) const LOOK: Duration = Duration::from_secs(1);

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
    /// A change of it held the store for too long, by its own doing.
    HeldTheStore,
    /// It was given up, because it was stalled.
    GivenUp,
    /// A start of it failed.
    StartFailed,
    /// The wait before its next start is over.
    BackOffOver,
    /// It failed again after as many restarts as it may have in ten minutes.
    TooManyFailures,
    /// Too many threads of it hang at the same time.
    TooManyHang,
    /// Changes of it held the store for too long twice in ten minutes, by its own doing.
    HeldTheStoreTwice,
}

codes! {
    /// Its one spelling, in the log and in the journal.
    Cause {
        Started => "started",
        NodeStops => "node_stops",
        Silent => "silent",
        MovedAgain => "moved_again",
        EndedUnasked => "ended_unasked",
        HeldTheStore => "held_the_store",
        GivenUp => "given_up",
        StartFailed => "start_failed",
        BackOffOver => "back_off_over",
        TooManyFailures => "too_many_failures",
        TooManyHang => "too_many_hang",
        HeldTheStoreTwice => "held_the_store_twice",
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

impl Change {
    /// Whether it has its entry in the journal at once, however many there were before: the part ended without being
    /// asked, is over because it held the store, or is parked.
    pub(super) fn is_at_once(&self) -> bool {
        let is_over = matches!(self.cause, Cause::EndedUnasked | Cause::HeldTheStore);
        is_over || self.after == ChildState::Parked
    }

    /// Writes its one line.
    fn tell(&self) {
        let Self {
            part,
            before,
            after,
            cause,
        } = self;
        let cause = cause.code();
        match after {
            ChildState::Parked => error!(
                %part, %before, %after, cause,
                "a part is parked and stays down; start the node again to have the part back"
            ),
            ChildState::Stalled | ChildState::BackingOff => {
                error!(%part, %before, %after, cause, "a part has changed");
            }
            _ => info!(%part, %before, %after, cause, "a part has changed"),
        }
    }
}

/// The supervisor. Its thread ends when this is dropped.
pub(super) struct Supervisor {
    children: Arc<Mutex<Children>>,
    clock: Clock,
    exit: Exit,
    /// Tells the service manager how the node does. `None` when there is none.
    reporter: Option<Reporter>,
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
    /// Starts one without a part, for a node that starts on these two runtimes. `clock` tells it how late a look comes, and
    /// how long a stop takes. `asked` tells it that a stop was asked for, and it takes `exit` when the node cannot go on. It
    /// tells `manager` how the node does.
    ///
    /// # Errors
    ///
    /// What the operating system says when it gives no thread.
    pub(super) fn start(
        clock: Clock,
        core: &CoreRuntime,
        services: &ServiceRuntime,
        asked: watch::Receiver<bool>,
        exit: Exit,
        manager: ServiceManager,
    ) -> io::Result<Self> {
        let entries = Entries::start(clock.clone())?;
        let (runtimes, beats) = Judged::start(&clock, core, services);
        let children = Arc::new(Mutex::new(Children {
            entries: Some(entries),
            runtimes,
            is_starting: true,
            ..Children::default()
        }));
        let (now, looks_now) = channel::<()>();
        let (is_there, looks) = watch::channel(());
        let (by_clock, reporter) = (clock.clone(), Reporter::to(manager));
        let looks_at = Looks {
            children: Arc::clone(&children),
            asked,
            exit: exit.clone(),
            reporter: reporter.clone(),
        };
        let mut wakes = Wakes::of(core, services);
        let look = move || {
            // They go when the thread ends, also by a panic.
            let (_is_there, _beats) = (is_there, beats);
            let mut answers = Answers::default();
            loop {
                match looks_now.recv_timeout(LOOK) {
                    Ok(()) => {}
                    // The last one had the time of a whole look.
                    Err(RecvTimeoutError::Timeout) => answers = wakes.answers(),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                wakes.send();
                looks_at.once(by_clock.now().monotonic(), answers);
            }
        };
        let name = "kelva-watch".to_owned();
        thread::Builder::new().name(name).spawn(look)?;
        Ok(Self {
            children,
            clock,
            exit,
            reporter,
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
        CoreFault::Unwatched.tell(Seen::default());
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

    /// A step of the start is about to begin, and may take this long. Asks the service manager for that time, unless it is not
    /// the start any more that goes on. Call it before the work of the step begins.
    ///
    /// This waits for a look that goes on. When that one hangs, nobody asks for time for the node any more.
    pub(super) fn begins_a_step(&self, limit: Duration) {
        let Some(reporter) = &self.reporter else {
            return;
        };
        let stage = lock(&self.children).stage();
        if stage == Stage::Starts {
            reporter.begins_a_step(limit);
        }
    }

    /// Every part is up. A stop does not wait for a step of the start any more, and the next look tells the service manager.
    pub(super) fn is_up(&self) {
        lock(&self.children).is_starting = false;
    }

    /// The node begins to stop, whatever the reason. From here on the supervisor counts how long that takes, and a part
    /// that fails does not end the process. The service manager is told at once.
    ///
    /// Gives false when the process is ending already, because the node could not go on. Nothing is to be stopped then.
    #[must_use]
    pub(super) fn begins_to_stop(&self) -> bool {
        let mut children = lock(&self.children);
        children.is_starting = false;
        children.stop.get_or_insert_default();
        let is_ending = children.is_ending;
        drop(children);
        if self.reporter.is_some() {
            self.look_now();
        }
        !is_ending
    }

    /// The node has stopped, and whoever runs it ends the process now. The time of the stop is not counted any more, and the
    /// service manager is told nothing more.
    ///
    /// Gives false when the process is ending already, because the stop took too long.
    #[must_use]
    pub(super) fn has_stopped(&self) -> bool {
        let was_ending = std::mem::replace(&mut lock(&self.children).is_ending, true);
        // A look may have decided just before that what to send.
        if let Some(reporter) = &self.reporter {
            reporter.is_over();
        }
        !was_ending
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

    /// The part is up with this `run`, which may begin. From here on the supervisor has it, and does what the
    /// specification says when it fails, until the stop [takes](Self::take) it.
    pub(super) fn serves(
        &self,
        part: Part,
        service: impl Service + 'static,
        run: Box<dyn Running>,
    ) {
        let mut children = lock(&self.children);
        if let Some(child) = children.child_mut(part) {
            child.served = Some(Served::of(Box::new(service), run));
        }
        children.go(part, ChildState::Running, Cause::Started);
    }

    /// Takes a part that the supervisor [has](Self::serves) away from it, for its step of the stop. Gives what stops it.
    /// That does nothing when nothing of it runs: the node goes on without such a part, and has said so. `None` when the
    /// part never was up. What starts it again is gone then, with all that it held, such as the store.
    pub(super) fn take(&self, part: Part) -> Option<End> {
        let now = self.clock.now().monotonic();
        let mut children = lock(&self.children);
        let Children { list, entries, .. } = &mut *children;
        let child = list.iter_mut().find(|child| child.part == part)?;
        if child.is_started_again()
            && let Some(cause) = child.failure()
        {
            // Nobody has told of it yet.
            let change = child.fail(cause, now);
            child.tell(change, now, entries);
        }
        child.served.take().map(Served::stop)
    }

    /// Waits until a part that the supervisor [has](Self::serves) has ended and is not started again. The node has to stop
    /// then.
    pub(super) async fn lost(&self) -> Part {
        let mut lost = lock(&self.children).lost.subscribe();
        loop {
            if let Some(part) = *lost.borrow_and_update() {
                return part;
            }
            if lost.changed().await.is_err() {
                return pending().await;
            }
        }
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

    /// Has the clock watched too, by the thread that looks at the parts. What the first look at it has found gets its entry
    /// now, when there is a [journal](Self::keep).
    pub(super) fn watches_the_clock(&self, clock: Watch) {
        let mut children = lock(&self.children);
        children.clock = Some(SharedWatch::of(clock));
        children.look_at_the_clock();
    }

    /// Gives what each scan thread does between its last frame and its captures: it looks at the clock that is
    /// [watched](Self::watches_the_clock), and says whether it could. That waits for nothing of the supervisor but its look
    /// at the clock, and the supervisor never waits for it.
    pub(super) fn look_after_the_frames(&self) -> impl Fn() -> bool + Send + Sync + use<> {
        let clock = lock(&self.children).clock.clone();
        move || {
            clock
                .as_ref()
                .is_some_and(SharedWatch::look_after_the_frames)
        }
    }

    /// Takes away what stores the entries, for the end of the journal. `None` when there is no journal. No change after
    /// this has an entry, and neither has one that is held back now. What the scan threads have told since the last look
    /// still gets its entry, when their minute allows it, and so does what has become of the clock since then.
    ///
    /// This [calls the stop](Entries::call_the_stop) of what stores them, before it makes those. So they ask the store itself,
    /// also when its disk has failed a moment ago.
    pub(super) fn take_entries(&self) -> Option<Entries> {
        let now = self.clock.now().monotonic();
        let mut children = lock(&self.children);
        children.entries.iter().for_each(Entries::call_the_stop);
        children.read_the_scans(now);
        let Children { clock, entries, .. } = &mut *children;
        if let Some(clock) = clock
            && { clock.try_with(|clock| clock.look_at_the_end(entries)) }.is_none()
        {
            warn!(
                "a look at the clock hangs or has panicked, so the journal may not have what became of the clock since the last one"
            );
        }
        children.entries.take_if(|entries| entries.has_journal())
    }

    /// Says in the log how many changes of each part and of the clock, and how many lost frames of each scan thread, have no
    /// entry that is stored. It is for after the end of the journal: one of which nobody knows by now is among them.
    ///
    /// The frames are all of those that the thread has lost, also in a run that it has not told of. When nobody knows whether
    /// an entry is stored, its frames are among them, so the number can be too high.
    pub(super) fn tell_of_the_untold(&self) {
        lock(&self.children).tell_of_the_untold();
    }
}

/// What the thread of a supervisor has in its hands.
struct Looks {
    children: Arc<Mutex<Children>>,
    /// Whether a stop was asked for.
    asked: watch::Receiver<bool>,
    exit: Exit,
    reporter: Option<Reporter>,
}

impl Looks {
    /// Makes one look at `now`, where the runtimes have answered this. It ends the process when the node cannot go on, and
    /// else it tells the service manager how far the node is. By then the lock is given back.
    fn once(&self, now: MonotonicTime, answers: Answers) {
        let (fault, seen, stage) = {
            let mut children = lock(&self.children);
            children.answers = answers;
            let fault = children.round(now, || is_asked(&self.asked));
            (fault, children.runtimes.seen(answers), children.stage())
        };
        if let Some(fault) = fault {
            fault.tell(seen);
            self.exit.take(fault);
        } else if let Some(reporter) = &self.reporter {
            reporter.look(stage);
        }
    }
}

/// What a panic left is as good as before: a state is changed in one step.
fn lock(children: &Mutex<Children>) -> MutexGuard<'_, Children> {
    children.lock().unwrap_or_else(PoisonError::into_inner)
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
    /// What watches the clock, once the store is open.
    clock: Option<SharedWatch>,
    /// When the last look was.
    looked: Option<MonotonicTime>,
    /// How many looks have counted a whole second of the stop.
    #[cfg(test)]
    seconds_of_the_stop: u64,
    /// What the wake-ups tell of the runtimes.
    answers: Answers,
    /// What the looks have made of the runtimes until now.
    runtimes: Judged,
    entries: Option<Entries>,
    /// Whether a step of the start can be under way.
    is_starting: bool,
    /// The core part that ended without being asked, once the log has why.
    failed: Option<Part>,
    /// The part that has ended, and whose specification says that it is not started again.
    lost: watch::Sender<Option<Part>>,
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
        let passed = self.look(now);
        if self.stop.is_none() && is_asked() {
            self.stop = Some(Stop::default());
        }
        self.look_at_the_starts(passed, now);
        let fault = self.fault().filter(|_| !self.is_ending);
        self.is_ending |= fault.is_some();
        fault
    }

    /// How far the node is, for the service manager.
    fn stage(&self) -> Stage {
        if self.is_ending {
            Stage::Ends
        } else if self.stop.is_some() {
            Stage::Stops
        } else if self.is_starting {
            Stage::Starts
        } else {
            Stage::Serves
        }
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
            let silent = silent.map(|child| CoreFault::Silent(child.part));
            // The part says more, and its line names the runtime too.
            silent.or_else(|| {
                { self.runtimes.core_is_over_its_limit() }.then_some(CoreFault::CoreRuntime)
            })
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
            served: None,
        });
    }

    fn child_mut(&mut self, part: Part) -> Option<&mut Child> {
        self.list.iter_mut().find(|child| child.part == part)
    }

    fn heartbeat(&mut self, part: Part) -> Heartbeat {
        let heartbeat = Heartbeat::of(part.code());
        if let Some(child) = self.child_mut(part) {
            child.pulses.push(heartbeat.pulse());
        }
        heartbeat
    }

    /// Looks at every part once. Gives the time since the last look, as far as it counts.
    fn look(&mut self, now: MonotonicTime) -> Duration {
        let last = self.looked.replace(now);
        let passed = last.and_then(|last| now.checked_duration_since(last));
        let passed = passed.unwrap_or_default();
        if passed >= 2 * LOOK {
            let late_ms = (passed - LOOK).as_millis();
            info!(late_ms, "a look at the parts came late");
        }
        // One look counts for a second at most, whatever the clock says. When that jumps, because the machine slept or was
        // too busy for the node, the parts and the steps of the stop have not had that time either.
        let passed = passed.min(LOOK);
        if let Some(stop) = &mut self.stop {
            stop.goes_on(passed, self.is_starting);
            #[cfg(test)]
            {
                self.seconds_of_the_stop += u64::from(passed == LOOK);
            }
        }
        self.runtimes.look(passed, self.answers.services);
        if self.stop.is_none() {
            self.runtimes.tell();
        }
        let is_silent = self.service_runtime_is_silent();
        for child in &mut self.list {
            let changes = if is_silent && child.waits_for_the_service_runtime() {
                [None; 2]
            } else {
                if !child.is_started_again() && child.has_ended_unasked() {
                    // Whoever stops the node tells of it.
                    self.lost.send_replace(Some(child.part));
                }
                child.look(passed, now)
            };
            if child.state == ChildState::Stopping && !child.has_ended {
                // What is untold when the node stops the part is for the log.
                continue;
            }
            for change in changes {
                child.tell(change, now, &mut self.entries);
            }
            // The minute of what was held back can be over.
            child.tell(None, now, &mut self.entries);
        }
        self.read_the_scans(now);
        self.look_at_the_clock();
        passed
    }

    /// Whether the runtime of the services does nothing for anybody, or does it late, as far as the last wake-up tells.
    fn service_runtime_is_silent(&self) -> bool {
        let answer = self.answers.services;
        answer.is_some_and(|answer| answer != Answer::InTime)
    }

    /// Looks at the starts that go on, `passed` after the last time, and begins those that are due. Once the node stops
    /// nothing is started, and what a start still hands over is dropped.
    fn look_at_the_starts(&mut self, passed: Duration, now: MonotonicTime) {
        let is_silent = self.service_runtime_is_silent();
        for child in &mut self.list {
            if self.stop.is_some() {
                child.served.iter_mut().for_each(Served::start_no_more);
                continue;
            }
            if is_silent && child.waits_for_the_service_runtime() {
                continue;
            }
            let change = child.look_at_the_start(passed, now);
            child.tell(change, now, &mut self.entries);
        }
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

    /// Asks how the clock of the system stands. It never waits: when a scan thread asks that now, its answer is as good.
    fn look_at_the_clock(&mut self) {
        if let Some(clock) = &self.clock {
            clock.try_with(|clock| clock.look(&mut self.entries));
        }
    }

    /// A step of an ordinary start or stop, which has no entry in the journal.
    fn go(&mut self, part: Part, after: ChildState, cause: Cause) {
        let child = self.list.iter_mut().find(|child| child.part == part);
        if let Some(child) = child.filter(|child| child.state != after) {
            child.go(after, cause).tell();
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
        if let Some(clock) = &self.clock {
            clock.try_with(Watch::tell_of_the_untold);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
