//! What the rule says now, and how its recording goes.

use std::sync::Arc;
use std::time::SystemTime;

use kelva_base::clock::Moment;
use kelva_runtime::frame::{Answer, Frame};

use super::backlog::Shared;
use crate::event::Evaluated;
use crate::store::StoreError;

/// Says what a rule says now and how its recording goes, to anyone and on any thread. Clones show the same.
///
/// It is the same for every recorder that comes after the first. Between two of them, and when the recording has ended, it
/// says that nothing is known.
#[derive(Clone, Debug)]
pub struct Monitor(pub(super) Arc<Shared>);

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
    /// Which start of the recorder this is, also of one that has taken the place of another while the node runs. An event of
    /// another session says nothing about now. `None` until the recorder can read the events of the ones before.
    pub session: Option<u64>,
    /// What the rule says now.
    pub now: Now,
    /// When the rule last gave an answer.
    pub evaluated: Evaluated,
    /// How many frames were dropped since the queue was made, because it was full.
    pub frames_dropped: u64,
    /// How many frames the engine refused since the node started. It is zero unless something is wrong with the
    /// rule or with the node.
    pub frames_refused: u64,
    /// How many events wait to be stored. While this is not zero the last stored event is not the last one
    /// that there is.
    pub events_waiting: usize,
    /// How many events were given up since the node started, because the storage failed for too long or because they were
    /// longer than the journal takes. One that was lost in a panic of the recorder is among them once another one runs.
    pub events_lost: u64,
    /// Whether a try to store an event, or to read the ones of the sessions before, has failed. It stays until an event is
    /// stored or none waits, also when another recorder takes over.
    pub storage_fails: bool,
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
    /// The scan thread is gone, or no recorder runs. Another one can take its place.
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
            turns,
            queue,
            clock,
            silent_after,
            ..
        } = &*self.0;
        let held = turns.lock();
        let has_ended = held.is_closed || held.by.is_none_or(|by| turns.is_over(by));
        let last = held.last.clone();
        let mut status = Status {
            session: held.changes.session(),
            now: Now::Unknown(Unknown::Ended),
            evaluated: held.changes.evaluated(),
            frames_dropped: queue.dropped(),
            frames_refused: held.changes.all_refused(),
            events_waiting: held.waiting.len(),
            events_lost: held.given_up,
            storage_fails: held.has_failed,
            last_error: held.last_error.clone(),
            file_is_gone: held.file_is_gone,
        };
        drop(held);
        // The clock comes after the copy, so that no frame is from the future.
        let now = clock.now().monotonic();
        status.now = match last {
            _ if has_ended => Now::Unknown(Unknown::Ended),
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
        status
    }
}
