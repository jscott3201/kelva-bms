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
use kelva_model::revision::{NotPublished, Part, Unreadable};
use kelva_model::rows::HeadNotRead;

use super::asking::ZoneStays;
use crate::configuration::NotWanted;

/// Ends an advice with the copy of the store, and with what it costs. The values on the equipment come before it: with the
/// copy in place nobody knows of them.
macro_rules! or_a_copy {
    ($before:literal) => {
        concat!(
            $before,
            "look first for the values that the node has on the equipment, and release them on the device. Then put back a \
             copy of the store. Everything since that copy is lost then, also the record of those values. The guide has the \
             steps, under \"Put back a copy of the store\""
        )
    };
}

/// The next start does all of it anew, whatever was in the way.
const AGAIN: &str = "Close every other program that has the store open, and start the node again, which begins anew";
const MAKE_ROOM: &str = "Make room on the disk, and start the node again";
const LET_IT_WRITE: &str = "Let the user that runs the node write to the store, to the files beside it and to their folder, \
     and start the node again. If the file system has become read-only by itself, the disk fails";
const BACK_IN_PLACE: &str = or_a_copy!(
    "Put the store and the files beside it back to where they were, and only then start the node again. A store without the \
     log beside it counts as none: what was stored last is missing, or everything. Where there is none, the node begins \
     with an empty one. Only if the files are gone for good: "
);
/// The way of [`AGAIN`] first, because most of these come up as well when somebody else has published something while the
/// node started, and nothing tells which it was. After that nothing can be published, and with the former file nothing has
/// to be.
const FORMER_FILE: &str = "Close every other program that has the store open, and start the node again. Only if it says the \
     same again, this node file cannot be published in this store: put back the one with which the node ran last, or, if \
     nobody has it any more, take back what was changed in it since. If the node ran last in another version, start that \
     one. If none has ever run with this store, name a new one as `path` in `[store]`";
const IF_IT_COMES_BACK: &str = or_a_copy!(
    "Start the node again. If it says the same again, see that the user that runs the node may read and write the store, the \
     files beside it and their folder. Only if that does not help either, the disk fails or the store is damaged: "
);
/// Never with a copy: whoever puts that at the path overwrites the database of the other program.
const OF_ANOTHER_PROGRAM: &str = "Look first at `path` in `[store]` of the node file. If that is not where the store of the \
     node is, put the path right, and start the node again. Put nothing over the file that is there. If the path is right, \
     somebody has put that file in the place of the store: move it away, and put the store and the files beside it back \
     before you start the node";
const OF_ANOTHER_NODE: &str = or_a_copy!(
    "Start the version of the node that has written the store. Only if none has, somebody has changed it: "
);
const NO_START_GETS_OUT: &str = or_a_copy!("Starting the node again does not help: ");
/// The former file first, because the building has its node again with it at once. Before it come the cases in which it is the
/// wrong one as it is: there is none, or it gives back an authority that the change takes away.
//
// The allow list, the level table and the commands per minute stand in the node file alone (`node/file_authority.rs`), so they
// can be changed in this store too. Whoever moves one of them into a site revision changes these words. And the node "goes
// on": whoever waits in the log for the line `the node runs` would take a refusal with these words for it.
const NO_MORE_CHANGES: &str = or_a_copy!(
    "If no node has ever run with this store, name a new one as `path` in `[store]`. If nobody has the node file any more \
     with which the node ran last, take back what was changed in it since. If the node ran last in another version, start \
     that one. If the change was to keep the node from writing to a point, or from writing some values to it, take the \
     point out of the `allow_list` of the file that you start the node with, before you start it. The allow list and the \
     levels can still be changed. Put back the node file with which the node ran last. With it the node goes on as before, \
     but nothing of the site can be changed in this store any more. Before something has to be changed: "
);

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
        zone_stays: Option<ZoneStays>,
    },
    /// The site keeps its time zone, because the node file names none, and this node cannot run by that one. Something else
    /// can be wrong too. Nothing was changed.
    NoZone(NotWanted),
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
    /// The head that the node is to run by is another one than this start has worked out or published.
    NotTheSame,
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
                f.write_str(
                    "the node cannot run the site that the node file and the store make together, and nothing was changed. ",
                )?;
                // The answer can come in time then, and the zone of the file takes the place of its own.
                if matches!(zone_stays, Some(ZoneStays::NoAnswer(_))) {
                    f.write_str(
                        "Start the node again, which asks again who has set the time zone of the site. Only if it says the \
                         same again: ",
                    )?;
                }
                write!(
                    f,
                    "If something that a row names is not there, put it back into the node file. If the store has something \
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
            // Nobody has asked who has set that of the site. When it was somebody else, the next start says so.
            Self::NoZone(why) => {
                return write!(
                    f,
                    "this node cannot use the time zone that the site has in the store, the node file names none, and nothing \
                     was changed. Name the time zone of the site in the node file, as `time_zone` in `[site]`, and start the \
                     node again. It takes the place of the one in the store, unless somebody else than the node file has set \
                     that. This is wrong:\n{why}"
                );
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
            Self::NotTheSame => {
                return write!(
                    f,
                    "somebody else has changed the site configuration in the store while the node started, so this start has not \
                     looked at what the site is now. {AGAIN}"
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
pub(crate) fn of_the_store(why: &StoreError) -> &'static str {
    match why {
        StoreError::Busy | StoreError::HeldTooLong(_) => AGAIN,
        StoreError::Full => MAKE_ROOM,
        StoreError::ReadOnly => LET_IT_WRITE,
        StoreError::Gone => BACK_IN_PLACE,
        StoreError::NotOpen(why) | StoreError::NoGeneration(why) => of_the_store(why),
        StoreError::OtherProgram => OF_ANOTHER_PROGRAM,
        StoreError::OtherShape(_) | StoreError::NoTable => OF_ANOTHER_NODE,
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
        // The head was read, and nobody looks there for that.
        Unreadable::Altered {
            part: Part::EmptySection(_),
            ..
        } => NO_MORE_CHANGES,
        Unreadable::NeverPublished(_) | Unreadable::Altered { .. } => IF_IT_COMES_BACK,
    }
}

/// Every start writes an entry, so none gets past a journal that takes none.
pub(crate) fn of_the_journal(why: &NotAppended) -> &'static str {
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
            | NotPublished::OtherContent(..),
        )
        | Refused::WhichNodeFile => FORMER_FILE,
        Refused::Revision(NotPublished::NamedLater { .. }) => NO_MORE_CHANGES,
        Refused::Plan(PlanRefused::Draft(why)) | Refused::Draft(why) => of_a_draft(why),
        Refused::Plan(PlanRefused::Unreadable(why))
        | Refused::Revision(NotPublished::Unreadable(why)) => of_a_revision(why),
        Refused::Journal(why) => of_the_journal(why),
        Refused::NotKnown(why) => of_the_store(why),
    }
}

impl Error for NoHead {}
