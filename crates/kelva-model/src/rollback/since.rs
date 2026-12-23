//! Which site revision has changed a row last that a rollback leaves out.

use std::collections::BTreeMap;

use rusqlite::Transaction;

use super::{LeftOut, NotReversed, Room, text_of};
use crate::draft::made_in;
use crate::load::beside_the_fields;
use crate::revision::{Digests, Part, Unreadable, read_record};
use crate::rows::{self, RowId};
use crate::section::Section;

/// A row that the head has in another way than the last revision that is rolled back, with both as canonical text. `None` is
/// no row.
pub(super) struct Missed {
    row: RowId,
    section: Section,
    is: Option<String>,
    here: Option<String>,
}

impl Missed {
    pub(super) const fn of(
        row: RowId,
        section: Section,
        is: Option<String>,
        here: Option<String>,
    ) -> Self {
        Self {
            row,
            section,
            is,
            here,
        }
    }

    /// What it takes in memory.
    pub(super) fn weight(&self) -> usize {
        let texts = self.is.iter().chain(&self.here);
        beside_the_fields(&self.row.key) + texts.map(String::len).sum::<usize>()
    }

    fn name(&self) -> (&str, &str) {
        (&self.row.record, &self.row.key)
    }
}

/// Names each of these rows with the revision after `last` that has changed it last, up to `head`.
///
/// It goes from one revision to the next. The changes of the draft that became it say what it has made of a row. A change
/// can come to nothing, when a later one of the same draft has put the row back or when the head had it like that already, so
/// what counts is that the row is another one than before.
///
/// When that draft is not as it was published any more, the section itself is read. It has a digest of its own, and only
/// takes longer.
pub(super) fn changed_last(
    moment: &Transaction<'_>,
    room: &Room,
    mut missed: Vec<Missed>,
    last: &Digests,
    head: &Digests,
) -> Result<Vec<LeftOut>, NotReversed> {
    missed.sort_unstable_by(|one, other| one.row.cmp(&other.row));
    // How the last revision that was looked at has each row, and which one has made it so.
    let start = missed.iter_mut();
    let mut found: Vec<_> = start.map(|it| (it.is.take(), last.revision())).collect();
    let mut before = last.clone();
    for revision in last.revision() + 1..=head.revision() {
        if missed.is_empty() {
            break;
        }
        let digests = read_record(moment, revision)?.digests;
        let digest = |of: &Digests, section| of.cite(section).section_digest;
        let moved = Section::ALL.into_iter();
        let moved = moved.filter(|it| digest(&digests, *it) != digest(&before, *it));
        let moved: Vec<_> = moved.collect();
        let rows = || missed.iter().filter(|it| moved.contains(&it.section));
        if rows().next().is_some() {
            let made = made_in(moment, revision, rows().map(Missed::name))?;
            let made = match made {
                Some(made) => made,
                None => read_in(moment, room, &digests, &moved, rows())?,
            };
            for (it, found) in missed.iter().zip(&mut found) {
                if let Some(row) = made.get(&it.name()).filter(|row| **row != found.0) {
                    *found = (row.clone(), revision);
                }
            }
        }
        before = digests;
    }
    let all = missed.into_iter().zip(found);
    let all = all.map(|(it, (row, changed_in))| {
        if row == it.here {
            let row = it.row;
            return Ok(LeftOut { row, changed_in });
        }
        // The drafts and their entries go together, and what they say does not lead to what the head has.
        let (revision, part) = (head.revision(), Part::Section(it.section));
        Err(Unreadable::Altered { revision, part }.into())
    });
    all.collect()
}

/// How the revision with these digests has each of the rows. All of them are in these sections.
fn read_in<'a>(
    moment: &Transaction<'_>,
    room: &Room,
    of: &Digests,
    sections: &[Section],
    rows: impl Iterator<Item = &'a Missed> + Clone,
) -> Result<BTreeMap<(&'a str, &'a str), Option<String>>, NotReversed> {
    let mut found = BTreeMap::new();
    for section in sections {
        let mut wanted = rows.clone().filter(|it| it.section == *section).peekable();
        if wanted.peek().is_none() {
            continue;
        }
        let (records, _held) = rows::section(moment, Some(of), *section, |it| room.take(it))?;
        for it in wanted {
            let records = records.get(&it.row.record);
            let row = records.and_then(|rows| rows.get(&it.row.key));
            found.insert(it.name(), text_of(&it.row, row)?);
        }
    }
    Ok(found)
}
