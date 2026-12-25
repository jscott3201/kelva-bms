//! The threads that run the instances.
//!
//! A [`ScanPool`] has a few threads, and each instance has its place on one of them for as long as it is
//! there. A thread waits until a frame is due, runs it and hands the record to the sink that came with
//! the instance. Everything that decides something about a frame is in [`Instance::step`].
//!
//! # A thread never waits
//!
//! It waits for the next frame and for nothing else: no device, no disk, and nobody who adds an instance,
//! takes one back or takes the records. What a thread uses in its frames has five kinds of locks, and
//! whoever holds one waits for nothing:
//!
//! - The latest-value table has one for each point. A reader holds it while it copies one pointer, and a
//!   writer while it swaps one ([`kelva_points::table`], "How readers and writers share it").
//! - The list of the [losses](crate::losses) that somebody told of has one. Every frame takes it once. It holds it while
//!   it compares a number and copies one pointer, and whoever tells of a loss while it reads the clock and swaps one.
//! - The answer to whether the clock is [trusted](kelva_base::clock::trust) has one. Every frame takes it twice, and copies
//!   the answer. The node changes it under the same lock.
//! - A queue of the standard library has one inside, for the list of those who wait at the queue. It is held to
//!   put a thread on that list, and to wake one. The requests come through such a queue, and the records, the
//!   [orders](crate::loader) for engines and the lines of the log leave through others.
//! - What the thread has to tell of its overruns is in its [`ThreadMeter`] under one. The thread leaves it there when
//!   nobody has the lock, and otherwise tries again with its next frame. Only when it stops does it wait for it.
//!
//! After its last frame it can wait for one thing more, [the look at the clock](#the-stop).
//!
//! One frame in a start of the node can wait for a sixth: the first in which an instance finds a step of the clock that
//! nobody reported. It tells the others, and takes the lock of those who tell of a loss. Whoever has that copies the list
//! of the losses, and waits for nothing but the lock of the list.
//!
//! # A thread outlives a panic of an instance
//!
//! It ends where it began, [in the instance](crate::instance), and the thread and its other instances go on. A panic in
//! what they share ends the thread: in the list of what is due, in the counts, in a sink.
//!
//! # The stop
//!
//! A frame that runs is finished and delivered, and no other begins. After that each thread
//! [captures](ScanPool::stop_and_capture) the state of its instances, when the node asks for it.
//!
//! Before the first capture the thread has the node look at the clock. Time can have been lost before the last frame, since
//! the node looked last, and no frame shows that. Whoever looks tells the [losses](crate::losses), and an instance that has
//! one to hear of is not captured. What is lost after that frame needs no look: a state has both clocks of its frame, and
//! the next start holds them against its own. When the look panics, or cannot be made, the thread captures nothing. One
//! that hangs holds its thread up, and whoever stops the threads waits no longer than it wants to.
//!
//! One capture takes a fraction of a millisecond. It is in the [`Captures`] at once, for a [state
//! writer](crate::state_writer) to store. The thread never waits for that one. The lock of the captures is like the others
//! above. A panic in a capture costs that one alone.
//!
//! # Which thread
//!
//! Whoever adds an instance names its equipment. The first instance of an equipment goes to the thread with
//! the fewest frames a second, and to the one with the lowest number when two have as few. The others of
//! that equipment follow it. On a thread the frame that is due first runs first, and of those that are due
//! at once the one whose instance was added first.
//!
//! # An overrun
//!
//! An overrun is an instant that an instance loses while its thread is at work, and each counts once. An instant
//! is lost when the next one of its instance comes and its frame has not begun. Whether a slow frame of the
//! instance itself was in the way or its neighbours were makes no difference. An instant whose frame only begins
//! late is not lost.
//!
//! The thread is at work from the end of one wait to the beginning of the next. One that wakes late, as after a
//! suspend, has lost instants asleep: they are [skipped](crate::frame::Frame::skipped), and no overruns. Nor are
//! those that an instance lost before it was added. A machine that is suspended in the middle of a frame cannot be
//! told from a slow frame, and all that it costs counts.
//!
//! The next frame of the instance tells what was lost, and nothing does before. A thread that is behind never
//! waits before it has run that frame, so its run of overruns is still open when the loss is seen. When the thread
//! stops before that frame, or gives the instance back, nobody has seen the loss, and it is not counted. Moving an
//! instance off a thread that has too much to do therefore hides the instants that it had lost since its last frame.
//!
//! A run of overruns ends when the thread has caught up and waits again. The log has one line for each run at its end,
//! and one before that when it has lasted for a minute, each with the frames that no line before it has. A thread that
//! dies or hangs says nothing of a run that is open, and a panic has a line of its own. A [`ThreadMeter`] has the count,
//! which has the frames of such a run too, how late the frames started, and the same as the lines for the
//! [entry](crate::journal::ScanOverran) in the journal.
//!
//! # A thread that hangs
//!
//! Each thread has a [`Heartbeat`] of its own, and marks it whenever a wait has ended, which is once a second at least.
//! It runs one frame at most between two marks. One heartbeat for all of them would hide a thread that hangs in a frame
//! behind one that works.

mod meter;
mod overruns;
mod placement;
mod worker;

use std::error::Error;
use std::fmt;
use std::io;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, OnceLock, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::clock::trust::ClockTrust;
use kelva_base::id::EquipmentId;
use kelva_base::supervision::Heartbeat;
use kelva_points::table::LatestValues;

use crate::boundary::{Caught, let_go};
use crate::instance::{Instance, InstanceState, Shown};
use crate::sink::FrameSink;
use crate::state_writer::Captures;

pub use meter::ThreadMeter;
pub use overruns::{Overran, Stage};

use placement::Placement;
use worker::{Entry, Heard, REQUESTS, Request, Worker};

/// A fixed number of scan threads, and the instances that they run.
///
/// Dropping this tells the threads to stop and does not wait for them. The sink of an instance is dropped
/// with its thread, so the receiver of a [`frame_queue`](crate::sink::frame_queue) finds its queue closed,
/// also when the thread died.
#[derive(Debug)]
pub struct ScanPool {
    clock: Clock,
    placement: Placement,
    /// The number of the next instance.
    next: u64,
    /// By their numbers. There is at least one.
    threads: Vec<ScanThread>,
}

#[derive(Debug)]
struct ScanThread {
    name: String,
    requests: Requests,
    running: JoinHandle<()>,
    meter: ThreadMeter,
    /// What it does when it stops. Nobody asks for the state of its instances while this is empty.
    at_the_end: Arc<OnceLock<AtTheEnd>>,
}

/// What a thread does after its last frame, when somebody asks for the state of its instances.
#[derive(Clone)]
struct AtTheEnd {
    /// Looks at the clock, and says whether that could be done.
    look: Arc<dyn Fn() -> bool + Send + Sync>,
    captures: Captures,
}

impl fmt::Debug for AtTheEnd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AtTheEnd").finish_non_exhaustive()
    }
}

/// The pool's end of what it asks of a thread. The thread stops when this is dropped.
#[derive(Debug)]
struct Requests {
    /// Whoever waits for room to ask for an instance holds it open too.
    queue: Arc<SyncSender<Request>>,
    /// Set before the queue is let go of. The thread would run frames as long as somebody waits otherwise.
    stops: Arc<AtomicBool>,
}

impl Drop for Requests {
    fn drop(&mut self) {
        self.stops.store(true, Ordering::Release);
    }
}

impl ScanPool {
    /// Starts this many threads, without an instance yet. They run the instances on the values of `latest`.
    ///
    /// `clock` is the clock that `latest` judges ages with, and that every instance has to be started at. `trust` says
    /// whether its time of day can be trusted.
    /// `heartbeat` is asked once for each thread, and has to give each one that nobody else marks.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start a thread. Those that were started stop.
    pub fn start(
        threads: NonZeroUsize,
        latest: &LatestValues,
        clock: &Clock,
        trust: &ClockTrust,
        mut heartbeat: impl FnMut() -> Heartbeat,
    ) -> io::Result<Self> {
        let start = |number| ScanThread::start(number, latest, clock, trust, heartbeat());
        let started = (0..threads.get()).map(start);
        Ok(Self {
            clock: clock.clone(),
            placement: Placement::on(threads.get()),
            next: 0,
            threads: started.collect::<io::Result<_>>()?,
        })
    }

    /// Hands `instance`, which belongs to `equipment`, to one of the threads. That one runs its frames from
    /// now on, the first at the [first instant](crate::offset) of the instance, and gives each record to `sink`.
    ///
    /// It gives the instance's handle. Without it nobody can take the instance back, and it runs until the
    /// pool stops.
    ///
    /// This does not wait for the thread, unless many requests wait there already: then it waits until the
    /// frame that is running has ended.
    ///
    /// # Errors
    ///
    /// [`ScanThreadDied`] when the thread for this equipment had died. The instance and its sink are dropped.
    pub fn add(
        &mut self,
        equipment: EquipmentId,
        instance: Instance,
        sink: impl FrameSink + 'static,
    ) -> Result<InstanceHandle, ScanThreadDied> {
        let since = self.clock.now().monotonic();
        let (thread, place) = self.placement.place(equipment, instance.period());
        let number = self.next;
        self.next += 1;
        let state = instance.shown();
        let requests = &self.threads[thread].requests.queue;
        let entry = Entry {
            number,
            instance,
            sink: Box::new(sink),
            since,
            place,
        };
        let asked = requests.send(Request::Run(Box::new(entry)));
        asked.map_err(|_| ScanThreadDied)?;
        Ok(InstanceHandle {
            thread,
            number,
            state,
            requests: Arc::downgrade(requests),
        })
    }

    /// The name of each thread and what it has counted, by the numbers of the threads.
    pub fn meters(&self) -> impl Iterator<Item = (&str, &ThreadMeter)> {
        let threads = self.threads.iter();
        threads.map(|thread| (thread.name.as_str(), &thread.meter))
    }

    /// Whether one of the threads has ended. Before [`stop`](Self::stop) was called, that means that it died,
    /// and its instances with it.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.threads
            .iter()
            .any(|thread| thread.running.is_finished())
    }

    /// Stops the threads and waits for them. A frame that is running is finished and delivered first, and no
    /// other begins. Every instance that somebody has asked for is given back.
    ///
    /// # Errors
    ///
    /// [`ScanThreadDied`] when one of them had died of a panic. The others have stopped all the same.
    pub fn stop(self) -> Result<(), ScanThreadDied> {
        let threads = self.threads.into_iter();
        // All are told before the first is waited for.
        let running: Vec<_> = threads.map(|thread| thread.running).collect();
        let end = |thread: JoinHandle<()>| thread.join().map_err(let_go);
        let ended: Vec<_> = running.into_iter().map(end).collect();
        let ended: Result<(), Caught> = ended.into_iter().collect();
        ended.map_err(|Caught| ScanThreadDied)
    }

    /// Does the same, and has each thread put the state of its instances into `captures` after their last frame. Nothing of
    /// that waits for whoever stores them. What a thread has captured is there also when it dies after that, and when nobody
    /// waits for this any more.
    ///
    /// Each thread calls `look` once between the two. That looks at the clock, and tells the [losses](crate::losses) of the
    /// instances when time was lost since the look before it. It gives false when it cannot look. Then, and when it panics,
    /// the thread captures nothing. Several threads can call it at once.
    ///
    /// # Errors
    ///
    /// As for [`stop`](Self::stop).
    pub fn stop_and_capture(
        self,
        captures: &Captures,
        look: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<(), ScanThreadDied> {
        let at_the_end = AtTheEnd {
            look: Arc::new(look),
            captures: captures.clone(),
        };
        for thread in &self.threads {
            // It is empty: this is called once.
            let _ = thread.at_the_end.set(at_the_end.clone());
        }
        self.stop()
    }
}

impl ScanThread {
    fn start(
        number: usize,
        latest: &LatestValues,
        clock: &Clock,
        trust: &ClockTrust,
        heartbeat: Heartbeat,
    ) -> io::Result<Self> {
        let name = format!("kelva-scan-{number}");
        let meter = ThreadMeter::default();
        let (queue, asked) = sync_channel(REQUESTS);
        let requests = Requests {
            queue: Arc::new(queue),
            stops: Arc::default(),
        };
        let worker = Worker::new(
            name.clone(),
            latest.clone(),
            clock.clone(),
            trust.clone(),
            meter.clone(),
            Arc::clone(&requests.stops),
            heartbeat,
        );
        let at_the_end = Arc::new(OnceLock::<AtTheEnd>::new());
        let its_end = Arc::clone(&at_the_end);
        let work = move || {
            let worker = worker.work(|wait| hear(&asked, wait));
            if let Some(AtTheEnd { look, captures }) = its_end.get() {
                worker.capture(&**look, captures);
            }
        };
        Ok(Self {
            running: thread::Builder::new().name(name.clone()).spawn(work)?,
            name,
            requests,
            meter,
            at_the_end,
        })
    }
}

/// Waits for a request, for at most this long.
fn hear(requests: &Receiver<Request>, wait: Duration) -> Heard {
    let heard = if wait.is_zero() {
        let heard = requests.try_recv();
        heard.map_err(|none| none == TryRecvError::Disconnected)
    } else {
        let heard = requests.recv_timeout(wait);
        heard.map_err(|none| none == RecvTimeoutError::Disconnected)
    };
    match heard {
        Ok(request) => Heard::Request(request),
        Err(true) => Heard::Stop,
        Err(false) => Heard::Nothing,
    }
}

/// An instance that runs in a [`ScanPool`]. It runs on when this is dropped.
#[derive(Debug)]
pub struct InstanceHandle {
    thread: usize,
    number: u64,
    state: Shown,
    /// Those of its thread. The pool alone keeps them open, so that a handle does not keep a thread.
    requests: Weak<SyncSender<Request>>,
}

impl InstanceHandle {
    /// The number of the thread that the instance runs on, counted from 0. It never changes.
    #[must_use]
    pub const fn thread(&self) -> usize {
        self.thread
    }

    /// The state of the instance: what its last frame left, or that it is gone. It does not wait for the thread.
    #[must_use]
    pub fn state(&self) -> InstanceState {
        self.state.get()
    }

    /// Asks the thread to give the instance back. It does so before its next frame, and does not wait for
    /// whoever takes it.
    ///
    /// This does not wait for the thread, unless many requests wait there already: then it waits until the
    /// frame that is running has ended.
    ///
    /// # Errors
    ///
    /// [`NotReturned`] when the thread is gone already.
    pub fn take_back(self) -> Result<Returning, NotReturned> {
        let requests = self.requests.upgrade().ok_or(NotReturned)?;
        let (to, instance) = sync_channel(1);
        let number = self.number;
        let asked = requests.send(Request::GiveBack { number, to });
        asked.map_err(|_| NotReturned)?;
        Ok(Returning(instance))
    }
}

/// An instance on its way back from its thread. When this is dropped the instance leaves the thread all the
/// same, and ends.
#[derive(Debug)]
pub struct Returning(Receiver<Instance>);

impl Returning {
    /// Waits for the instance, for as long as the frame that is running takes.
    ///
    /// It has the state that its last frame left, and goes on from there when it is
    /// [added](ScanPool::add) again. Every frame that it ran has been delivered, and its sink is dropped.
    ///
    /// # Errors
    ///
    /// [`NotReturned`] when the thread died before it could give the instance back.
    pub fn wait(self) -> Result<Instance, NotReturned> {
        self.0.recv().map_err(|_| NotReturned)
    }
}

/// A scan thread died of a panic, and no frame ran on it after that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanThreadDied;

impl fmt::Display for ScanThreadDied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the scan thread died of a panic")
    }
}

impl Error for ScanThreadDied {}

/// The instance does not come back, and its state is lost: its thread has stopped, or died of a panic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotReturned;

impl fmt::Display for NotReturned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the instance does not come back, because its scan thread is gone")
    }
}

impl Error for NotReturned {}

#[cfg(test)]
mod tests;
