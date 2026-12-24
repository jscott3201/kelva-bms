//! What the rule says now, and how its recording goes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use kelva_base::clock::{Clock, Moment};
use kelva_runtime::frame::{Answer, Frame};
use kelva_runtime::sink::QueueStatus;

use super::Recorder;
use super::changes::Changes;
use crate::event::Evaluated;
use crate::store::StoreError;

/// Says what a rule says now and how its recording goes, to anyone and on any thread. Clones show the same.
///
/// It stays when the recording has ended, and then says that nothing is known.
#[derive(Clone, Debug)]
pub struct Monitor(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    state: Mutex<State>,
    /// Read straight from the queue, so it counts on when the thread is stuck on a disk.
    queue: QueueStatus,
    clock: Clock,
    /// How old the last frame may be.
    silent_after: Duration,
}

#[derive(Clone, Debug)]
struct State {
    session: Option<u64>,
    last: Option<Last>,
    evaluated: Evaluated,
    frames_refused: u64,
    events_waiting: usize,
    events_lost: u64,
    last_error: Option<WriteError>,
    file_is_gone: bool,
    has_ended: bool,
}

impl State {
    /// Takes over how `recorder` stands. The last frame and whether the recording has ended are not among it.
    fn is_that_of(&mut self, recorder: &Recorder) {
        self.session = recorder.changes.session();
        self.evaluated = recorder.changes.evaluated();
        self.frames_refused = recorder.changes.all_refused();
        self.events_waiting = recorder.waiting.len();
        self.events_lost = recorder.given_up;
        self.file_is_gone = recorder.file_is_gone;
    }
}

/// What the last frame said.
#[derive(Clone, Debug)]
pub(super) struct Last {
    answer: Answer,
    out_of_service_input: bool,
    read_at: Moment,
}

impl Last {
    pub(super) fn of(frame: &Frame) -> Self {
        Self {
            answer: frame.answer.clone(),
            out_of_service_input: frame.out_of_service_input,
            read_at: frame.read_at,
        }
    }
}

/// How a rule and its recording stand at one moment.
///
/// The answer of a frame and what follows from it come together. When [`now`](Self::now) has the time of a frame,
/// [`evaluated`](Self::evaluated), [`frames_refused`](Self::frames_refused), [`events_waiting`](Self::events_waiting) and
/// [`events_lost`](Self::events_lost) are those after that frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// Which start of the recorder this is. An event of another session says nothing about now. `None` until the recorder
    /// can read the events of the ones before.
    pub session: Option<u64>,
    /// What the rule says now.
    pub now: Now,
    /// When the rule last gave an answer.
    pub evaluated: Evaluated,
    /// How many frames were dropped since the queue was made, because it was full.
    pub frames_dropped: u64,
    /// How many frames the engine refused in this session. It is zero unless something is wrong with the
    /// rule or with the node.
    pub frames_refused: u64,
    /// How many events wait to be stored. While this is not zero the last stored event is not the last one
    /// that there is.
    pub events_waiting: usize,
    /// How many events of this session were given up, because the storage failed for too long or because they were longer than
    /// the journal takes.
    pub events_lost: u64,
    /// The last time that the storage did not take an event. It stays when the storage works again.
    pub last_error: Option<WriteError>,
    /// Whether the file or its log is no longer at its path, because it was deleted, moved or replaced. It is
    /// looked at with every frame and around every event. While this is true nothing is stored, and the last
    /// events that were stored may be missing too: those that only the log has.
    pub file_is_gone: bool,
}

/// What a rule says now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Now {
    /// The rule runs, and this is what its last frame said.
    Says {
        /// The answer, which can be that there is none.
        answer: Answer,
        /// Whether it rests on a value that the device says is out of service, and that may have been set
        /// by hand. Show it with the answer: a "clear" like this was not measured.
        out_of_service_input: bool,
        /// The civil time of that frame.
        read_at: SystemTime,
    },
    /// Nobody knows what the rule would say. It is never to be shown or counted as clear, whatever the
    /// last event says.
    Unknown(Unknown),
}

/// Why nobody knows what a rule says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unknown {
    /// No frame has come since the recorder started.
    NoFrameYet,
    /// No frame has come for three periods, or the age of the last one cannot be worked out.
    Silent {
        /// The civil time of the last frame.
        since: SystemTime,
    },
    /// The scan thread or the recording is gone.
    Ended,
}

/// An event could not be stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteError {
    /// Why.
    pub error: StoreError,
    /// The civil time at which it failed.
    pub at: SystemTime,
}

impl Monitor {
    /// How things stand now.
    #[must_use]
    pub fn status(&self) -> Status {
        let Shared {
            queue,
            clock,
            silent_after,
            ..
        } = &*self.0;
        let state = self.0.lock().clone();
        // The clock comes after the copy, so that no frame is from the future.
        let now = clock.now().monotonic();
        let now = match state.last {
            _ if state.has_ended => Now::Unknown(Unknown::Ended),
            None => Now::Unknown(Unknown::NoFrameYet),
            Some(last) => match now.checked_duration_since(last.read_at.monotonic()) {
                Some(age) if age < *silent_after => Now::Says {
                    answer: last.answer,
                    out_of_service_input: last.out_of_service_input,
                    read_at: last.read_at.civil(),
                },
                _ => Now::Unknown(Unknown::Silent {
                    since: last.read_at.civil(),
                }),
            },
        };
        Status {
            session: state.session,
            now,
            evaluated: state.evaluated,
            frames_dropped: queue.dropped(),
            frames_refused: state.frames_refused,
            events_waiting: state.events_waiting,
            events_lost: state.events_lost,
            last_error: state.last_error,
            file_is_gone: state.file_is_gone,
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Each change under the lock is one that cannot panic halfway.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The side of the thread. When it is dropped, also by a panic, the monitors say that the recording ended.
#[derive(Debug)]
pub(super) struct Live(Arc<Shared>);

impl Live {
    pub(super) fn new(changes: &Changes, queue: QueueStatus, clock: Clock) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                session: changes.session(),
                last: None,
                evaluated: changes.evaluated(),
                frames_refused: 0,
                events_waiting: 0,
                events_lost: 0,
                last_error: None,
                file_is_gone: false,
                has_ended: false,
            }),
            queue,
            clock,
            silent_after: changes.period() * 3,
        }))
    }

    pub(super) fn monitor(&self) -> Monitor {
        Monitor(Arc::clone(&self.0))
    }

    /// Tells of a frame that `recorder` has taken in: what it says and what follows from it, at the same moment.
    pub(super) fn took(&self, last: Last, recorder: &Recorder) {
        let mut state = self.0.lock();
        state.last = Some(last);
        state.is_that_of(recorder);
    }

    /// Tells how `recorder` stands after a look at the queue or a try to store, and whether no frame comes any more.
    pub(super) fn show(&self, recorder: &Recorder, is_closed: bool) {
        let mut state = self.0.lock();
        state.is_that_of(recorder);
        state.has_ended = is_closed;
    }

    pub(super) fn failed(&self, error: StoreError) {
        let at = self.0.clock.now().civil();
        self.0.lock().last_error = Some(WriteError { error, at });
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.0.lock().has_ended = true;
    }
}
