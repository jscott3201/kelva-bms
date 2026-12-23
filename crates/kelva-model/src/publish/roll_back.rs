//! A rollback: the [reverse](crate::rollback) of what was published, as an open draft.

use std::error::Error;
use std::fmt;

use kelva_base::id::DraftId;
use kelva_base::journal::Actor;
use kelva_base::store::Writer;

use super::place::Turn;
use super::{Busy, Publisher};
use crate::draft::filling::{Filled, FilledBy, Filler, Filling, NotFilled};
use crate::draft::{By, DraftRef, Source};
use crate::rollback::{LeftOut, NotReversed, Reverse, reverse_of};

/// Who wants which site revisions rolled back.
#[derive(Clone, Copy)]
pub struct RollBack<'a> {
    /// The number of the first of them.
    pub first: u64,
    /// The number of the last one: the same for one alone. It need not be the head.
    pub last: u64,
    /// The id that was minted for the draft.
    pub draft: DraftId,
    /// What the draft is to be called, as for [any other](crate::draft::open).
    pub title: &'a str,
    /// Who. The draft is theirs. Nobody checks here whether they may.
    pub by: &'a Actor,
    /// Where they asked for it.
    pub source: Source,
    /// The name of the API's operation when a call caused it.
    pub operation: Option<&'static str>,
}

/// What came of a rollback. Nothing is published yet.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "whoever asked has to hear what was left out"]
pub struct RolledBack {
    /// The open draft that takes the revisions back, whole. `None` when there is nothing left to take back: every row that
    /// they have changed is as it was before, or was left out. No draft was opened then.
    pub draft: Option<DraftRef>,
    /// Every row that the revisions have changed and somebody else has changed since, in the order of the records' names and
    /// then of the keys. The draft leaves them as they are.
    ///
    /// It is every one of them, and nothing stores the list. So it can be as long as all that the revisions have changed:
    /// 27,000 points take 4 MB here, and the most rows that there is [room](crate::rollback) for, 69,000 short ones, 16 MB.
    pub left_out: Vec<LeftOut>,
}

impl Publisher {
    /// Makes a draft that takes published site revisions [back](crate::rollback), and names what it leaves out. It is open,
    /// and is planned and published like any other.
    ///
    /// It has the place of a plan until the draft is whole, because all that goes back is in memory for so long. That is a
    /// quarter of a second for one row of a site with 27,000 points, and 4 s for the most rows that a draft can have, in a
    /// release build on a laptop. Whoever publishes meanwhile waits for it, and is refused as [busy](Busy) when that takes
    /// them longer than [`LONGEST_WAIT`](super::LONGEST_WAIT), as it can on a slower machine.
    ///
    /// # Errors
    ///
    /// [`NotRolledBack`]. After [`NotRolledBack::Busy`] and [`NotRolledBack::NotReversed`] nothing was stored, and after
    /// [`NotRolledBack::NotFilled`] no open draft is there but the one that it names.
    pub fn roll_back(&self, what: &RollBack<'_>) -> Result<RolledBack, NotRolledBack> {
        let _held = self.place.take(Turn::Plan, &self.clock)?;
        let mut store = self.store();
        let reverse =
            store.read(|moment| reverse_of(&self.rules, moment, what.first, what.last))?;
        let draft = (reverse.count() > 0).then(|| self.fill(&mut store, what, &reverse));
        Ok(RolledBack {
            draft: draft.transpose()?,
            left_out: reverse.left_out,
        })
    }

    /// Opens the draft and brings one call after the other.
    fn fill(
        &self,
        store: &mut Writer,
        what: &RollBack<'_>,
        reverse: &Reverse,
    ) -> Result<DraftRef, NotFilled> {
        let by = || By {
            actor: what.by.clone(),
            stamp: self.stamps.now(),
            operation: what.operation,
        };
        let (first, last) = (what.first, what.last);
        let filling = Filling {
            by: FilledBy::Rollback { first, last },
            changes: reverse.count(),
        };
        let (declared, read_in) = (self.rules.declared, Some(reverse.head));
        let opened = Filler::open_of(
            declared,
            store,
            what.draft,
            what.title,
            filling,
            read_in,
            &by(),
        );
        let (mut filler, mut calls) = (opened?, reverse.calls());
        loop {
            // The last call of all has the last change, and the draft is whole then. An empty one would be refused.
            let call = calls.next().unwrap_or_default();
            match filler.add(store, &call, what.source, &by())? {
                Filled::Partly(rest) => filler = rest,
                Filled::Whole(draft) => return Ok(draft),
            }
        }
    }
}

/// Why nothing was rolled back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRolledBack {
    /// A plan or a publish is at work. Try it again later.
    Busy(Busy),
    /// There is nothing that a draft could hold. None was opened.
    NotReversed(NotReversed),
    /// The draft was not opened, or a call did not come through and it was discarded. When
    /// [`left`](NotFilled::left) names it, a person looks at it.
    NotFilled(NotFilled),
}

impl From<Busy> for NotRolledBack {
    fn from(busy: Busy) -> Self {
        Self::Busy(busy)
    }
}

impl From<NotReversed> for NotRolledBack {
    fn from(why: NotReversed) -> Self {
        Self::NotReversed(why)
    }
}

impl From<NotFilled> for NotRolledBack {
    fn from(why: NotFilled) -> Self {
        Self::NotFilled(why)
    }
}

impl fmt::Display for NotRolledBack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy(busy) => busy.fmt(f),
            Self::NotReversed(why) => write!(f, "nothing is rolled back: {why}"),
            Self::NotFilled(why) => write!(f, "nothing is rolled back: {why}"),
        }
    }
}

impl Error for NotRolledBack {}
