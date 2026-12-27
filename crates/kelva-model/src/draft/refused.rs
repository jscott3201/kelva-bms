//! Why a step of a draft is refused.

use std::error::Error;
use std::fmt;

use kelva_base::id::DraftId;
use kelva_base::journal::{NotAnEntry, NotAppended};
use kelva_base::store::StoreError;

use super::filling::Filling;
use super::{
    DEEPEST_ROW, LARGEST_CALL, LARGEST_DRAFT, LONGEST_REASON, LONGEST_ROW, MOST_IN_A_CALL,
    MOST_IN_A_DRAFT, MOST_OPEN_OF_A_SERVICE, NotAsPublished, NotOfTheFile, State,
};
use crate::canonical;
use crate::record::FieldRefused;
use crate::revision::Unreadable;
use crate::rows::RowId;
use crate::value::LONGEST_TEXT;

/// What a draft may have only so much of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// The changes in one call: [`MOST_IN_A_CALL`].
    ChangesInACall,
    /// The bytes in one call: [`LARGEST_CALL`].
    BytesInACall,
    /// The changes in one draft: [`MOST_IN_A_DRAFT`].
    ChangesInADraft,
    /// The bytes in one draft: [`LARGEST_DRAFT`].
    BytesInADraft,
    /// The open drafts of one part of the node: [`MOST_OPEN_OF_A_SERVICE`].
    OpenOfAService,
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
            Self::OpenOfAService => MOST_OPEN_OF_A_SERVICE,
        }
    }

    pub(crate) const fn holds(self, found: usize) -> Result<(), DraftRefused> {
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
    /// The head, or the site revision that the caller has seen, could not be read. They say what a row was.
    Revision(Unreadable),
    /// The draft is stored as something that the node does not write there: somebody has altered it, or the disk has.
    /// This is the name of the column, or says in words what of all changes cannot be so.
    Altered(&'static str),
    /// There is no draft with this id.
    NoSuchDraft(DraftId),
    /// There is a draft with this id already.
    IdTaken(DraftId),
    /// The draft takes nothing any more, because this became of it.
    NotOpen(State),
    /// Only the one who fills the draft adds to it until it is whole, and nobody takes anything back. It can be discarded.
    BeingFilled(Filling),
    /// The site revisions that a rollback reverses go from a first one, 1 or later, to one that is not before it.
    NotInOrder {
        /// The number that was given for the first one.
        first: u64,
        /// The number that was given for the last one.
        last: u64,
    },
    /// Whoever fills the draft brings more than they said that they would.
    MoreThanSaid {
        /// How many changes there would be.
        would_be: usize,
        /// How many they said.
        said: usize,
    },
    /// The draft was published, and somebody has set it back in the file. It is published no second time.
    WasPublished(NotAsPublished),
    /// The node file was to publish the draft, and it is none that the node file has opened to say what it says.
    NotOfTheFile(NotOfTheFile),
    /// The draft is not as the caller has seen it.
    Moved {
        /// The revision of the draft that the caller gave.
        given: u64,
        /// The one that it has.
        present: u64,
    },
    /// The site revision with this number is not the head, so no draft has just become it.
    NotTheHead(u64),
    /// The site revision with this number is another draft already.
    IsAnotherDraft(u64),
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
    /// The lists and objects of the row stand deeper in each other than [`DEEPEST_ROW`].
    TooDeep,
    /// Somebody has published the row anew since the revision that the caller has read it in, or has removed or
    /// created it. Nobody has to lose that: read the row in the head, and make the change from it.
    RowMoved {
        /// The row.
        row: RowId,
        /// The number of the head.
        head: u64,
    },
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
        Self::Revision(error)
    }
}

impl fmt::Display for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let most = self.most();
        match self {
            Self::ChangesInACall => write!(f, "{most} changes in one call"),
            Self::BytesInACall => write!(f, "{most} bytes of keys, reasons and rows in one call"),
            Self::ChangesInADraft => write!(f, "{most} changes in one draft"),
            Self::BytesInADraft => write!(f, "{most} bytes of keys, reasons and rows in one draft"),
            Self::OpenOfAService => write!(f, "{most} open drafts of one part of the node"),
        }
    }
}

impl fmt::Display for DraftRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Journal(error) => error.fmt(f),
            Self::Entry(error) => error.fmt(f),
            Self::Revision(error) => error.fmt(f),
            Self::Altered(what) => write!(
                f,
                "the draft is not as the node has stored it: {what} is altered"
            ),
            Self::NoSuchDraft(id) => write!(f, "there is no draft {id}"),
            Self::IdTaken(id) => write!(f, "there is a draft {id} already"),
            Self::NotOpen(State::Published(revision)) => {
                write!(f, "the draft is published, as the site revision {revision}")
            }
            Self::NotOpen(state) => write!(f, "the draft is {}", state.code()),
            Self::BeingFilled(filling) => write!(
                f,
                "the draft is still being filled by {}: nobody else changes it before it is whole, but it can be discarded",
                filling.by
            ),
            Self::NotInOrder { first, last } => write!(
                f,
                "there are no site revisions {first} to {last} that could be rolled back"
            ),
            Self::MoreThanSaid { would_be, said } => write!(
                f,
                "the draft was to have {said} changes when it is whole, and would have {would_be}"
            ),
            Self::WasPublished(altered) => altered.fmt(f),
            Self::NotOfTheFile(why) => {
                f.write_str("the node file publishes only a draft of its own, and this one ")?;
                f.write_str(match why {
                    NotOfTheFile::OpenedByAnother => "was opened by somebody else",
                    NotOfTheFile::IsARollback => "takes site revisions back",
                    NotOfTheFile::NobodyCanSay => {
                        "has no entry in the node journal that says how it was opened"
                    }
                })
            }
            Self::Moved { given, present } => write!(
                f,
                "the draft was changed: this is for its revision {given}, and it has the revision {present}"
            ),
            Self::NotTheHead(revision) => {
                write!(f, "the site revision {revision} is not the head")
            }
            Self::IsAnotherDraft(revision) => {
                write!(f, "the site revision {revision} is another draft already")
            }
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
            Self::TooDeep => write!(
                f,
                "the lists and objects of a row stand at most {DEEPEST_ROW} deep in each other"
            ),
            Self::RowMoved { row, head } => write!(
                f,
                "somebody has changed the row \"{}\" of the record {} since you read it: read it in the site revision {head}",
                row.key, row.record
            ),
            Self::Nothing => f.write_str("it changes nothing"),
        }
    }
}

impl Error for DraftRefused {}

impl Error for NotAChange {}
