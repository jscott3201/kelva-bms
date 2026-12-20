//! Whether the events reach the disk, and whether those that can be read are all.

use kelva_faults::recorder::Status;
use kelva_faults::store::StoreError;
use schemars::JsonSchema;
use serde::Serialize;

use super::Utc;
use super::fault::RuleAnswer;

/// Whether the events here are all that there are. Unless it is `complete`, a fault may have come and gone
/// that no event here tells of.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum EventLog {
    /// Every event since the start of the node was stored, and the node knows of none that it cannot read. It
    /// reads them over and over, 100 a second, so one that has just gone bad on the disk can be unknown still.
    /// What is missing from before the start stands in `missing_before` of the events.
    Complete,
    /// The store can be read, and events are missing in it, or may be. The numbers are those of all rules
    /// together since the start of the node.
    Incomplete {
        /// How many events wait to be stored. They come once they are.
        events_waiting: u64,
        /// How many events were given up because they could not be stored. They never come.
        events_lost: u64,
        /// How many events are there and cannot be read, as far as the node knows.
        events_unreadable: u64,
        /// How many times a rule ran and nobody took down what it said.
        frames_dropped: u64,
        /// Whether the file of the events is no longer at its place, because it was deleted, moved or
        /// replaced. No event is stored then, and those that can be read are from before.
        file_is_gone: bool,
    },
    /// The store cannot be read, and nobody knows whether there are new events. They all come when it can be
    /// read again.
    Unavailable { cause: StoreTrouble },
}

impl EventLog {
    /// How it stands by what was wrong with the store at the last question, if anything, by how many events are
    /// known to be unreadable, and by how the recordings of the rules go.
    pub(crate) fn new(
        trouble: Option<StoreTrouble>,
        events_unreadable: u64,
        rules: &[RuleAnswer],
    ) -> Self {
        if let Some(cause) = trouble {
            return Self::Unavailable { cause };
        }
        let all = || rules.iter().map(RuleAnswer::recording);
        let events_waiting: u64 = all().map(|recording| recording.events_waiting).sum();
        let events_lost: u64 = all().map(|recording| recording.events_lost).sum();
        let frames_dropped = all().map(|recording| recording.frames_dropped).sum();
        let file_is_gone = all().any(|recording| recording.file_is_gone);
        let events_missing = events_waiting + events_lost + events_unreadable;
        if events_missing == 0 && frames_dropped == 0 && !file_is_gone {
            return Self::Complete;
        }
        Self::Incomplete {
            events_waiting,
            events_lost,
            events_unreadable,
            frames_dropped,
            file_is_gone,
        }
    }
}

/// Whether the events of a rule reach the disk. `event_log` says the same of all rules together.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "Recording")]
pub(crate) struct RecordingAnswer {
    /// How many events wait to be stored.
    events_waiting: u64,
    /// How many events of this session were given up.
    events_lost: u64,
    /// How many times the rule ran and nobody took down what it said.
    frames_dropped: u64,
    /// How many times the engine refused to run the program in this session.
    frames_refused: u64,
    /// Whether the file of the events is no longer at its place. Nothing is stored then.
    file_is_gone: bool,
    /// The last time that an event could not be stored. It stays when storing works again.
    last_error: Option<RecordingError>,
}

/// An event could not be stored.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct RecordingError {
    cause: StoreTrouble,
    at: Utc,
}

impl From<&Status> for RecordingAnswer {
    fn from(status: &Status) -> Self {
        Self {
            events_waiting: u64::try_from(status.events_waiting).unwrap_or(u64::MAX),
            events_lost: status.events_lost,
            frames_dropped: status.frames_dropped,
            frames_refused: status.frames_refused,
            file_is_gone: status.file_is_gone,
            last_error: status.last_error.as_ref().map(|failed| RecordingError {
                cause: (&failed.error).into(),
                at: Utc(failed.at),
            }),
        }
    }
}

/// What is wrong with the store of the events.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StoreTrouble {
    /// Something else keeps the file busy.
    Busy,
    DiskFull,
    ReadOnly,
    /// The file was deleted, moved or replaced.
    Gone,
    /// The file is not one of this version of the node.
    WrongFile,
    /// It did not answer in time.
    TookTooLong,
    Failed,
}

impl From<&StoreError> for StoreTrouble {
    fn from(error: &StoreError) -> Self {
        match error {
            StoreError::Busy => Self::Busy,
            StoreError::Full => Self::DiskFull,
            StoreError::ReadOnly => Self::ReadOnly,
            StoreError::Gone => Self::Gone,
            StoreError::OtherShape | StoreError::NoTable => Self::WrongFile,
            // The words of SQLite can hold a path or a statement, so they do not leave the node.
            StoreError::Setting(_) | StoreError::Unreadable { .. } | StoreError::Sqlite(_) => {
                Self::Failed
            }
        }
    }
}
