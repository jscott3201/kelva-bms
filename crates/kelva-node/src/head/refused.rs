//! Why a start has no head to run by, and what a person does about it.

use std::error::Error;
use std::fmt;

use kelva_base::store::ChangeError;
use kelva_model::draft::filling::NotFilled;
use kelva_model::draft::{Bound, DraftRefused};
use kelva_model::publish::{NotAPublisher, Refused};
use kelva_model::rows::HeadNotRead;

use crate::configuration::NotWanted;

/// What a person does when the store is in the way.
const PUT_RIGHT: &str = "If another program keeps the store busy, close that program. If the disk is full, make room. \
     Then start the node again. With any other words the store is damaged or was changed: put back a copy of it";

/// Why a start does not make the head say what the node file does, and so does not run the node.
///
/// Each says what is wrong, where, and what a person does. None shows a name or a reason that somebody has written, because
/// this goes into the log.
#[derive(Debug)]
pub enum NoHead {
    /// The head cannot be read, or is not as it was published. Nothing was changed.
    NotRead(HeadNotRead),
    /// The rows of the file and of the head do not make a site that this node can run. Nothing was changed.
    NotWanted(NotWanted),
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
}

impl From<NotWanted> for NoHead {
    fn from(why: NotWanted) -> Self {
        Self::NotWanted(why)
    }
}

impl fmt::Display for NoHead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const TOO_MANY: DraftRefused = DraftRefused::TooMuch(Bound::OpenOfAService);
        let (what, why): (&str, &dyn fmt::Display) = match self {
            Self::NotRead(why) => ("the site configuration in the store cannot be read", why),
            Self::NotOpened(why) => (
                "the store cannot be opened for the site of the node file",
                why,
            ),
            Self::NotDiscarded(ChangeError::NotStored(TOO_MANY)) => {
                return write!(
                    f,
                    "the store has more open drafts of the node file than the starts of a node can leave: {TOO_MANY}. \
                     Somebody has changed the store, so put back a copy of it"
                );
            }
            Self::NotDiscarded(why) => (
                "the drafts that earlier starts have left in the store cannot be discarded",
                why,
            ),
            // What is left of the draft goes with the next start, so nobody has to look at it.
            Self::NotFilled(NotFilled { why, .. }) => {
                ("the store does not take the site of the node file", why)
            }
            // This can also be that nobody knows whether it is published. The next start goes by what the store has.
            Self::NotPublished(why) => ("the start cannot publish the site of the node file", why),
            Self::NotWanted(why) => {
                return write!(
                    f,
                    "the node cannot run the site that the node file and the store make together, and nothing was changed. \
                     If something that a row names is not there, put it back into the node file. If this node does not know \
                     something that the store has, start the version of the node that wrote it, or put back a copy of the \
                     store from before:\n{why}"
                );
            }
            Self::NoId => {
                return f.write_str(
                    "the operating system gives no random numbers for the id of a draft, so the site of the node file is \
                     not published. Start the node again, and the machine if that does not help",
                );
            }
            Self::NotAsWorkedOut => {
                return f.write_str(
                    "somebody else has changed the site configuration in the store while the node started, so the site of \
                     the node file is not published. Close every other program that has the store open, and start the node \
                     again",
                );
            }
        };
        write!(f, "{what}: {why}. {PUT_RIGHT}")
    }
}

impl Error for NoHead {}
