//! Takes the records of the frames, finds the changes and stores them.
//!
//! [`Recorder::open`] opens the file for one rule on one piece of equipment, and
//! [`Recorder::start`] gives it a thread that empties the queue behind the scan thread. The scan thread
//! never waits for it: what the queue has no room for is dropped there and counted.
//!
//! # A restart
//!
//! Nobody knows what happened while the node was down. So the first frame that a recorder sees is always
//! an event, also when it says what the last event of the session before it says, and its
//! [`session`](crate::event::AnswerEvent::session) is one higher.
//!
//! # When the storage fails
//!
//! The disk can be full or fail, and another connection can keep the file locked. The thread then goes on
//! emptying the queue and finding the changes, and keeps the events in their order. About once a second it
//! tries to store the oldest again, so recording resumes by itself. It keeps [`MOST_WAITING`] events at
//! most: past that it gives up the oldest, because the newest say how things stand, and the next event that
//! is stored says how many are missing [before it](crate::event::Lost::events). While the storage works,
//! however slowly, it gives up none and leaves in the queue what it cannot keep.
//!
//! One try can take five seconds when the file is locked, and longer when the disk hangs. Frames wait in
//! the queue for that time, so give it room for at least ten. What it has no room for leaves a gap, and the
//! first frame after a gap is an event that [says how long it was](crate::event::Lost::frames).
//!
//! A file that may not be written to is refused when the [`Store`] opens. Taking that right away later does
//! not stop a store that is open; the next one is refused.
//!
//! A file that is deleted, moved or replaced under the recorder is [gone](Status::file_is_gone), and so is
//! one whose write-ahead log is: its events wait as for a full disk, and are stored when the very same files
//! are back at their paths. The recorder takes no other file that it finds there. Start the node again for
//! that. A file that somebody writes over is still the same file, and that is not noticed.
//!
//! Sometimes nobody can know whether an event was stored, because the file went away at that moment. It
//! waits like the others, and each try stores it only when it is not there. So no event is in the file twice. It counts as
//! stored only when the file says that it is the newest event of its rule and equipment.
//!
//! An event that is longer than the journal takes would never be stored. A rule that can have one
//! [does not run](crate::journal::longest_event_fits). Should there be one all the
//! same, it is given up at its turn, the ones behind it go on, and the next event counts it among those that are missing
//! before it. The log has a line at ERROR with its rule.
//!
//! # Late or not
//!
//! An event has the time at which the recorder found it, also when it is stored long after that. Its entry in the journal
//! is marked as recorded late when a try to store it has failed, and when it waits behind one that had or for the
//! generation of the recorder. A moment in the queue is not late. A second try that finds the event stored changes
//! nothing, so the mark is that of the try that has stored it.
//!
//! # A store that is busy at the start
//!
//! The writer of the recorder is that of a [service](kelva_base::store::ServiceWriter). When the store does not take its
//! generation, the recorder runs all the same. It does not know its session then, and keeps the events as it does while
//! the storage fails. Once the store has taken it, they are stored as if the session had been known all the while.
//!
//! A recorder that is opened while another one runs takes its place, whatever rule and equipment they are for: the first
//! one stores nothing any more.
//!
//! # The log
//!
//! Each event has one line at INFO, once it is stored. An event is a change of the answer, so an answer that stays
//! as it is has none, and neither has one that is given up for a store that fails, although it may be in the file when nobody
//! knew whether it was stored. A storage that fails is said by whoever reads the [`Status`].

mod changes;
mod monitor;

use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::io;
use std::mem;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::id::{EquipmentId, ServiceId};
use kelva_base::journal::Stamps;
use kelva_base::store::{ChangeError, Done, Prepared, ServiceWriter, Store, Trips};
use kelva_base::supervision::Heartbeat;
use kelva_runtime::frame::Frame;
use kelva_runtime::rule::FaultRule;
use kelva_runtime::sink::FrameReceiver;
use tracing::{error, info};

use self::changes::{Change, Changes};
use self::monitor::{Last, Live};
pub use self::monitor::{Monitor, Now, Status, Unknown, WriteError};
use crate::event::{AnswerEvent, Evaluated, Subject};
use crate::journal::{answer_code, bounded};
use crate::store::{self, Newest, StoreError};

/// How many events wait at most while the storage fails.
pub const MOST_WAITING: usize = 1000;

/// How long the thread waits for a frame before it looks at whether it is to stop, and tries again to
/// store what waits.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// Finds the changes in the frames of one rule on one piece of equipment, and stores them.
#[derive(Debug)]
pub struct Recorder {
    writer: ServiceWriter,
    /// The recorder as a service of the node: the actor of each entry.
    id: ServiceId,
    /// What the last look at the files found.
    file_is_gone: bool,
    changes: Changes,
    /// The events that are not stored yet, oldest first. One that is only a gap can only be the last.
    waiting: VecDeque<Change>,
    /// How many events were given up in this session.
    given_up: u64,
    /// Whether the last try to learn the session or to store an event failed. An event that is found now waits behind that.
    has_failed: bool,
}

impl Recorder {
    /// Opens `store` to record what `rule` says of `equipment`. The tables are made when they are not there.
    ///
    /// Ask [`longest_event_fits`](crate::journal::longest_event_fits) of the rule first. It is not asked here.
    ///
    /// `stamps` are those of this start of the node, and `id` is the one that the site has for its
    /// [event recorder](kelva_base::journal::NodeService::EventRecorder).
    ///
    /// It waits for the disk, and up to five seconds for another connection. When the store does not take the generation of
    /// this recorder in that time, or the disk fails, the recorder is there all the same and
    /// [says why](Self::has_no_generation).
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherShape`] when a table is not this node's, and [`StoreError::Gone`]. The file is then as it was.
    /// Any other when the store has taken the generation and what it has of the sessions before cannot be read.
    pub fn open(
        store: &Store,
        rule: &FaultRule,
        equipment: EquipmentId,
        stamps: Stamps,
        id: ServiceId,
    ) -> Result<Self, StoreError> {
        let writer = store::open_to_record(store)?;
        let subject = Subject {
            rule: bounded(rule.id()),
            program: rule.identity().clone(),
            equipment,
        };
        let period = Duration::from_secs(rule.period().seconds());
        let mut recorder = Self {
            changes: Changes::new(subject, period, stamps),
            writer,
            id,
            file_is_gone: false,
            waiting: VecDeque::new(),
            given_up: 0,
            has_failed: false,
        };
        let learnt = recorder.learn_the_session();
        recorder.has_failed = learnt.is_err();
        match learnt {
            Err(error) if recorder.writer.has_no_generation().is_none() => Err(error),
            _ => Ok(recorder),
        }
    }

    /// Why the store has not taken the generation of this recorder yet, so that it stores nothing. `None` once it has.
    #[must_use]
    pub fn has_no_generation(&self) -> Option<StoreError> {
        let why = self.writer.has_no_generation();
        why.map(|why| why.clone().into())
    }

    /// How many changes were ended because they held the lock of the store for too long. Whoever watches the recorder keeps
    /// this.
    #[must_use]
    pub fn trips(&self) -> Trips {
        self.writer.trips()
    }

    /// Reads what the sessions before this one leave to know, for which the store has to have the generation.
    fn learn_the_session(&mut self) -> Result<(), StoreError> {
        let subject = self.changes.subject();
        let newest = self.writer.read(|moment| Newest::of(moment, subject))?;
        let (session, before) = match newest {
            None => (1, Evaluated::default()),
            Some(newest) => (newest.next_session()?, newest.evaluated),
        };
        let waiting = self.waiting.iter_mut();
        self.changes.is_session(session, before, waiting);
        Ok(())
    }

    /// Starts a thread that records the frames of `frames` until it is told to stop.
    ///
    /// `frames` must be those of the rule and the equipment that this recorder was opened for: a frame
    /// does not say whose it is. `clock` is the clock that they were read at. The thread marks `heartbeat` each time
    /// that it has looked at the queue and tried to store an event.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start a thread.
    pub fn start(
        self,
        frames: FrameReceiver,
        clock: Clock,
        heartbeat: Heartbeat,
    ) -> io::Result<Recording> {
        let live = Live::new(&self.changes, frames.status(), clock);
        let monitor = live.monitor();
        let (stop, stopped) = channel();
        let worker = Worker {
            recorder: self,
            frames,
            stopped,
            live,
            heartbeat,
            storage_fails: false,
            has_its_last_try: false,
            longest_wait: LONGEST_WAIT,
        };
        let thread = thread::Builder::new()
            .name("kelva-faults".to_owned())
            .spawn(move || worker.run())?;
        Ok(Recording {
            stop,
            thread,
            monitor,
        })
    }

    /// Keeps the event, and gives up the oldest one when too many wait.
    fn keep(&mut self, mut change: Change) {
        change.is_late = self.has_failed;
        // This one tells of the gap as well, and every frame between the two said the same. So there is
        // one at most however often the disk stalled.
        let is_told_by_this = |last: &mut Change| last.is_only_a_gap && !last.may_be_stored;
        if let Some(gap) = self.waiting.pop_back_if(is_told_by_this) {
            tell_also(&mut change.event, &gap.event);
        }
        self.waiting.push_back(change);
        if self.waiting.len() > MOST_WAITING {
            self.give_up_the_oldest();
        }
    }

    /// The event after it tells that it is missing, also when that is not found yet.
    fn give_up_the_oldest(&mut self) -> Option<AnswerEvent> {
        let Change { event, .. } = self.waiting.pop_front()?;
        self.given_up += 1;
        match self.waiting.front_mut() {
            Some(next) => {
                tell_also(&mut next.event, &event);
                next.event.lost.events += 1;
            }
            None => self.changes.is_missing(&event),
        }
        Some(event)
    }

    /// Tries to store the oldest event that waits, or to learn the session while it is not known. `None` when there is
    /// nothing to do.
    fn store_next(&mut self) -> Option<Result<(), StoreError>> {
        let done = if self.changes.session().is_none() {
            Some(self.learn_the_session())
        } else {
            self.store_the_oldest()
        };
        if let Some(done) = &done {
            self.has_failed = done.is_err();
        }
        if self.has_failed {
            // Those that wait behind it as well.
            self.waiting.iter_mut().for_each(|it| it.is_late = true);
        }
        // Also when nothing waits, so that it is known before there is an event to lose.
        self.file_is_gone = !self.writer.has_its_files();
        done
    }

    /// The change that stores the oldest event that can be stored. One that cannot is no reason to keep those behind it.
    fn next_insertion(&mut self) -> Option<Prepared> {
        loop {
            let next = self.waiting.front()?;
            match store::insertion(&next.event, &next.found, self.id, next.is_late) {
                Ok(insertion) => return Some(insertion),
                Err(error) => {
                    let event = self.give_up_the_oldest()?;
                    let Subject {
                        rule, equipment, ..
                    } = &event.subject;
                    let answer = answer_code(&event.answer);
                    error!(%error, rule, %equipment, answer, "a fault event cannot be stored and is given up");
                }
            }
        }
    }

    fn store_the_oldest(&mut self) -> Option<Result<(), StoreError>> {
        let insertion = self.next_insertion()?;
        let next = self.waiting.front_mut()?;
        let done = self.writer.change(&insertion);
        let done = done.map_err(|error| match error {
            ChangeError::NotStored(error) => error.into(),
            ChangeError::NotKnown(error) => {
                next.may_be_stored = true;
                error.into()
            }
        });
        let number = match done {
            Ok(Done::Stored(number)) => number,
            Ok(Done::AlreadyThere) => {
                let event = &next.event;
                let newest = self
                    .writer
                    .read(|moment| Newest::of(moment, &event.subject));
                match newest {
                    Ok(Some(newest)) if newest.is(event) => Some(newest.entry),
                    // Somebody has raised the row, or has taken it away since. This event may be in no entry.
                    Ok(newest) => {
                        let sequence = newest.map_or(0, |newest| newest.entry);
                        return Some(Err(StoreError::Unreadable {
                            sequence,
                            what: "row",
                        }));
                    }
                    Err(error) => return Some(Err(error)),
                }
            }
            Err(error) => return Some(Err(error)),
        };
        if let Some(Change { event, .. }) = self.waiting.pop_front() {
            tell(number, &event);
        }
        Some(Ok(()))
    }
}

/// The one line of the log for an event, once it is stored. It has the number that the API gives the event, so whoever
/// reads the line finds the rest there.
fn tell(number: Option<u64>, event: &AnswerEvent) {
    let Subject {
        rule, equipment, ..
    } = &event.subject;
    let answer = answer_code(&event.answer);
    info!(event = number, rule, %equipment, answer, "a fault event is stored");
}

/// Makes `event` tell what one before it, which is not going to be stored, told of.
fn tell_also(event: &mut AnswerEvent, before: &AnswerEvent) {
    event.refused += before.refused;
    event.lost.frames += before.lost.frames;
    event.lost.events += before.lost.events;
}

/// A thread that records the frames of one rule.
///
/// Dropping this tells the thread to stop and does not wait for it. What was in the queue may then be lost
/// with the process.
#[derive(Debug)]
pub struct Recording {
    /// Nothing is ever sent. The thread stops when this is dropped.
    stop: Sender<()>,
    thread: JoinHandle<Stopped>,
    monitor: Monitor,
}

impl Recording {
    /// What the rule says now, and whether its events get to the disk.
    #[must_use]
    pub fn monitor(&self) -> Monitor {
        self.monitor.clone()
    }

    /// Stops the thread and waits for it. What is in the queue is recorded first, and everything that
    /// waits is stored, which takes as long as the disk takes.
    ///
    /// Stop the scan thread before this, so that its last frame is in the queue. While it runs, this can
    /// take a second longer.
    ///
    /// When the storage fails it tries once more, also when it has just failed, and gives up. [`Stopped`] says what is
    /// lost then.
    ///
    /// # Errors
    ///
    /// [`RecorderDied`] when the thread had died of a panic.
    pub fn stop(self) -> Result<Stopped, RecorderDied> {
        drop(self.stop);
        self.thread.join().map_err(|_| RecorderDied)
    }
}

/// How a recording ended, and what is lost that no event in the file tells of.
///
/// The next session does not know of it, so this is the only place that says so. It is all zero when the
/// file tells everything.
#[must_use]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stopped {
    /// How many events could not be stored at the end, with those that had been given up before them and one
    /// of which nobody knows.
    pub unstored: u64,
    /// How many frames reached no record, because the queue was full: those after the last frame that was
    /// recorded, and those that only an unstored event tells of. A fault may have come and gone in them.
    pub frames_lost: u64,
}

/// The recording thread died of a panic, and what it had not stored is lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecorderDied;

impl fmt::Display for RecorderDied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the thread that records fault events died of a panic")
    }
}

impl Error for RecorderDied {}

/// What the thread has.
struct Worker {
    recorder: Recorder,
    frames: FrameReceiver,
    stopped: Receiver<()>,
    live: Live,
    heartbeat: Heartbeat,
    /// Whether the last try to store an event failed.
    storage_fails: bool,
    /// Whether the last try has begun: the first one after the stop that has an event to store. It waits for no pause of
    /// the store.
    has_its_last_try: bool,
    longest_wait: Duration,
}

/// What is left of the queue after a look at it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Queue {
    /// Nothing for now.
    Empty,
    /// Nothing, and the scan thread is gone, so nothing comes any more.
    Closed,
    /// Frames that there is no room for until an event is stored.
    HasMore,
}

impl Worker {
    /// Records until it is told to stop, or until the scan thread is gone and everything is stored.
    fn run(mut self) -> Stopped {
        while self.goes_on() {}
        let missing = self.recorder.changes.missing();
        let mut stopped = Stopped {
            unstored: missing.events,
            frames_lost: self.frames.status().dropped_at_end() + missing.frames,
        };
        for Change { event, .. } in &self.recorder.waiting {
            stopped.unstored += event.lost.events + 1;
            stopped.frames_lost += event.lost.frames;
        }
        stopped
    }

    /// Looks at the queue once and tries once to store an event. When there is nothing to do it waits for
    /// a frame. False when the recording is over.
    fn goes_on(&mut self) -> bool {
        self.heartbeat.mark();
        // First this and then the queue, so that nothing from before the stop is left in it.
        let is_stopping = self.stopped.try_recv() == Err(TryRecvError::Disconnected);
        let queue = self.empty_the_queue();
        let is_closed = queue == Queue::Closed;
        // Each frame is told already. That no more come is told before the disk, which can take its time.
        self.live.show(&self.recorder, is_closed);
        // The store may be free by now although the writer still leaves it alone. Without an event to store, a stop has no
        // reason to wait for it.
        let has_events = !self.recorder.waiting.is_empty();
        if is_stopping && has_events && !mem::replace(&mut self.has_its_last_try, true) {
            self.recorder.writer.pass_over_the_pause();
        }
        let stored = self.recorder.store_next();
        self.live.show(&self.recorder, is_closed);
        match stored {
            Some(Ok(())) => {
                self.storage_fails = false;
                // The next one, after a look at the queue.
                return true;
            }
            Some(Err(error)) => {
                self.live.failed(error);
                self.storage_fails = true;
                if queue == Queue::HasMore {
                    // It is emptied from now on, and the oldest events are given up for it.
                    return true;
                }
                if is_stopping || (is_closed && self.recorder.waiting.is_empty()) {
                    return false;
                }
            }
            None if is_stopping || is_closed => return false,
            None => {}
        }
        if is_closed {
            // No frame comes any more. Only the storage is waited for.
            let _ = self.stopped.recv_timeout(self.longest_wait);
        } else if let Ok(frame) = self.frames.recv_timeout(self.longest_wait) {
            self.take(frame);
        }
        true
    }

    /// Takes the frames that are there. Only when the storage fails does it take more than it can keep.
    fn empty_the_queue(&mut self) -> Queue {
        while self.storage_fails || self.recorder.waiting.len() < MOST_WAITING {
            match self.frames.try_recv() {
                Ok(frame) => self.take(frame),
                Err(TryRecvError::Empty) => return Queue::Empty,
                Err(TryRecvError::Disconnected) => return Queue::Closed,
            }
        }
        Queue::HasMore
    }

    /// Takes in a frame. It is told only after that, together with what follows from it, and it waits for no disk.
    fn take(&mut self, frame: Frame) {
        let last = Last::of(&frame);
        if let Some(change) = self.recorder.changes.take(frame) {
            self.recorder.keep(change);
        }
        self.live.took(last, &self.recorder);
    }
}

#[cfg(test)]
mod tests;
