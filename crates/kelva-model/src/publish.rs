//! The way of a draft into the next site revision: it is planned, every subsystem is asked, and then it is published.
//!
//! A [`Publisher`] is the one door for all of that. Nothing else in the node makes a site revision.
//!
//! # A publish
//!
//! 1. It waits for [the place](#one-at-a-time).
//! 2. From one read of the store it works everything out again: the digest of the changes, the classes, whether all of it
//!    is right on the present head, and the sections. So what is published is always what was read, and nothing of it comes
//!    from the caller. The [plan](PlanToken) that they give says only what they have seen, and a difference is a refusal.
//! 3. It asks every [subsystem](Subsystem) whether it can take that. One that cannot, says nothing in time or panics
//!    refuses the publish.
//! 4. Only then it takes its turn to write, which keeps everybody else from writing. In that one change it compares the
//!    number and the digest of the head and the number and the state of the draft with those that it has read, and writes
//!    the revision, the draft and the [entry of the journal](kelva_base::journal).
//!
//! When the head has moved between 2 and 4, nothing is written and all of it is done once more. The subsystems are asked
//! again too, also when the sections are the same, in what is left of [the same time](LONGEST_PREPARE): what they have said
//! holds for the head that they were asked about. The second time it is [`Refused::KeepsMoving`]. A draft that has moved is
//! refused at once, because the plan names another revision of it.
//!
//! The comparison in 4 is by number, so it does not see a change of the draft that somebody has altered in the file. When
//! that was before 2, the digest in 2 finds it. When it was after, [`altered_since`](crate::draft::altered_since) does,
//! whenever somebody reads the draft.
//!
//! # One at a time
//!
//! A plan or a publish can take [much memory](crate::load), so the node does one at a time. A [rollback](#the-way-back)
//! counts as a plan. Publishes go before plans, and otherwise whoever came first. Who waits longer than [`LONGEST_WAIT`] is
//! [refused](Busy). Until then they hold nothing of the store. The place belongs to the work and not to the caller: when
//! nobody waits for the answer any more, the work still goes on to its end, and only then the place is free. What comes out
//! belongs to the caller, and a large plan takes memory for as long as somebody has it.
//!
//! # When nobody knows whether it is stored
//!
//! After a [`Refused::NotKnown`], or when an answer got lost, the same publish can be asked for again. When the first one
//! was stored, the draft is [published](crate::draft::State::Published) with the number of its site revision, and that is
//! what the refusal of the second one says. No draft becomes two revisions: one that has an entry of its publication is
//! refused also when somebody has set it back to an open one in the file.
//!
//! # The way back
//!
//! [`Publisher::roll_back`] makes a draft that takes published revisions [back](crate::rollback). It publishes nothing: the
//! draft goes the same way as any other.

mod place;
mod prepare;
mod roll_back;

use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use kelva_base::clock::Clock;
use kelva_base::digest::Digest;
use kelva_base::id::{DraftId, ServiceId};
use kelva_base::journal::{self, Actor, NodeService, NotAppended, Stamps, Who};
use kelva_base::redacted::Personal;
use kelva_base::store::{ChangeError, Shape, Store, StoreError, Writer};

use self::place::{Place, Turn};
use self::prepare::ask;
pub use self::prepare::{Answer, NotReady, Subsystem, Subsystems};
pub(crate) use self::prepare::{Asked, Starts, Work, cleaned, start};
pub use self::roll_back::{NotRolledBack, RollBack, RolledBack};
use crate::apply::Told;
use crate::draft::{self, DraftRefused, Publishing};
use crate::plan::{Plan, PlanRefused, PlanToken, Rules, ToPublish, plan_of, to_publish_of};
use crate::revision::{self, Build, Digests, NotPublished, Publication, Unreadable};
use crate::value::is_word;

/// How long a plan or a publish waits for the place.
pub const LONGEST_WAIT: Duration = Duration::from_secs(8);

/// How long all subsystems together have to answer everything that one plan or publish asks them.
///
/// It is shorter than [`LONGEST_WAIT`], so whoever comes behind a plan with a subsystem that hangs has their turn as a rule.
/// Behind a publish that is not sure. It can have the place for this time, for its own work twice, and in each of its two
/// rounds for as long as [another program keeps the store busy](kelva_base::store::BUSY_TIMEOUT). Whoever waits longer than
/// they may is refused then, and tries it again.
pub const LONGEST_PREPARE: Duration = Duration::from_secs(5);

/// The most plans that wait for the place at a time, and the most publishes. Each keeps a thread of its caller.
pub const MOST_WAITING: usize = 32;

/// The most subsystems. All their names together fit into the entry of the journal.
pub const MOST_SUBSYSTEMS: usize = 64;

/// How often a publish works everything out before it gives up.
const ROUNDS: usize = 2;

/// How often somebody who waits looks at the clock. The time that is over is that of the clock, and not of this.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The tables that a plan and a publish use.
const SHAPES: [Shape; 7] = [
    revision::SHAPES[0],
    revision::SHAPES[1],
    revision::SHAPES[2],
    draft::SHAPES[0],
    draft::SHAPES[1],
    journal::SHAPE,
    journal::SUBJECT_SHAPE,
];

/// Plans and publishes drafts, one at a time. A node has one of these.
pub struct Publisher {
    rules: Rules,
    place: Place,
    /// Only whoever has the place uses it.
    store: Mutex<Writer>,
    /// `None` when nothing of the node runs.
    pub(crate) subsystems: Option<Arc<[Asked]>>,
    /// Where whoever [applies](crate::apply) a revision hears of it.
    pub(crate) told: Arc<Told>,
    pub(crate) clock: Clock,
    stamps: Stamps,
    build: Build,
}

/// A plan, and what the subsystems say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// What would come of the draft.
    pub plan: Plan,
    /// What each subsystem has answered. A publish asks them again. `None` when there was nothing to ask about, because
    /// the plan has a finding or changes nothing, and when nothing of the node runs.
    pub answers: Option<Vec<Answer>>,
}

/// Who wants what published.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    /// The plan that they have seen.
    pub plan: PlanToken,
    /// Who. Nobody checks here whether they may. What the draft does is decided by the
    /// [classes](PlanToken::classes) of the plan, and nothing is published in other ones.
    pub by: PublishedBy<'a>,
    /// What it changes, in their words: one line of at most [`MAX_WORDS`](revision::MAX_WORDS) bytes. Whoever takes it
    /// from a person cleans it first.
    pub summary: &'a str,
    /// The name of the API's operation when a call caused it.
    pub operation: Option<&'static str>,
}

/// Who publishes. Only the node file can say that the node file has made a site revision, and it has to say which file.
#[derive(Clone, Copy, Debug)]
pub enum PublishedBy<'a> {
    /// Anybody but the service [`NodeService::NodeFile`], whose publish is refused as [`Refused::WhichNodeFile`] here.
    Actor(&'a Actor),
    /// The node's settings file, at a start. It publishes only a draft that it has opened itself and that is no
    /// [rollback](crate::rollback): any other one is [refused](DraftRefused::NotOfTheFile). Nobody looks here at who has made
    /// each change in that draft, so the caller compares the [draft](PlanToken::draft) of the plan with the one that they
    /// have filled.
    NodeFile {
        /// The id that this site [has for the service](NodeService::id).
        id: ServiceId,
        /// The digest of the bytes of the file.
        digest: Digest,
    },
}

impl PublishedBy<'_> {
    fn publishing(self) -> Result<Publishing, Refused> {
        const FILE: NodeService = NodeService::NodeFile;
        match self {
            Self::NodeFile { id, digest } => Ok(Publishing {
                actor: Who::Service { service: FILE, id }.into(),
                node_file: Some(digest),
            }),
            // Or the entry would say that the node file has published, and not which one.
            Self::Actor(Actor {
                who: Who::Service { service: FILE, .. },
                ..
            }) => Err(Refused::WhichNodeFile),
            Self::Actor(actor) => Ok(Publishing {
                actor: actor.clone(),
                node_file: None,
            }),
        }
    }
}

/// What was published. Whoever [applies](crate::apply) it has heard of it, and nobody has waited for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Published {
    /// The new head.
    pub revision: Digests,
    /// What it changes: the sections, and each row with the classes of its change.
    pub what: Arc<ToPublish>,
    /// Every subsystem that has said that it can take it. `None` when nothing of the node ran that could be asked.
    pub prepared: Option<Vec<&'static str>>,
}

impl Publisher {
    /// Everything that plans and publishes in this node. It has a writer of its own.
    ///
    /// `stamps` are those of this start of the node, and `clock` is the clock that they read. `build` is the build of
    /// this node, which every revision names.
    ///
    /// # Errors
    ///
    /// [`NotAPublisher`].
    pub fn new(
        store: &Store,
        subsystems: Subsystems,
        clock: Clock,
        stamps: Stamps,
        build: Build,
    ) -> Result<Self, NotAPublisher> {
        let subsystems = match subsystems {
            Subsystems::NothingRuns => None,
            Subsystems::Running(all) => Some(all),
        };
        if let Some(all) = &subsystems {
            let mut names: Vec<_> = all.iter().map(|it| it.name()).collect();
            names.sort_unstable();
            if names.is_empty() || names.len() > MOST_SUBSYSTEMS {
                return Err(NotAPublisher::Count(names.len()));
            }
            let twice = names.windows(2).find(|two| two[0] == two[1]);
            let wrong = names.iter().find(|name| !is_word(name));
            if let Some(name) = twice.map(|two| &two[0]).or(wrong) {
                return Err(NotAPublisher::Name(name));
            }
        }
        let asked = |all: Vec<_>| all.into_iter().map(Asked::of).collect();
        Ok(Self {
            rules: Rules::OF_THE_NODE,
            place: Place::default(),
            store: Mutex::new(store.writer(&SHAPES)?),
            subsystems: subsystems.map(asked),
            told: Arc::default(),
            clock,
            stamps,
            build,
        })
    }

    /// The plan of the draft with this id on the present head, and what the subsystems say of it.
    ///
    /// It is a dry run. Nothing of it is stored, and nobody who writes to the store waits for it.
    ///
    /// # Errors
    ///
    /// [`Refused::Busy`] and [`Refused::Plan`]. What is wrong with the changes is in the plan, and what is in the way of
    /// a subsystem in its answer.
    pub fn plan(&self, draft: DraftId) -> Result<Planned, Refused> {
        let _held = self.place.take(Turn::Plan, &self.clock)?;
        let mut store = self.store();
        let (plan, what) = store.read(|moment| plan_of(&self.rules, moment, draft))?;
        let mut left = LONGEST_PREPARE;
        let answers = what.and_then(|what| self.ask(&Arc::new(what), &mut left));
        Ok(Planned { plan, answers })
    }

    /// Publishes a draft as it was planned, once every subsystem has said that it can take it.
    ///
    /// # Errors
    ///
    /// [`Refused`]. Nothing is published then, but for [`Refused::NotKnown`], of which nobody knows.
    pub fn publish(&self, request: &Request<'_>) -> Result<Published, Refused> {
        let by = request.by.publishing()?;
        let _held = self.place.take(Turn::Publish, &self.clock)?;
        let mut store = self.store();
        // For all rounds together.
        let mut left = LONGEST_PREPARE;
        for _ in 0..ROUNDS {
            let what = store.read(|moment| {
                if by.node_file.is_some() {
                    draft::expect_of_the_file(moment, request.plan.draft.id)?;
                }
                to_publish_of(&self.rules, moment, &request.plan).map_err(Refused::Plan)
            })?;
            let what = Arc::new(what);
            let answers = self.ask(&what, &mut left);
            if answers.iter().flatten().any(|it| it.answer.is_err()) {
                return Err(Refused::NotReady(answers.unwrap_or_default()));
            }
            let names = |all: Vec<Answer>| all.into_iter().map(|it| it.subsystem).collect();
            let prepared: Option<Vec<_>> = answers.map(names);
            if let Some(revision) =
                self.write(&mut store, request, &by, &what, prepared.as_deref())?
            {
                return Ok(Published {
                    revision,
                    what,
                    prepared,
                });
            }
        }
        Err(Refused::KeepsMoving)
    }

    /// The turn to write. `None` when the head is another one by now, and then nothing is written.
    fn write(
        &self,
        store: &mut Writer,
        request: &Request<'_>,
        by: &Publishing,
        what: &ToPublish,
        prepared: Option<&[&'static str]>,
    ) -> Result<Option<Digests>, Refused> {
        // One act has one time, whatever happens to the clock meanwhile.
        let stamp = self.stamps.now();
        let words = by.actor.words();
        let publisher = words.name.unwrap_or(Personal::new(words.kind));
        let publication = Publication {
            base: &what.base,
            at_utc_us: stamp.at_utc_us(),
            publisher: &publisher,
            summary: request.summary,
            checked_by: &self.build,
            sections: &what.sections,
        };
        let by = (by, request.operation, stamp);
        let revision = revision::digests_of(&publication)?;
        let entry = draft::publication(what, &revision, prepared, by)?;
        let stored = store.change(|change| {
            let revision = revision::publish(change, &publication)?;
            draft::published(change, what.draft, &revision)?;
            journal::append(change, &entry)?;
            Ok(revision)
        });
        let number = match &stored {
            Ok(revision) => Some(Some(revision.revision())),
            Err(ChangeError::NotKnown(_)) => Some(None),
            Err(ChangeError::NotStored(_)) => None,
        };
        if let Some(number) = number {
            self.told.published(number, self.clock.now().monotonic());
        }
        match stored {
            Ok(revision) => Ok(Some(revision)),
            Err(ChangeError::NotStored(Refused::Revision(NotPublished::HeadMoved { .. }))) => {
                Ok(None)
            }
            // The next round could only find the same: the plan names the revision of the draft.
            Err(ChangeError::NotStored(Refused::Draft(
                moved @ (DraftRefused::Moved { .. } | DraftRefused::NotOpen(_)),
            ))) => Err(PlanRefused::Draft(moved).into()),
            Err(ChangeError::NotStored(refused)) => Err(refused),
            Err(ChangeError::NotKnown(error)) => Err(Refused::NotKnown(error)),
        }
    }

    fn ask(&self, what: &Arc<ToPublish>, left: &mut Duration) -> Option<Vec<Answer>> {
        let these = self.subsystems.as_ref()?;
        Some(ask(these, what, &self.clock, left, start))
    }

    /// The writer. A panic of whoever had it has ended their transaction, and it is as good as before.
    fn store(&self) -> MutexGuard<'_, Writer> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Why there is no [`Publisher`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotAPublisher {
    /// The node store itself.
    Store(StoreError),
    /// There are so many subsystems: none, although the node [runs](Subsystems::Running), or more than
    /// [`MOST_SUBSYSTEMS`].
    Count(usize),
    /// This name is none for a subsystem, or two have it.
    Name(&'static str),
}

/// Why somebody does not get the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// Somebody else has had it for all of [`LONGEST_WAIT`].
    WaitedTooLong,
    /// [`MOST_WAITING`] others wait for it already.
    TooManyWait,
}

/// Why something was not planned or not published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Another plan or publish, or a rollback, is at work. Try it again later.
    Busy(Busy),
    /// The head has moved twice while the publish was at work. Try it again.
    KeepsMoving,
    /// There is no plan of the draft, or what was planned cannot be published any more.
    Plan(PlanRefused),
    /// A subsystem cannot take it, or has not said that it can. These are the answers of all of them.
    NotReady(Vec<Answer>),
    /// The revision cannot be made.
    Revision(NotPublished),
    /// The draft cannot become it, there is no entry for it, or it is none that the node file may publish.
    Draft(DraftRefused),
    /// The service [`NodeService::NodeFile`] publishes only as [`PublishedBy::NodeFile`], which says which file.
    WhichNodeFile,
    /// The journal does not take the entry.
    Journal(NotAppended),
    /// Nobody knows whether it is stored. Ask for it again.
    NotKnown(StoreError),
}

impl From<StoreError> for NotAPublisher {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// Makes a [`Refused`] of each of these.
macro_rules! refused {
    ($($why:ident($of:ty),)*) => {
        $(impl From<$of> for Refused {
            fn from(why: $of) -> Self {
                Self::$why(why)
            }
        })*
    };
}

refused! {
    Busy(Busy),
    Plan(PlanRefused),
    Revision(NotPublished),
    Draft(DraftRefused),
    Journal(NotAppended),
}

impl From<StoreError> for Refused {
    fn from(error: StoreError) -> Self {
        Self::Revision(error.into())
    }
}

impl fmt::Display for NotAPublisher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Count(count) => {
                write!(f, "{count} subsystems are not 1 to {MOST_SUBSYSTEMS}")
            }
            Self::Name(name) => write!(f, "{name:?} is no name of one subsystem"),
        }
    }
}

impl fmt::Display for Busy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the node is busy with another change of the site configuration")?;
        if *self == Self::TooManyWait {
            f.write_str(", and too many wait for it")?;
        }
        f.write_str(": try it again later")
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy(busy) => busy.fmt(f),
            Self::KeepsMoving => {
                f.write_str("somebody else keeps publishing changes at the same time: try it again")
            }
            Self::Plan(refused) => refused.fmt(f),
            Self::NotReady(answers) => {
                f.write_str("the node cannot take the change:")?;
                let not_ready = answers.iter().filter(|it| it.answer.is_err());
                not_ready
                    .into_iter()
                    .try_for_each(|it| write!(f, "\n  {it}"))
            }
            Self::Revision(refused) => {
                write!(f, "nothing is published: {refused}")?;
                match refused {
                    NotPublished::Unreadable(Unreadable::Store(StoreError::Busy)) => {
                        f.write_str(". Try it again later")
                    }
                    _ => Ok(()),
                }
            }
            Self::Draft(refused) => write!(f, "nothing is published: {refused}"),
            Self::WhichNodeFile => f.write_str(
                "nothing is published: the node file publishes only with the digest of the file",
            ),
            Self::Journal(refused) => write!(f, "nothing is published: {refused}"),
            Self::NotKnown(error) => {
                write!(f, "nobody knows whether it is published: {error}")
            }
        }
    }
}

impl Error for NotAPublisher {}

impl Error for Busy {}

impl Error for Refused {}

#[cfg(test)]
pub(crate) mod tests;
