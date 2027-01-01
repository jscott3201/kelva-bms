//! Which site revision has changed a row last, and whether the node file has made that revision.
//!
//! Whoever is about to change a row of the head for the node file asks this first, for all of the rows at once. Has a
//! person changed one since, then theirs stays. So a wrong [`ChangedBy::NodeFile`] would put the value of the file over
//! that of a person, and whatever is not certain is [`ChangedBy::NobodyCanSay`].
//!
//! When a row was changed, the sections say, each held against its digest, and never a draft. Whose revision that was,
//! the journal says, and never the name of the publisher: a person can be called like the node file.

use std::collections::BTreeMap;

use kelva_base::digest::Digest;
use kelva_base::store::StoreError;
use rusqlite::Transaction;

use super::{Digests, Lists, Unreadable, parts::expect_no_long_name, read_record};
use crate::draft::{RowDigest, digest_of_row, published_by};
use crate::plan::{Rules, record_of};
use crate::rows::{self, Records, RowId};
use crate::section::Section;

/// The last change of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LastChange {
    /// The number of the site revision that has made the row what it is there, or has taken it away. `None` when nobody
    /// can say, and then nobody can say whose it is either.
    pub site_revision: Option<u64>,
    /// Whose revision that is.
    pub by: ChangedBy,
}

/// Whose a site revision is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangedBy {
    /// That of the node file, when it had this digest.
    NodeFile(Digest),
    /// That of somebody else.
    SomebodyElse,
    /// Nobody can say. Whoever would write over the row if it were the node file's has to take it for one that a person
    /// has changed, and to leave it as it is.
    NobodyCanSay,
}

/// The most revisions that one question holds against the one before. One that leaves the sections of the rows as they
/// are takes 12 microseconds, so 10,000 of them take an eighth of a second.
pub const MOST_REVISIONS_BACK: u64 = 10_000;

/// The most bytes of sections that one question reads.
///
/// That is enough for more than 5,000 changes of a section with 256 points, and for about 300 of one with 5,000 points. Only
/// the revisions that change the section of a row count, and never those that change only other sections. For a row that
/// was changed longer ago the answer is that [nobody can say](ChangedBy::NobodyCanSay), and never that it is the node
/// file's.
///
/// The last section that is read can go past the limit, because its parts are read before anybody looks at how long they
/// are. One that a node has published has 8 MiB at most.
///
/// Measured until the limit was reached, with a release build on Linux, everything in memory and other builds running, the
/// longest of three runs:
///
/// | Every revision changes a section with | Changes | Seconds for all of its rows | For one |
/// | --- | --- | --- | --- |
/// | 256 points in as many parts | 5,216 | 10.5 | 6.1 |
/// | 256 points in 100 parts | 5,608 | 4.1 | 3.5 |
/// | 1,024 points in as many parts | 1,302 | 7.4 | 6.2 |
/// | 5,000 points in 100 parts | 300 | 2.8 | 1.9 |
/// | 20,000 rows of one short field | 159 | 9.5 | 4.1 |
/// | 2,400 rows of one short field, and always another one | 1,318 | 3.8 | 2.8 |
/// | 60 rows of 60,000 bytes | 36 | 1.3 | 0.8 |
///
/// So the text is not all that costs: many parts and many short rows take longer than a few long ones, because every part of
/// both sections is looked up and read, also one that no revision changed. To find the author of a revision that is an
/// answer takes up to 75 microseconds. A step of a start has 20 seconds, and a small box can take ten times as long as that
/// machine. The node file has 256 points at most, and each can be in a part of its own. There they would take all of the 20
/// seconds after about 1,000 changes, and six after 300.
pub const MOST_TEXT_BACK: usize = 128_000_000;

const NOT_KNOWN: LastChange = LastChange {
    site_revision: None,
    by: ChangedBy::NobodyCanSay,
};

/// How much further one question goes. Both are counts, so the same store always gives the same answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Left {
    /// How many revisions are still held against the one before.
    pub(crate) revisions: u64,
    /// How many bytes the sections may have together that are still read.
    pub(crate) text: usize,
}

impl Left {
    pub(crate) const AT_FIRST: Self = Self {
        revisions: MOST_REVISIONS_BACK,
        text: MOST_TEXT_BACK,
    };
}

/// The last change of each of these rows, up to the revision with these digests, which are those of the
/// [head](crate::rows::HeadRows::digests) as a rule. A row that is not there any more was changed last by the revision
/// that took it away, and one that came again by the one that brought it back, also when it is as it was before.
///
/// It goes back from one revision to the one before, holds only the sections against each other that have another digest,
/// and ends with the last answer. One section at a time is in memory. It takes as long as [that](MOST_TEXT_BACK) at most,
/// so ask for it in a [read](kelva_base::store::Writer::read), and never in a change.
///
/// # What nobody can say
///
/// There is an answer for every row that was asked for, and it is that nobody can say
///
/// - by whom it was changed, when the draft of that revision, or the one entry in the journal that its publication
///   writes, is not there or not as it was written,
/// - when it was changed, when a revision or a section on the way back is not as it was published, or when it was more
///   than [so many revisions](MOST_REVISIONS_BACK) or [so many bytes](MOST_TEXT_BACK) ago,
/// - either, for a row that no revision has ever had, and for one of a record that nobody has declared.
///
/// An entry of another draft that names the same revision is not looked for. Somebody who can write to the file can also
/// write an entry with a right hash, and the [check of the journal](kelva_base::journal::check_chain) finds that, and not
/// this. In the same way somebody can put another content with right digests in the place of a revision. That is noticed
/// for the revision that is the answer, because its entry names the digest, and not for the others on the way back. With
/// one of those replaced, a row that a person has changed can be called the node file's.
///
/// # Errors
///
/// [`StoreError`], when the store itself cannot be read. Something that is altered in it is no error.
pub fn last_changes<'a>(
    moment: &Transaction<'_>,
    of: &Digests,
    rows: impl IntoIterator<Item = &'a RowId>,
) -> Result<BTreeMap<&'a RowId, LastChange>, StoreError> {
    last_changes_by(
        &Rules::OF_THE_NODE,
        &mut { Left::AT_FIRST },
        moment,
        of,
        rows,
    )
}

/// The rows of one section that have no answer yet.
struct Open<'a> {
    section: Section,
    rows: Vec<&'a RowId>,
    /// How the revision that was looked at last has them, once its section was read.
    are: Option<Vec<RowDigest>>,
}

/// Why it does not go on with a section.
enum Stuck {
    /// The store cannot be read, and nobody has an answer.
    Store(StoreError),
    /// Nobody can say how its rows were before.
    Here,
}

impl From<Unreadable> for Stuck {
    fn from(error: Unreadable) -> Self {
        match error {
            Unreadable::Store(error) => Self::Store(error),
            _ => Self::Here,
        }
    }
}

/// Like [`last_changes`], by these rules and as far as this.
pub(crate) fn last_changes_by<'a>(
    rules: &Rules,
    left: &mut Left,
    moment: &Transaction<'_>,
    of: &Digests,
    rows: impl IntoIterator<Item = &'a RowId>,
) -> Result<BTreeMap<&'a RowId, LastChange>, StoreError> {
    let mut answers: BTreeMap<_, _> = rows.into_iter().map(|row| (row, NOT_KNOWN)).collect();
    let mut sections: BTreeMap<Section, Vec<&RowId>> = BTreeMap::new();
    for row in answers.keys() {
        // Nobody knows in which section to look for one that nobody has declared.
        if let Some(record) = record_of(rules.declared, row) {
            sections.entry(record.section).or_default().push(row);
        }
    }
    let open = |(section, rows)| Open {
        section,
        rows,
        are: None,
    };
    let mut open: Vec<_> = sections.into_iter().map(open).collect();
    match expect_no_long_name(moment, of) {
        Err(Unreadable::Store(error)) => return Err(error),
        Err(_) => return Ok(answers),
        Ok(()) => {}
    }
    let mut newer = of.clone();
    while !open.is_empty() && left.revisions > 0 {
        left.revisions -= 1;
        // The first one is held against nothing.
        let older = match newer.revision() {
            0 | 1 => None,
            number => match read_record(moment, number - 1) {
                Ok(older) => Some(older.digests),
                Err(Unreadable::Store(error)) => return Err(error),
                Err(_) => break,
            },
        };
        let mut changed = Vec::new();
        let mut still = Vec::with_capacity(open.len());
        for mut section in open {
            match section.goes_back(rules, moment, left, &newer, older.as_ref()) {
                Ok(rows) => {
                    changed.extend(rows);
                    if !section.rows.is_empty() {
                        still.push(section);
                    }
                }
                Err(Stuck::Store(error)) => return Err(error),
                Err(Stuck::Here) => {}
            }
        }
        open = still;
        if !changed.is_empty() {
            let last = LastChange {
                site_revision: Some(newer.revision()),
                by: published_by(moment, &newer)?,
            };
            answers.extend(changed.into_iter().map(|row| (row, last)));
        }
        let Some(older) = older else { break };
        newer = older;
    }
    Ok(answers)
}

impl<'a> Open<'a> {
    /// Holds the rows of `newer` against those of the revision before it, and gives the ones that it has changed. They
    /// are not among the open ones any more.
    fn goes_back(
        &mut self,
        rules: &Rules,
        moment: &Transaction<'_>,
        left: &mut Left,
        newer: &Digests,
        older: Option<&Digests>,
    ) -> Result<Vec<&'a RowId>, Stuck> {
        let digest = |of: &Digests| of.cite(self.section).section_digest;
        if older.is_some_and(|older| digest(older) == digest(newer)) {
            return Ok(Vec::new());
        }
        let are = match self.are.take() {
            Some(are) => are,
            None => self.read(rules, moment, left, newer)?,
        };
        let were = match older {
            Some(older) => self.read(rules, moment, left, older)?,
            None => vec![None; self.rows.len()],
        };
        let (mut changed, mut rows, mut same) = (Vec::new(), Vec::new(), Vec::new());
        for ((row, is), was) in self.rows.drain(..).zip(are).zip(were) {
            if is == was {
                rows.push(row);
                same.push(was);
            } else {
                changed.push(row);
            }
        }
        (self.rows, self.are) = (rows, Some(same));
        Ok(changed)
    }

    /// How the revision with these digests has the open rows.
    fn read(
        &self,
        rules: &Rules,
        moment: &Transaction<'_>,
        left: &mut Left,
        of: &Digests,
    ) -> Result<Vec<RowDigest>, Stuck> {
        let lists = Lists::read_more(moment, of, [self.section])?;
        let (records, ()) = lists.rows(moment, self.section, |document| {
            let rest = left.text.checked_sub(document.length());
            left.text = rest.ok_or(Stuck::Here)?;
            // No node has published one that is heavier, and it could take all the memory that there is.
            let is_too_heavy = document.weight() > rules.heaviest_head;
            if is_too_heavy {
                Err(Stuck::Here)
            } else {
                Ok(())
            }
        })?;
        let rows = self.rows.iter().map(|row| digest_in(&records, row));
        rows.collect()
    }
}

/// The digest of a row in these records, and `None` for one that is not there.
fn digest_in(records: &Records, row: &RowId) -> Result<RowDigest, Stuck> {
    let fields = records.get(&row.record).and_then(|rows| rows.get(&row.key));
    let text = rows::text_of(fields).map_err(|_| Stuck::Here)?;
    Ok(digest_of_row(text.as_deref()))
}
