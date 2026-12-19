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
//! The disk can be full, the file locked or no longer writable. The thread then goes on emptying the queue
//! and finding the changes, and keeps the events in their order. About once a second it tries to store the
//! oldest again, so recording resumes by itself. It keeps [`MOST_WAITING`] events at most: past that it
//! gives up the oldest, because the newest say how things stand, and the next event that is stored says
//! how many are missing [before it](crate::event::Lost::events). While the storage works, however slowly,
//! it gives up none and leaves in the queue what it cannot keep.
//!
//! One try can take five seconds when the file is locked, and longer when the disk hangs. Frames wait in
//! the queue for that time, so give it room for at least ten.

mod changes;
mod monitor;

use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::id::EquipmentId;
use kelva_runtime::frame::Frame;
use kelva_runtime::rule::FaultRule;
use kelva_runtime::sink::FrameReceiver;
use rusqlite::{Connection, OptionalExtension, params};

use self::changes::Changes;
use self::monitor::Live;
pub use self::monitor::{Monitor, Now, Status, Unknown, WriteError};
use crate::event::{AnswerEvent, Evaluated, Subject};
use crate::store::{self, StoreError};

/// How many events wait at most while the storage fails.
pub const MOST_WAITING: usize = 1000;

/// How long the thread waits for a frame before it looks at whether it is to stop, and tries again to
/// store what waits.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// Finds the changes in the frames of one rule on one piece of equipment, and stores them.
#[derive(Debug)]
pub struct Recorder {
    connection: Connection,
    changes: Changes,
    /// The events that are not stored yet, oldest first.
    waiting: VecDeque<AnswerEvent>,
    /// How many events were given up in this session.
    given_up: u64,
}

impl Recorder {
    /// Opens the file at `path` to record what `rule` says of `equipment`. The file and the table are made
    /// when they are not there.
    ///
    /// It waits for the disk, and up to five seconds for another connection. Open one recorder at a time
    /// for a rule and equipment: the numbers of two sessions would be the same.
    ///
    /// # Errors
    ///
    /// [`StoreError`], such as [`StoreError::OtherShape`] when the table is not this node's. The file is
    /// then as it was.
    pub fn open(path: &Path, rule: &FaultRule, equipment: EquipmentId) -> Result<Self, StoreError> {
        let connection = store::open_to_record(path)?;
        let subject = Subject {
            rule: store::bounded(rule.id()),
            program: rule.identity().clone(),
            equipment,
        };
        let before = last_session(&connection, &subject)?;
        let period = Duration::from_secs(rule.period().seconds());
        Ok(Self {
            changes: Changes::new(subject, before.session + 1, before.evaluated, period),
            connection,
            waiting: VecDeque::new(),
            given_up: 0,
        })
    }

    /// Starts a thread that records the frames of `frames` until it is told to stop.
    ///
    /// `frames` must be those of the rule and the equipment that this recorder was opened for: a frame
    /// does not say whose it is. `clock` is the clock that they were read at.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start a thread.
    pub fn start(self, frames: FrameReceiver, clock: Clock) -> io::Result<Recording> {
        let live = Live::new(&self.changes, frames.status(), clock);
        let monitor = live.monitor();
        let (stop, stopped) = channel();
        let worker = Worker {
            recorder: self,
            frames,
            stopped,
            live,
            storage_fails: false,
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
    fn keep(&mut self, event: AnswerEvent) {
        self.waiting.push_back(event);
        if self.waiting.len() > MOST_WAITING
            && let Some(oldest) = self.waiting.pop_front()
            && let Some(next) = self.waiting.front_mut()
        {
            self.given_up += 1;
            next.refused += oldest.refused;
            next.lost.events += oldest.lost.events + 1;
            next.lost.frames += oldest.lost.frames;
        }
    }

    /// Tries to store the oldest event that waits. `None` when none does.
    fn store_next(&mut self) -> Option<Result<(), StoreError>> {
        let stored = store::insert(&self.connection, self.waiting.front()?);
        if stored.is_ok() {
            self.waiting.pop_front();
        }
        Some(stored)
    }
}

/// What the sessions before this one leave to know.
#[derive(Default)]
struct Before {
    session: u64,
    evaluated: Evaluated,
}

/// It reads the few columns that it needs and not the event, so that one that cannot be read keeps nobody
/// from recording.
fn last_session(connection: &Connection, subject: &Subject) -> Result<Before, StoreError> {
    let time = |micros: Option<i64>| micros.and_then(store::time_from_micros);
    let found = connection
        .query_row(
            "SELECT session, last_evaluated_utc_us, not_evaluated_since_utc_us FROM faults_event \
             WHERE rule = ? AND equipment = ? ORDER BY sequence DESC LIMIT 1",
            params![subject.rule, subject.equipment.to_string()],
            |row| {
                Ok(Before {
                    // The table holds nothing below 1.
                    session: row.get::<_, i64>(0)?.unsigned_abs(),
                    evaluated: Evaluated {
                        last: time(row.get(1)?),
                        not_since: time(row.get(2)?),
                    },
                })
            },
        )
        .optional()?;
    Ok(found.unwrap_or_default())
}

/// A thread that records the frames of one rule.
///
/// Dropping this tells the thread to stop and does not wait for it. What was in the queue may then be lost
/// with the process.
#[derive(Debug)]
pub struct Recording {
    /// Nothing is ever sent. The thread stops when this is dropped.
    stop: Sender<()>,
    thread: JoinHandle<u64>,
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
    /// When the storage fails it tries once more and gives up: see [`Stopped::unstored`].
    ///
    /// # Errors
    ///
    /// [`RecorderDied`] when the thread had died of a panic.
    pub fn stop(self) -> Result<Stopped, RecorderDied> {
        drop(self.stop);
        let unstored = self.thread.join().map_err(|_| RecorderDied)?;
        Ok(Stopped { unstored })
    }
}

/// How a recording ended.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped {
    /// How many events are lost that no event in the file tells of: those that could not be stored at the
    /// end, and those that had been given up before them. The next session does not know of them.
    pub unstored: u64,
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
    /// Whether the last try to store an event failed.
    storage_fails: bool,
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
    /// Records until it is told to stop, or until the scan thread is gone and everything is stored. Gives
    /// how many events it could not store.
    fn run(mut self) -> u64 {
        loop {
            // First this and then the queue, so that nothing from before the stop is left in it.
            let is_stopping = self.stopped.try_recv() == Err(TryRecvError::Disconnected);
            let queue = self.empty_the_queue();
            let is_closed = queue == Queue::Closed;
            // Before the disk, which can take its time.
            self.live.show(&self.recorder, is_closed);
            match self.recorder.store_next() {
                Some(Ok(())) => {
                    self.storage_fails = false;
                    self.live.show(&self.recorder, is_closed);
                    // The next one, after a look at the queue.
                    continue;
                }
                Some(Err(error)) => {
                    self.live.failed(error);
                    self.storage_fails = true;
                    if queue == Queue::HasMore {
                        // It is emptied from now on, and the oldest events are given up for it.
                        continue;
                    }
                    if is_stopping {
                        break;
                    }
                }
                None if is_stopping || is_closed => break,
                None => {}
            }
            if is_closed {
                // No frame comes any more. Only the storage is waited for.
                let _ = self.stopped.recv_timeout(self.longest_wait);
            } else if let Ok(frame) = self.frames.recv_timeout(self.longest_wait) {
                self.take(frame);
            }
        }
        let waiting = &self.recorder.waiting;
        waiting.iter().map(|event| event.lost.events + 1).sum()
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

    fn take(&mut self, frame: Frame) {
        self.live.saw(&frame);
        if let Some(event) = self.recorder.changes.take(frame) {
            self.recorder.keep(event);
        }
    }
}

#[cfg(test)]
mod tests;
