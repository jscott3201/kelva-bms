//! Why a step of a draft is refused.

use std::error::Error;
use std::fmt;

use kelva_base::id::DraftId;
use kelva_base::journal::{NotAnEntry, NotAppended};
use kelva_base::store::StoreError;

use super::{
    LARGEST_CALL, LARGEST_DRAFT, LONGEST_REASON, LONGEST_ROW, MOST_IN_A_CALL, MOST_IN_A_DRAFT,
    State,
};
use crate::canonical;
use crate::record::FieldRefused;
use crate::revision::Unreadable;
use crate::value::LONGEST_TEXT;

/// What a draft may have only so much of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// The changes in one call: [`MOST_IN_A_CALL`].
    ChangesInACall,
    /// The bytes of the rows in one call: [`LARGEST_CALL`].
    BytesInACall,
    /// The changes in one draft: [`MOST_IN_A_DRAFT`].
    ChangesInADraft,
    /// The bytes of the rows in one draft: [`LARGEST_DRAFT`].
    BytesInADraft,
}

impl Bound {
    /// How much there may be.
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::ChangesInACall => MOST_IN_A_CALL,
            Self::BytesInACall => LARGEST_CALL,
            Self::ChangesInADraft => MOST_IN_A_DRAFT,
            Self::BytesInADraft => LARGEST_DRAFT,
        }
    }

    pub(super) const fn holds(self, found: usize) -> Result<(), DraftRefused> {
        if found > self.most() {
            return Err(DraftRefused::TooMuch(self));
        }
        Ok(())
    }
}

/// Why a step of a draft was not taken, or a draft not read. Nothing of the step is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftRefused {
    /// The node store itself.
    Store(StoreError),
    /// The journal did not take the entry of the step.
    Journal(NotAppended),
    /// There is no entry for the step.
    Entry(NotAnEntry),
    /// The head could not be read, which says what a row was.
    Head(Unreadable),
    /// A row of the draft is stored as something that the node does not write, or the rows have more values together
    /// than one document.
    Rows(canonical::Refused),
    /// There is no draft with this id.
    NoSuchDraft(DraftId),
    /// There is a draft with this id already.
    IdTaken(DraftId),
    /// The draft takes nothing any more, because this became of it.
    NotOpen(State),
    /// The draft is not as the caller has seen it.
    Moved {
        /// The revision of the draft that the caller gave.
        given: u64,
        /// The one that it has.
        present: u64,
    },
    /// The title is not one line of at most [`LONGEST_TEXT`] bytes with something in it that can be seen.
    Title,
    /// There would be more than this.
    TooMuch(Bound),
    /// One of the changes cannot be drafted.
    Change {
        /// Which one, counted from 0.
        at: usize,
        /// Why.
        why: NotAChange,
    },
    /// The draft has no change with this number that counts.
    NoSuchChange(u64),
    /// A later change of the same row counts, and has the whole row.
    LaterChange {
        /// The change that was to be taken back.
        change: u64,
        /// The last one of its row.
        later: u64,
    },
}

/// Why something is not a change that a draft can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotAChange {
    /// There is no record with this name. It is cut after 64 characters, with those that cannot be seen spelled out.
    NoSuchRecord(String),
    /// What the row is found by is not one line of at most [`LONGEST_TEXT`] bytes with something that can be seen.
    Key,
    /// The reason is not one line of at most [`LONGEST_REASON`] bytes with something that can be seen.
    Reason,
    /// The record has no such field, or it is in no revision.
    Field(FieldRefused),
    /// The row has no canonical text.
    Form(canonical::Refused),
    /// The row has more than [`LONGEST_ROW`] bytes.
    TooLong,
    /// The row is so already.
    Nothing,
}

impl From<StoreError> for DraftRefused {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<NotAppended> for DraftRefused {
    fn from(error: NotAppended) -> Self {
        Self::Journal(error)
    }
}

impl From<NotAnEntry> for DraftRefused {
    fn from(error: NotAnEntry) -> Self {
        Self::Entry(error)
    }
}

impl From<Unreadable> for DraftRefused {
    fn from(error: Unreadable) -> Self {
        Self::Head(error)
    }
}

impl From<canonical::Refused> for DraftRefused {
    fn from(refused: canonical::Refused) -> Self {
        Self::Rows(refused)
    }
}

impl fmt::Display for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let most = self.most();
        match self {
            Self::ChangesInACall => write!(f, "{most} changes in one call"),
            Self::BytesInACall => write!(f, "{most} bytes of rows in one call"),
            Self::ChangesInADraft => write!(f, "{most} changes in one draft"),
            Self::BytesInADraft => write!(f, "{most} bytes of rows in one draft"),
        }
    }
}

impl fmt::Display for DraftRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Journal(error) => error.fmt(f),
            Self::Entry(error) => error.fmt(f),
            Self::Head(error) => error.fmt(f),
            Self::Rows(refused) => write!(f, "the rows of the draft cannot be read: {refused}"),
            Self::NoSuchDraft(id) => write!(f, "there is no draft {id}"),
            Self::IdTaken(id) => write!(f, "there is a draft {id} already"),
            Self::NotOpen(State::Published(revision)) => {
                write!(f, "the draft is published, as the site revision {revision}")
            }
            Self::NotOpen(state) => write!(f, "the draft is {}", state.code()),
            Self::Moved { given, present } => write!(
                f,
                "the draft was changed: this is for its revision {given}, and it has the revision {present}"
            ),
            Self::Title => write!(
                f,
                "the title of a draft is one line of 1 to {LONGEST_TEXT} bytes that can be read"
            ),
            Self::TooMuch(bound) => write!(f, "there are at most {bound}"),
            Self::Change { at, why } => write!(f, "the change {at}, counted from 0: {why}"),
            Self::NoSuchChange(ordinal) => {
                write!(f, "the draft has no change {ordinal} that counts")
            }
            Self::LaterChange { change, later } => write!(
                f,
                "take back the change {later} first: it was made after the change {change} and is of the same row"
            ),
        }
    }
}

impl fmt::Display for NotAChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchRecord(record) => {
                write!(f, "there is no record with the name \"{record}\"")
            }
            Self::Key => write!(
                f,
                "a row is found by one line of 1 to {LONGEST_TEXT} bytes that can be read"
            ),
            Self::Reason => write!(
                f,
                "a reason is one line of 1 to {LONGEST_REASON} bytes that can be read"
            ),
            Self::Field(refused) => refused.fmt(f),
            Self::Form(refused) => refused.fmt(f),
            Self::TooLong => write!(f, "a row has at most {LONGEST_ROW} bytes"),
            Self::Nothing => f.write_str("it changes nothing"),
        }
    }
}

impl Error for DraftRefused {}

impl Error for NotAChange {}
