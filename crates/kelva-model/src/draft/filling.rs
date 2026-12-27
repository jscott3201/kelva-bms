//! A draft that takes more than one call, and cannot be published before it is whole.
//!
//! What a rollback or the node file brings can take some sixty [calls](super::MOST_IN_A_CALL), and each is a change of the
//! node store of its own. A crash between two of them leaves a part of it, and nobody could tell that from a draft that
//! somebody has made by hand. So such a draft is opened with a mark, its [`Filling`]: what fills it, and how many changes
//! that takes. The last call takes the mark away in the same transaction as it adds its changes.
//!
//! While the mark is there,
//!
//! - the [plan](crate::plan) has a [finding](crate::plan::Finding::BeingFilled) that says how much of it is there, and it is
//!   not published;
//! - nobody else [adds](super::add) to the draft or [takes anything back](super::take_back), whatever revision of it they
//!   have seen;
//! - everybody can [discard] it. It keeps the mark then, which says that it never was whole.
//!
//! # Who fills it
//!
//! Only the [`Filler`] that has opened it. No other value can be made for a draft that is there, and nothing stores one. So
//! after a crash nobody goes on with the draft. A person discards it, and what filled it begins again with a new one. One of
//! the node file is discarded by the next start, with [every other](super::discard_all_of) that the file has opened.
//!
//! # What it takes
//!
//! A call reads the sections of its rows again, so nobody tells it what a row was. The 60,000 changes of the largest draft,
//! on a head with 27,000 points and what each means, take some 3.5 s in all in 61 calls, and 5 s on a head that has moved. Of
//! that, each call holds the write lock for 3 ms, for its own rows only.
//!
//! # When a call does not come through
//!
//! The filler discards the draft, whether the call was refused or nobody knows whether it is stored. It does so in a change
//! that looks at what is there: a last call can be stored although nobody knew, and that draft is whole. When the look does
//! not come through either, [`NotFilled::left`] names the draft, and a person looks at it. Nothing is tried again.

use std::error::Error;
use std::fmt;

use kelva_base::id::DraftId;
use kelva_base::store::{ChangeError, Writer};
use rusqlite::Transaction;

use super::{
    Bound, By, Draft, DraftRef, DraftRefused, NotAChange, Prepared, RowChange, Source, State, Step,
    discard, new_rows, open_for, read_open, table,
};
use crate::journal::Reverses;
use crate::record::{RECORDS, Record};

/// The mark of a draft that is not whole yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filling {
    /// What fills it.
    pub by: FilledBy,
    /// How many changes it has when it is whole: 1 to [`MOST_IN_A_DRAFT`](super::MOST_IN_A_DRAFT).
    pub changes: usize,
}

/// What fills a draft with more than one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilledBy {
    /// Site revisions are rolled back.
    Rollback {
        /// The number of the first of them.
        first: u64,
        /// The number of the last one: the same for one alone, and never a smaller one.
        last: u64,
    },
    /// The node's settings file, with what it says of the site.
    NodeFile,
}

impl FilledBy {
    /// Its one spelling in the store, the API and the exports.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Rollback { .. } => "rollback",
            Self::NodeFile => "node_file",
        }
    }
}

impl fmt::Display for FilledBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rollback { first, last } if first == last => {
                write!(f, "a rollback of the site revision {first}")
            }
            Self::Rollback { first, last } => {
                write!(f, "a rollback of the site revisions {first} to {last}")
            }
            Self::NodeFile => f.write_str("the node file"),
        }
    }
}

/// The one who fills a draft. It takes [a call](Self::add) after the other until the draft is [whole](Filled::Whole).
///
/// Whoever drops it before that leaves an open draft with its mark, as a crash does: nobody can go on with it, publish it or
/// see from it that nobody is at work any more, and a person has to discard it. So whoever cannot go on
/// [gives it up](Self::give_up).
#[derive(Debug)]
#[must_use = "the draft stays open and is never whole unless somebody fills it or gives it up"]
pub struct Filler {
    /// The records of which there can be rows.
    pub(super) declared: &'static [Record],
    /// The draft as the last call has left it.
    pub(super) at: DraftRef,
    pub(super) filling: Filling,
    /// The site revision that all rows were read in.
    pub(super) read_in: Option<u64>,
}

/// What a draft is after a call that is stored.
#[derive(Debug)]
#[must_use = "a draft that is not whole yet needs more calls"]
pub enum Filled {
    /// There is more to come.
    Partly(Filler),
    /// It has all of its changes and no mark any more. It is a draft like any other from here on.
    Whole(DraftRef),
}

/// Why a draft is not filled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotFilled {
    /// What was in the way of the opening or of a call.
    pub why: ChangeError<DraftRefused>,
    /// The draft that may be left, because the change that was to look at it and discard it is not stored, or nobody knows
    /// whether it is. A person looks at it first. When it is open and has no mark it is whole: the last call was stored
    /// after all. With a mark it can only be discarded. After an opening there can also be none. `None` when no open draft
    /// is left.
    pub left: Option<DraftId>,
}

impl Filler {
    /// [Opens](super::open) a draft that is filled from now on. When it is a rollback, its entry in the journal names the
    /// site revisions that are rolled back.
    ///
    /// `read_in` is the number of the site revision that all rows were read in which come into it, as in
    /// [`add`](super::add), and `None` when there was none.
    ///
    /// # Errors
    ///
    /// [`NotFilled`], with those of [`open`](super::open), with [`NotAChange::Nothing`] when no change is to come, with
    /// [`DraftRefused::TooMuch`] when more are than a draft can have, and with [`DraftRefused::NotInOrder`]. Another draft
    /// that has the id already stays as it is.
    pub fn open(
        store: &mut Writer,
        id: DraftId,
        title: &str,
        filling: Filling,
        read_in: Option<u64>,
        by: &By,
    ) -> Result<Self, NotFilled> {
        Self::open_of(RECORDS, store, id, title, filling, read_in, by)
    }

    /// Like [`open`](Self::open), for the rows of these records.
    pub(crate) fn open_of(
        declared: &'static [Record],
        store: &mut Writer,
        id: DraftId,
        title: &str,
        filling: Filling,
        read_in: Option<u64>,
        by: &By,
    ) -> Result<Self, NotFilled> {
        let filler = Self {
            declared,
            at: DraftRef { id, revision: 1 },
            filling,
            read_in,
        };
        let opened = filler.opening(title, by).map_err(ChangeError::NotStored);
        let opened = opened.and_then(|step| {
            store.change(|change| {
                step.store(change)?;
                Ok(table::mark(change, id, filling)?)
            })
        });
        match opened {
            Ok(()) => Ok(filler),
            // A draft that is there is that of somebody else.
            Err(why @ ChangeError::NotStored(_)) => Err(NotFilled { why, left: None }),
            Err(why) => filler.after(store, why, by).map(|_| filler),
        }
    }

    fn opening(&self, title: &str, by: &By) -> Result<Prepared, DraftRefused> {
        if self.filling.changes == 0 {
            let (at, why) = (0, NotAChange::Nothing);
            return Err(DraftRefused::Change { at, why });
        }
        Bound::ChangesInADraft.holds(self.filling.changes)?;
        let reverses = match self.filling.by {
            // The store has no larger number, and so no revision has one.
            FilledBy::Rollback { first, last }
                if first == 0 || last < first || i64::try_from(last).is_err() =>
            {
                return Err(DraftRefused::NotInOrder { first, last });
            }
            FilledBy::Rollback { first, last } => Some(Reverses { first, last }),
            FilledBy::NodeFile => None,
        };
        open_for(self.at.id, title, reverses, by)
    }

    /// Adds `changes`, all of them or none, by the rules of [`add`](super::add), and with the last of them takes the mark
    /// away. It is one [call](super::MOST_IN_A_CALL), so whoever has more brings the rest in the next one.
    ///
    /// It takes one read of the store and then a change, for which nobody else waits longer than for one of
    /// [`add`](super::add).
    ///
    /// # Errors
    ///
    /// [`NotFilled`], and the draft is discarded. It is so with everything that [`add`](super::add) refuses, such as a row
    /// that somebody else has published anew, with more changes [than were said](DraftRefused::MoreThanSaid), and when
    /// somebody has discarded the draft meanwhile. When nobody knows whether the last call is stored and it was, that is no
    /// error: the draft is whole.
    pub fn add(
        mut self,
        store: &mut Writer,
        changes: &[RowChange<'_>],
        source: Source,
        by: &By,
    ) -> Result<Filled, NotFilled> {
        let step = store.read(|moment| self.prepared(moment, changes, source, by));
        let step = step.map_err(ChangeError::NotStored);
        match step.and_then(|step| store.change(|change| self.stored(change, &step))) {
            Ok((at, true)) => Ok(Filled::Whole(at)),
            Ok((at, false)) => {
                self.at = at;
                Ok(Filled::Partly(self))
            }
            Err(why) => self.after(store, why, by).map(Filled::Whole),
        }
    }

    /// Discards the draft before it is whole, unless somebody else has done so already.
    ///
    /// # Errors
    ///
    /// [`ChangeError`], and the draft is still there, or nobody knows. A person discards it then.
    pub fn give_up(self, store: &mut Writer, by: &By) -> Result<(), ChangeError<DraftRefused>> {
        store.change(|change| discard_if_open(change, table::find(change, self.at.id)?, by))
    }

    /// The first part of a call.
    pub(super) fn prepared(
        &self,
        moment: &Transaction<'_>,
        changes: &[RowChange<'_>],
        source: Source,
        by: &By,
    ) -> Result<Prepared, DraftRefused> {
        if read_open(moment, self.at.id)?.filling != Some(self.filling) {
            return Err(DraftRefused::Altered("filling"));
        }
        let (at, read_in) = (self.at, self.read_in);
        let rows = new_rows(self.declared, moment, at, read_in, changes, source)?;
        // The changes of a draft are numbered from 1 on, and none is missing.
        let would_be = rows.last().map_or(0, |last| last.ordinal as usize);
        let said = self.filling.changes;
        if would_be > said {
            return Err(DraftRefused::MoreThanSaid { would_be, said });
        }
        let on = at.revision;
        Ok(Prepared::of(at.id, Step::Add { on, rows }, by, None))
    }

    /// The second part of a call. Gives the draft as it is then, and whether it is whole: only the call with the last change
    /// looks at that, and it is an error when the store has another number of them by then.
    pub(super) fn stored(
        &self,
        change: &Transaction<'_>,
        step: &Prepared,
    ) -> Result<(DraftRef, bool), DraftRefused> {
        let at = step.store(change)?;
        let all = self.filling.changes;
        let is_last = match &step.step {
            Step::Add { rows, .. } => rows.last().is_some_and(|it| it.ordinal == all as i64),
            _ => false,
        };
        if is_last && !table::unmark_when_whole(change, at.id, all)? {
            return Err(DraftRefused::Altered("filling_changes"));
        }
        Ok((at, is_last))
    }

    /// What is left of the draft after the opening or a call that did not come through: the whole draft, when that was a last
    /// call which is stored although nobody knew, and otherwise none that is open.
    pub(super) fn after(
        &self,
        store: &mut Writer,
        why: ChangeError<DraftRefused>,
        by: &By,
    ) -> Result<DraftRef, NotFilled> {
        let nobody_knew = matches!(why, ChangeError::NotKnown(_));
        let is_whole = store.change(|change| {
            let found = table::find(change, self.at.id)?;
            let has_no_mark = found.as_ref().is_some_and(|it| it.filling.is_none());
            // Somebody can have taken the mark away in the file, so the changes are counted. Whatever somebody has done
            // since to a draft that was whole is theirs: it can have more changes, and need not be open any more.
            if nobody_knew
                && has_no_mark
                && table::count(change, self.at.id)? >= self.filling.changes
            {
                return Ok(true);
            }
            discard_if_open(change, found, by).map(|()| false)
        });
        if is_whole == Ok(true) {
            let revision = self.at.revision + 1;
            return Ok(DraftRef {
                revision,
                ..self.at
            });
        }
        let left = is_whole.err().map(|_| self.at.id);
        Err(NotFilled { why, left })
    }
}

/// Discards what was found when it is an open draft, whatever revision it has by now.
fn discard_if_open(
    change: &Transaction<'_>,
    found: Option<Draft>,
    by: &By,
) -> Result<(), DraftRefused> {
    match found {
        Some(draft) if draft.state == State::Open => discard(draft.at, by)?.store(change).map(drop),
        _ => Ok(()),
    }
}

impl fmt::Display for NotFilled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the draft is not filled: {}", self.why)?;
        match self.left {
            Some(draft) => write!(
                f,
                ". The draft {draft} may be left, so look at it: when it is open and is not being filled any more it is \
                 whole, and when it is still being filled it can only be discarded"
            ),
            None => Ok(()),
        }
    }
}

impl Error for NotFilled {}
