//! Why a start has no head to run by, and what a person does about it.
//!
//! # The way out
//!
//! What a refusal advises is what the next start would find. When that one gets out by itself, the advice is to start the
//! node again, and what was in the way does not matter. **A copy of the store comes last.** It has neither the journal nor
//! the commands since it was made, so a value could stay on the equipment that nobody knows of. It is named only where no
//! start gets out, or where the words do not tell, and then after another start.

use std::error::Error;
use std::fmt;

use kelva_base::journal::NotAppended;
use kelva_base::store::{ChangeError, StoreError};
use kelva_model::draft::filling::NotFilled;
use kelva_model::draft::{Bound, DraftRefused, NotAChange};
use kelva_model::plan::PlanRefused;
use kelva_model::publish::{NotAPublisher, Refused};
use kelva_model::revision::{NotPublished, Unreadable};
use kelva_model::rows::HeadNotRead;

use crate::configuration::NotWanted;

/// Ends an advice with the copy of the store, and with what it costs.
macro_rules! or_a_copy {
    ($before:literal) => {
        concat!(
            $before,
            "put back a copy of the store. Everything since that copy is lost then, also which values the node has on the \
             equipment, so look for those first and release them on the device. The guide has the steps, under \"Put back a \
             copy of the store\""
        )
    };
}

/// The next start does all of it anew, whatever was in the way.
const AGAIN: &str = "Close every other program that has the store open, and start the node again, which begins anew";
const MAKE_ROOM: &str = "Make room on the disk, and start the node again";
const LET_IT_WRITE: &str = "Let the user that runs the node write to the store, to the files beside it and to their folder, \
     and start the node again";
const BACK_IN_PLACE: &str = "Put the store and the files beside it back to where they were, and only then start the node \
     again: where there is no store it begins with an empty one";
/// Nothing can be published, and nothing has to be when the file says what the head does.
const FORMER_FILE: &str = "Put the node file back as it was when the node ran last, and start the node again: then it has \
     nothing to publish, and runs";
const IF_IT_COMES_BACK: &str = or_a_copy!(
    "Start the node again. Only if it says the same again, the disk fails or the store is damaged: "
);
const OF_ANOTHER_NODE: &str = or_a_copy!(
    "Start the version of the node that has written the store. Only if none has, somebody has changed it: "
);
const NO_START_GETS_OUT: &str = or_a_copy!("Starting the node again does not help: ");

/// Why a start does not make the head say what the node file does, and so does not run the node.
///
/// Each says what is wrong, where, and what a person does. None shows a name or a reason that somebody has written, because
/// this goes into the log.
#[derive(Debug)]
pub enum NoHead {
    /// The head cannot be read, or is not as it was published. Nothing was changed.
    NotRead(HeadNotRead),
    /// The rows of the file and of the head do not make a site that this node can run. Nothing was changed.
    NotWanted {
        /// Everything that is in the way.
        why: NotWanted,
        /// Why the time zone of the file does not take the place of that of the site, when that one is in the way.
        zone_stays: Option<String>,
    },
    /// The store cannot be opened to write to it.
    NotOpened(NotAPublisher),
    /// The open drafts that earlier starts have left are still there, or nobody knows whether they are.
    NotDiscarded(ChangeError<DraftRefused>),
    /// The operating system gives no random numbers for the id of a draft.
    NoId,
    /// The draft is not filled.
    NotFilled(NotFilled),
    /// The draft or the head is not what this start has left or found there. Nothing is published.
    NotAsWorkedOut,
    /// The draft is not published, or [nobody knows](Refused::NotKnown) whether it is.
    NotPublished(Box<Refused>),
    /// The draft is published, on a head that somebody else has published after this start had held the two against each
    /// other. So nobody has looked at what the site says now.
    NotAlone,
}

impl fmt::Display for NoHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const TOO_MANY: DraftRefused = DraftRefused::TooMuch(Bound::OpenOfAService);
        let (what, why, way_out): (&str, &dyn fmt::Display, &str) = match self {
            Self::NotRead(why) => (
                "the site configuration in the store cannot be read",
                why,
                of_the_head(why),
            ),
            Self::NotOpened(why) => (
                "the store cannot be opened for the site of the node file",
                why,
                match why {
                    NotAPublisher::Store(why) => of_the_store(why),
                    NotAPublisher::Count(_) | NotAPublisher::Name(_) => FORMER_FILE,
                },
            ),
            Self::NotDiscarded(ChangeError::NotStored(TOO_MANY)) => {
                return write!(
                    f,
                    "the store has more open drafts of the node file than the starts of a node can leave: {TOO_MANY}. \
                     Somebody has changed the store. {NO_START_GETS_OUT}"
                );
            }
            Self::NotDiscarded(why) => (
                "the drafts that earlier starts have left in the store cannot be discarded",
                why,
                of_a_change(why),
            ),
            // What is left of the draft goes with the next start, so nobody has to look at it.
            Self::NotFilled(NotFilled { why, .. }) => (
                "the store does not take the site of the node file",
                why,
                of_a_change(why),
            ),
            // This can also be that nobody knows whether it is published. The next start goes by what the store has.
            Self::NotPublished(why) => (
                "the start cannot publish the site of the node file",
                why,
                of_the_publication(why),
            ),
            Self::NotWanted { why, zone_stays } => {
                write!(
                    f,
                    "the node cannot run the site that the node file and the store make together, and nothing was changed. \
                     If something that a row names is not there, put it back into the node file. If the store has something \
                     that this node does not know, there is another way. {OF_ANOTHER_NODE}. This is wrong:\n{why}"
                )?;
                return match zone_stays {
                    Some(why) => write!(
                        f,
                        "\nThe site keeps its time zone, and the one of the node file is not used: {why}"
                    ),
                    None => Ok(()),
                };
            }
            Self::NoId => {
                return f.write_str(
                    "the operating system gives no random numbers for the id of a draft, so the site of the node file is \
                     not published. Start the node again, and the machine if that does not help",
                );
            }
            Self::NotAsWorkedOut => {
                return write!(
                    f,
                    "somebody else has changed the site configuration in the store while the node started, so the site of \
                     the node file is not published. {AGAIN}"
                );
            }
            Self::NotAlone => {
                return write!(
                    f,
                    "the site of the node file is published, and somebody else has published another change just before it, \
                     so this start has not looked at what the site is now. {AGAIN}"
                );
            }
        };
        write!(f, "{what}: {why}. {way_out}")
    }
}

/// The way out of an error of the store itself, wherever it comes up.
fn of_the_store(why: &StoreError) -> &'static str {
    match why {
        StoreError::Busy | StoreError::HeldTooLong(_) => AGAIN,
        StoreError::Full => MAKE_ROOM,
        StoreError::ReadOnly => LET_IT_WRITE,
        StoreError::Gone => BACK_IN_PLACE,
        StoreError::NotOpen(why) | StoreError::NoGeneration(why) => of_the_store(why),
        StoreError::OtherProgram | StoreError::OtherShape(_) | StoreError::NoTable => {
            OF_ANOTHER_NODE
        }
        StoreError::Setting(_)
        | StoreError::TooMuch
        | StoreError::Replaced
        | StoreError::Sqlite(_) => IF_IT_COMES_BACK,
    }
}

/// Every start reads the head before anything else, so the next one finds the same there.
fn of_the_head(why: &HeadNotRead) -> &'static str {
    match why {
        HeadNotRead::Unreadable(Unreadable::Store(why)) => of_the_store(why),
        HeadNotRead::Unreadable(Unreadable::NeverPublished(_) | Unreadable::Altered { .. }) => {
            NO_START_GETS_OUT
        }
        HeadNotRead::OutsideItsSection { .. } | HeadNotRead::TooLarge { .. } => OF_ANOTHER_NODE,
    }
}

/// The same in a step that writes. It can be about a revision that the next start does not look at.
fn of_a_revision(why: &Unreadable) -> &'static str {
    match why {
        Unreadable::Store(why) => of_the_store(why),
        Unreadable::NeverPublished(_) | Unreadable::Altered { .. } => IF_IT_COMES_BACK,
    }
}

/// Every start writes an entry, so none gets past a journal that takes none.
fn of_the_journal(why: &NotAppended) -> &'static str {
    match why {
        NotAppended::Store(why) => of_the_store(why),
        NotAppended::NoNumberLeft | NotAppended::LastIsDamaged => NO_START_GETS_OUT,
    }
}

fn of_a_change(why: &ChangeError<DraftRefused>) -> &'static str {
    match why {
        ChangeError::NotStored(why) => of_a_draft(why),
        ChangeError::NotKnown(why) => of_the_store(why),
    }
}

/// The next start discards the draft of this one and fills a new one. So nothing matters that is wrong with the draft, and
/// only what is wrong with every draft of this file does.
fn of_a_draft(why: &DraftRefused) -> &'static str {
    match why {
        DraftRefused::Store(why) => of_the_store(why),
        DraftRefused::Journal(why) => of_the_journal(why),
        DraftRefused::Revision(why) => of_a_revision(why),
        DraftRefused::Altered(_)
        | DraftRefused::NoSuchDraft(_)
        | DraftRefused::IdTaken(_)
        | DraftRefused::NotOpen(_)
        | DraftRefused::BeingFilled(_)
        | DraftRefused::WasPublished(_)
        | DraftRefused::NotOfTheFile(_)
        | DraftRefused::Moved { .. }
        | DraftRefused::NotTheHead(_)
        | DraftRefused::NoSuchChange(_)
        | DraftRefused::LaterChange { .. }
        | DraftRefused::Change {
            why: NotAChange::RowMoved { .. } | NotAChange::Nothing,
            ..
        } => AGAIN,
        DraftRefused::Entry(_)
        | DraftRefused::NotInOrder { .. }
        | DraftRefused::MoreThanSaid { .. }
        | DraftRefused::IsAnotherDraft(_)
        | DraftRefused::Title
        | DraftRefused::TooMuch(_)
        | DraftRefused::Change { .. } => FORMER_FILE,
    }
}

fn of_the_publication(why: &Refused) -> &'static str {
    match why {
        Refused::Busy(_)
        | Refused::KeepsMoving
        | Refused::NotReady(_)
        | Refused::Plan(
            PlanRefused::OtherHead(_)
            | PlanRefused::OtherChanges
            | PlanRefused::OtherClasses
            | PlanRefused::SameRows { .. }
            | PlanRefused::HeadsTooLarge { .. }
            | PlanRefused::NothingToChange,
        )
        | Refused::Revision(NotPublished::HeadMoved { .. }) => AGAIN,
        Refused::Plan(
            PlanRefused::NotValid { .. }
            | PlanRefused::Content { .. }
            | PlanRefused::TooLarge { .. }
            | PlanRefused::HeadTooLarge { .. },
        )
        | Refused::Revision(
            NotPublished::NotOneLine(_)
            | NotPublished::TooManyPins
            | NotPublished::SectionTwice(_)
            | NotPublished::OtherContent(_),
        )
        | Refused::WhichNodeFile => FORMER_FILE,
        Refused::Plan(PlanRefused::Draft(why)) | Refused::Draft(why) => of_a_draft(why),
        Refused::Plan(PlanRefused::Unreadable(why))
        | Refused::Revision(NotPublished::Unreadable(why)) => of_a_revision(why),
        Refused::Journal(why) => of_the_journal(why),
        Refused::NotKnown(why) => of_the_store(why),
    }
}

impl Error for NoHead {}
