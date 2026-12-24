//! Whether the events reach the disk, and whether those that can be read are all.

use std::borrow::Cow;

use kelva_faults::recorder::Status;
use kelva_faults::store::StoreError;
use schemars::JsonSchema;
use serde::Serialize;

use super::Utc;
use super::fault::RuleAnswer;
use crate::problem::other_table;

/// Whether the events got into the store since the start of the node, and whether the store can be read. Unless
/// it is `all_stored`, a fault may have come and gone that no event tells of. The same holds for a rule whose `now` is
/// `unknown` with the code `ended`, also when this is `all_stored`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum EventLog {
    /// Every event that was found since the start of the node was stored. It does not say that each of them can be read.
    /// One that cannot is told where it is met: by an `unreadable_event` on a stream, and in the list by
    /// `ends_before_unreadable`. What is missing from before the start stands in `missing_before` of the events. While the
    /// recording of a rule has ended, nobody finds an event of it, and `now` of the rule says so.
    AllStored,
    /// Events are missing in the store, or may be. The numbers are those of all rules together since the start
    /// of the node.
    NotAllStored {
        /// How many events wait to be stored. They come once they are.
        events_waiting: u64,
        /// How many events were given up because they could not be stored. They never come.
        events_lost: u64,
        /// How many times a rule ran and nobody took down what it said.
        frames_dropped: u64,
        /// Whether the file of the events is no longer at its place, because it was deleted, moved or
        /// replaced. No event is stored then, and those that can be read are from before.
        file_is_gone: bool,
    },
    /// The store cannot be read, and nobody knows whether there are new events. They all come when it can be
    /// read again.
    Unavailable {
        #[serde(flatten)]
        trouble: StoreTrouble,
    },
}

impl EventLog {
    /// How it stands by what was wrong with the store at the last question, if anything, and by how the
    /// recordings of the rules go.
    pub(crate) fn new(trouble: Option<StoreTrouble>, rules: &[RuleAnswer]) -> Self {
        if let Some(trouble) = trouble {
            return Self::Unavailable { trouble };
        }
        let all = || rules.iter().map(RuleAnswer::recording);
        let events_waiting = all().map(|recording| recording.events_waiting).sum();
        let events_lost = all().map(|recording| recording.events_lost).sum();
        let frames_dropped = all().map(|recording| recording.frames_dropped).sum();
        let file_is_gone = all().any(|recording| recording.file_is_gone);
        if events_waiting == 0 && events_lost == 0 && frames_dropped == 0 && !file_is_gone {
            return Self::AllStored;
        }
        Self::NotAllStored {
            events_waiting,
            events_lost,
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
    /// How many events were given up since the start of the node.
    events_lost: u64,
    /// How many times the rule ran and nobody took down what it said.
    frames_dropped: u64,
    /// How many times the engine refused to run the program since the start of the node.
    frames_refused: u64,
    /// Whether the file of the events is no longer at its place. Nothing is stored then.
    file_is_gone: bool,
    /// The last time that an event could not be stored. It stays when storing works again.
    last_error: Option<RecordingError>,
}

/// An event could not be stored.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct RecordingError {
    #[serde(flatten)]
    trouble: StoreTrouble,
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
                trouble: (&failed.error).into(),
                at: Utc(failed.at),
            }),
        }
    }
}

/// What is wrong with the store of the events. Its two fields stand in the answer that has it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct StoreTrouble {
    cause: StoreCause,
    /// The table of the store that is not as this version of the node makes it. Null when that is not why.
    table: Option<&'static str>,
}

/// What is wrong with the store of the events.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "StoreTrouble")]
#[serde(rename_all = "snake_case")]
pub(crate) enum StoreCause {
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

impl From<StoreCause> for StoreTrouble {
    fn from(cause: StoreCause) -> Self {
        Self { cause, table: None }
    }
}

impl From<&StoreError> for StoreTrouble {
    fn from(error: &StoreError) -> Self {
        let cause = match error {
            StoreError::Busy => StoreCause::Busy,
            StoreError::Full => StoreCause::DiskFull,
            StoreError::ReadOnly => StoreCause::ReadOnly,
            StoreError::Gone => StoreCause::Gone,
            StoreError::OtherShape(table) => {
                return Self {
                    cause: StoreCause::WrongFile,
                    table: Some(table),
                };
            }
            StoreError::OtherProgram | StoreError::NoTable => StoreCause::WrongFile,
            StoreError::NotOpen(why) | StoreError::NoGeneration(why) => return Self::from(&**why),
            StoreError::HeldTooLong(_) => StoreCause::TookTooLong,
            // The words of SQLite can hold a path or a statement, so they do not leave the node.
            StoreError::Setting(_)
            | StoreError::TooMuch
            | StoreError::Replaced
            | StoreError::Unreadable { .. }
            | StoreError::Sqlite(_) => StoreCause::Failed,
        };
        cause.into()
    }
}

impl StoreTrouble {
    /// What it is, in a sentence for a person.
    pub(crate) fn words(self) -> Cow<'static, str> {
        let words = match (self.cause, self.table) {
            (_, Some(table)) => return other_table(table).into(),
            (StoreCause::Busy, _) => "Something else keeps the file of the events busy.",
            (StoreCause::DiskFull, _) => "The disk with the events is full.",
            (StoreCause::ReadOnly, _) => "The file of the events may not be written to.",
            (StoreCause::Gone, _) => "The file of the events is no longer at its place.",
            (StoreCause::WrongFile, _) => {
                "The file of the events is not one of this version of the node."
            }
            (StoreCause::TookTooLong, _) => "The store of the events did not answer in time.",
            (StoreCause::Failed, _) => "The store of the events failed.",
        };
        words.into()
    }
}
