//! What takes published site revisions back: the reverse of what they have changed, held against the present head.
//!
//! A rollback is an ordinary change. The [publisher](crate::publish::Publisher::roll_back) makes a [draft](crate::draft) of
//! it, and what comes of that draft is planned, checked and published like anything else. It reads and writes the site
//! configuration alone. How the site runs, such as claims, acknowledged alarms and timers, is in no site revision, so no
//! rollback brings any of it back.
//!
//! **It gives authority back.** Who may do what is a part of the site configuration. So until AIO-1091 a rollback also brings
//! back a grant, a point on the allow list or a remote flag that somebody took away, and nothing outside of this crate may
//! offer one to a person before that.
//!
//! # What goes back
//!
//! The reverse is worked out for one revision or for several in a row. What counts is each row as it was before the first of
//! them, and as the last one has left it. A row that is the same in both is none of it, whatever happened to it in between.
//! For every other one the head decides:
//!
//! | The head has the row | Then |
//! | --- | --- |
//! | as the last one has left it | it goes back |
//! | as it was before the first one | nothing is to be done, and nobody is told |
//! | in any other way, or no more | it is [left out](LeftOut), and named with the revision that changed it last |
//!
//! So nobody loses what they have published since. Whoever wants such a row back as well rolls back up to that revision, or
//! edits the row. Only the row itself is looked at. When one that was left out does not go together with the rest, the plan
//! has the finding, as for any draft.
//!
//! Before the first revision there was nothing. So a rollback from that one on takes every row away that nobody has changed
//! since.
//!
//! # How much of it is in memory
//!
//! It goes section by section, and passes over those that are the same in both revisions. Of the others it reads the two,
//! keeps the rows that differ, lets go of the rest, and reads the head only then. So there are never more than two versions of
//! a section at a time. Each is counted before anything is built of it, like [all that a plan loads](crate::load), and with
//! the same limit. So there is no rollback over a section of which two versions are past it, and none that brings back so
//! much that nobody could plan it. Of a row that is left out only digests are kept, however long it was in between.
//!
//! The most that a process took for one, measured like the largest plans, were 222 MB: for one row of a section of which
//! two versions just fit. Bringing 60,000 heavy rows back took 157 MB, and 202 MB with rows of six other sections that
//! are left out and were as long as can be in between. Leaving out as many rows as fit took 171 MB.

mod since;

use std::cell::Cell;
use std::error::Error;
use std::fmt;

use kelva_base::store::StoreError;
use rusqlite::Transaction;

use self::since::{Missed, changed_last};
use crate::canonical::{DEPTH_OF_A_ROW, MAX_BYTES, write_row};
use crate::draft::{Bound, DraftRefused, LARGEST_CALL, MOST_IN_A_CALL, NotAChange, RowChange};
use crate::load::{beside_the_fields, weight};
use crate::plan::{Rules, megabytes, more_than};
use crate::record::shown;
use crate::revision::{Base, Unreadable, read_record};
use crate::rows::{self, Fields, Records, RowId, Rows};
use crate::section::Section;

/// A row that a rollback leaves as it is, because somebody has changed it since.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LeftOut {
    /// Which row.
    pub row: RowId,
    /// The number of the site revision that changed it last, or took it away.
    pub changed_in: u64,
}

/// What takes some site revisions back.
pub(crate) struct Reverse {
    /// The number of the head that all of it was held against.
    pub(crate) head: u64,
    /// The rows that go back.
    rows: Vec<GoesBack>,
    /// Those that do not, in the order of the records' names and then of the keys. It is every one of them: nothing else
    /// has these names later.
    pub(crate) left_out: Vec<LeftOut>,
}

struct GoesBack {
    row: RowId,
    /// The row as it was. `None` when there was none, so it is taken away.
    after: Option<Fields>,
    /// What it counts in a call and in a draft.
    bytes: usize,
}

impl Reverse {
    /// How many rows go back.
    pub(crate) const fn count(&self) -> usize {
        self.rows.len()
    }

    /// The changes that take them back, as many at a time as one call of a draft can bring.
    pub(crate) fn calls(&self) -> impl Iterator<Item = Vec<RowChange<'_>>> {
        let mut rest = &self.rows[..];
        std::iter::from_fn(move || {
            let mut bytes = 0;
            let fits = rest.iter().take(MOST_IN_A_CALL).take_while(|it| {
                bytes += it.bytes;
                bytes <= LARGEST_CALL
            });
            let (call, more) = rest.split_at(fits.count());
            rest = more;
            let call: Vec<_> = call.iter().map(GoesBack::change).collect();
            (!call.is_empty()).then_some(call)
        })
    }
}

impl GoesBack {
    fn change(&self) -> RowChange<'_> {
        change_to(&self.row, self.after.as_ref())
    }
}

const fn change_to<'a>(row: &'a RowId, after: Option<&'a Fields>) -> RowChange<'a> {
    RowChange {
        record: row.record.as_str(),
        key: row.key.as_str(),
        after,
        reason: None,
    }
}

/// Works out what takes the site revisions `first` to `last` back on the present head. They are the same for one alone.
///
/// Everything that a draft of it would be refused for is looked at here, but for its title and its id, and also whether there
/// is room for its plan. What is wrong with the site configuration then is for the plan to say. Nothing is stored. It
/// reads whole sections, so ask for it in a [read](kelva_base::store::Writer::read).
///
/// # Errors
///
/// [`NotReversed`].
pub(crate) fn reverse_of(
    rules: &Rules,
    moment: &Transaction<'_>,
    first: u64,
    last: u64,
) -> Result<Reverse, NotReversed> {
    if first == 0 || last < first {
        return Err(DraftRefused::NotInOrder { first, last }.into());
    }
    let base = Base::read(moment)?;
    let head = base.digests().ok_or(Unreadable::NeverPublished(last))?;
    let digests = |revision| read_record(moment, revision).map(|record| record.digests);
    // First, so that whoever asks for one that is not there is told of that one.
    let is = digests(last)?;
    let was = (first > 1).then(|| digests(first - 1)).transpose()?;
    let is_other = |section: &Section| {
        let was = Rows::of(moment, was.as_ref());
        !was.has_the_same(&Rows::of(moment, Some(&is)), *section)
    };
    let room = Room::of(rules.heaviest_load, first < last);
    let read = |of, section| rows::section(moment, of, section, |weight| room.take(weight));
    let (mut rows, mut missed) = (Vec::new(), Vec::new());
    // What a plan of the draft would load.
    let mut load = base.weight_with(&[])?;
    // The room of what stays in memory of the sections that are done.
    let mut kept = Vec::new();
    for section in Section::ALL.into_iter().filter(is_other) {
        let differing = differing(read(was.as_ref(), section)?, read(Some(&is), section)?)?;
        let held = room.take(differing.iter().map(|it| it.weight).sum())?;
        let (mut present, held_too) = read(Some(head), section)?;
        let mut stays = 0;
        for it in differing {
            let here = present.get_mut(&it.row.record);
            let here = here.and_then(|rows| rows.remove(&it.row.key));
            if here == it.was {
                continue;
            }
            let here = text_of(&it.row, here.as_ref())?;
            if here == it.is {
                load += it.weight;
                stays += it.weight;
                rows.push(it.goes_back(rules, section)?);
            } else {
                let it = Missed::of(it.row, section, it.is.as_deref(), here.as_deref());
                stays += it.weight();
                missed.push(it);
            }
        }
        drop((present, held_too, held));
        kept.push(room.take(stays)?);
    }
    Bound::ChangesInADraft.holds(rows.len())?;
    Bound::BytesInADraft.holds(rows.iter().map(|it| it.bytes).sum())?;
    if let Some(by) = more_than(rules.heaviest_load, load) {
        let of_several = room.of_several;
        return Err(NotReversed::TooLarge { by, of_several });
    }
    Ok(Reverse {
        head: head.revision(),
        rows,
        left_out: changed_last(moment, &room, missed, &is, head)?,
    })
}

/// A row that is not the same before the first revision and in the last one.
struct Differs {
    row: RowId,
    /// The row before the first one. `None` when there was none.
    was: Option<Fields>,
    /// The canonical text of the row in the last one. `None` when it has none.
    is: Option<String>,
    /// What the change back takes in memory, counted as in a plan.
    weight: usize,
    /// What it counts in a call and in a draft.
    bytes: usize,
}

impl Differs {
    fn of(row: RowId, was: Option<Fields>, is: Option<&Fields>) -> Result<Self, NotReversed> {
        let (before, is) = (text_of(&row, was.as_ref())?, text_of(&row, is)?);
        let texts = || before.iter().chain(&is);
        Ok(Self {
            weight: beside_the_fields(&row.key) + texts().map(|it| weight(it)).sum::<usize>(),
            bytes: row.key.len() + texts().map(String::len).sum::<usize>(),
            row,
            was,
            is,
        })
    }

    /// The change of a draft that this comes to, once it is sure that a draft can hold it.
    fn goes_back(self, rules: &Rules, section: Section) -> Result<GoesBack, NotReversed> {
        let mut declared = rules.declared.iter();
        let record = declared.find(|it| it.name == self.row.record && it.section == section);
        let record = record.ok_or_else(|| NotAChange::NoSuchRecord(shown(&self.row.record)));
        let checked = record.and_then(|it| change_to(&self.row, self.was.as_ref()).checked(it));
        let why = match checked {
            // The row that is there now can be longer than one that a draft can bring.
            Ok(_) if self.bytes > LARGEST_CALL => Some(NotAChange::TooLong),
            checked => checked.err(),
        };
        match why {
            Some(why) => Err(NotReversed::Row { row: self.row, why }),
            None => Ok(GoesBack {
                row: self.row,
                after: self.was,
                bytes: self.bytes,
            }),
        }
    }
}

/// Every row that the two versions of a section have differently. They and their room are gone then.
fn differing(
    (mut was, _held): (Records, Taken<'_>),
    (is, _held_too): (Records, Taken<'_>),
) -> Result<Vec<Differs>, NotReversed> {
    let mut all = Vec::new();
    for (record, rows) in is {
        for (key, is) in rows {
            let was = was.get_mut(&record).and_then(|rows| rows.remove(&key));
            if was.as_ref() != Some(&is) {
                let record = record.clone();
                all.push(Differs::of(RowId { record, key }, was, Some(&is))?);
            }
        }
    }
    // What is left are the rows that the later one does not have.
    for (record, rows) in was {
        for (key, was) in rows {
            let record = record.clone();
            all.push(Differs::of(RowId { record, key }, Some(was), None)?);
        }
    }
    Ok(all)
}

fn text_of(row: &RowId, fields: Option<&Fields>) -> Result<Option<String>, NotReversed> {
    // It was read from such a text.
    let text = fields.map(|it| write_row(it, MAX_BYTES, DEPTH_OF_A_ROW));
    text.transpose().map_err(|refused| NotReversed::Row {
        row: row.clone(),
        why: NotAChange::Form(refused),
    })
}

/// How much there may be in memory at a time, and how much of that is taken.
struct Room {
    most: usize,
    taken: Cell<usize>,
    /// Whether it is for several site revisions.
    of_several: bool,
}

/// So much of a [`Room`], until it is dropped.
struct Taken<'a> {
    room: &'a Room,
    weight: usize,
}

impl Room {
    const fn of(most: usize, of_several: bool) -> Self {
        let taken = Cell::new(0);
        Self {
            most,
            taken,
            of_several,
        }
    }

    fn take(&self, weight: usize) -> Result<Taken<'_>, NotReversed> {
        let taken = self.taken.get() + weight;
        if let Some(by) = more_than(self.most, taken) {
            let of_several = self.of_several;
            return Err(NotReversed::TooLarge { by, of_several });
        }
        self.taken.set(taken);
        Ok(Taken { room: self, weight })
    }
}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.room.taken.set(self.room.taken.get() - self.weight);
    }
}

/// Why no reverse of some site revisions was worked out. Nothing is stored then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotReversed {
    /// There are no such revisions, one of those that it needs cannot be read, or a draft cannot have as many changes or
    /// bytes.
    Draft(DraftRefused),
    /// This row would go back, and no draft can hold that: a node of another version has published it.
    Row {
        /// The row.
        row: RowId,
        /// Why.
        why: NotAChange,
    },
    /// Nobody can say which site revision has changed this row last, which would be left out.
    NoLastChange {
        /// The row.
        row: RowId,
    },
    /// The site configuration and what is to go back take more memory than there may be for one plan:
    /// [`HEAVIEST_LOAD`](crate::load::HEAVIEST_LOAD).
    TooLarge {
        /// By how many bytes.
        by: usize,
        /// Whether several site revisions were to go back. With fewer of them there can be room.
        of_several: bool,
    },
}

impl From<DraftRefused> for NotReversed {
    fn from(refused: DraftRefused) -> Self {
        Self::Draft(refused)
    }
}

impl From<Unreadable> for NotReversed {
    fn from(error: Unreadable) -> Self {
        Self::Draft(error.into())
    }
}

impl From<StoreError> for NotReversed {
    fn from(error: StoreError) -> Self {
        Self::Draft(error.into())
    }
}

impl fmt::Display for NotReversed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Draft(refused) => refused.fmt(f),
            Self::Row { row, why } => write!(f, "{row} cannot go back: {why}"),
            Self::NoLastChange { row } => write!(
                f,
                "{row} was changed since, and nobody can say in which site revision"
            ),
            Self::TooLarge { by, of_several } => {
                let by = megabytes(*by);
                write!(
                    f,
                    "the site configuration and what is to go back are {by} too large for one rollback. "
                )?;
                f.write_str(if *of_several {
                    "Roll fewer site revisions back at a time, the last ones first"
                } else {
                    "This site revision cannot be rolled back as a whole. Edit the rows that are to be as before, in \
                     more than one draft if need be"
                })
            }
        }
    }
}

impl Error for NotReversed {}
