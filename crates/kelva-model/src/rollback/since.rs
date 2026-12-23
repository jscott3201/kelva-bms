//! Which site revision has changed a row last that a rollback leaves out.

use rusqlite::Transaction;

use super::{LeftOut, NotReversed, Room, text_of};
use crate::draft::{RowDigest, RowDigests, digest_of_row, made_in};
use crate::load::beside_the_fields;
use crate::revision::{Digests, read_record};
use crate::rows::{self, RowId};
use crate::section::Section;

/// A row that the head has in another way than the last revision that is rolled back. How either has it is only compared, so
/// the digests are enough: a row can have been far longer in between, and there can be many of them.
pub(super) struct Missed {
    row: RowId,
    section: Section,
    is: RowDigest,
    here: RowDigest,
}

impl Missed {
    /// With the canonical text of the row in either of them, and `None` for no row.
    pub(super) fn of(row: RowId, section: Section, is: Option<&str>, here: Option<&str>) -> Self {
        let [is, here] = [is, here].map(digest_of_row);
        Self {
            row,
            section,
            is,
            here,
        }
    }

    /// What it takes in memory. The digests have their place in what is counted beside the fields.
    pub(super) const fn weight(&self) -> usize {
        beside_the_fields(self.row.key.as_str())
    }

    fn name(&self) -> (&str, &str) {
        (&self.row.record, &self.row.key)
    }
}

/// How the last revision that was looked at has a row, and the number of the one that has made it so.
type Found = (RowDigest, u64);

/// Names each of these rows with the revision after `last` that has changed it last, up to `head`.
///
/// It goes from one revision to the next. The changes of the draft that became it say what it has made of a row. A change
/// can come to nothing, when a later one of the same draft has put the row back or when the head had it like that already, so
/// what counts is that the row is another one than before.
///
/// When that draft is not as it was published any more, the section itself is read. It has a digest of its own, and only
/// takes longer. Somebody can also have altered a draft and its entry alike, so that they go together. When a row does not
/// end as the head has it because of that, all of it is worked out once more, from the sections alone. When each one still
/// ends so, nobody notices, and a wrong revision can be named.
pub(super) fn changed_last(
    moment: &Transaction<'_>,
    room: &Room,
    mut missed: Vec<Missed>,
    last: &Digests,
    head: &Digests,
) -> Result<Vec<LeftOut>, NotReversed> {
    if missed.is_empty() {
        return Ok(Vec::new());
    }
    // Rows of one name in two sections stay in the order of the sections.
    missed.sort_by(|one, other| one.row.cmp(&other.row));
    let walk = |by_drafts| walk(moment, room, &missed, [last, head], by_drafts);
    let astray = |found: &[Found]| {
        let mut all = found.iter().zip(&missed);
        all.find_map(|(it, row)| (it.0 != row.here).then(|| row.row.clone()))
    };
    let mut found = walk(true)?;
    if astray(&found).is_some() {
        found = walk(false)?;
        // Nothing is known to get here. Each section is looked at by itself, and the last time that it has moved it is read
        // with the digest that the head has for it.
        if let Some(row) = astray(&found) {
            return Err(NotReversed::NoLastChange { row });
        }
    }
    let all = missed.into_iter().zip(found);
    let all = all.map(|(it, (_, changed_in))| LeftOut {
        row: it.row,
        changed_in,
    });
    Ok(all.collect())
}

/// Goes from the revision `last` to the `head`. It asks the drafts, or only the sections.
fn walk(
    moment: &Transaction<'_>,
    room: &Room,
    missed: &[Missed],
    [last, head]: [&Digests; 2],
    by_drafts: bool,
) -> Result<Vec<Found>, NotReversed> {
    let mut found: Vec<Found> = missed.iter().map(|it| (it.is, last.revision())).collect();
    let mut before = last.clone();
    for revision in last.revision() + 1..=head.revision() {
        let digests = read_record(moment, revision)?.digests;
        let digest = |of: &Digests, section| of.cite(section).section_digest;
        let moved = Section::ALL.into_iter();
        let moved = moved.filter(|it| digest(&digests, *it) != digest(&before, *it));
        let moved = moved.filter(|section| missed.iter().any(|it| it.section == *section));
        let moved: Vec<_> = moved.collect();
        let by_draft = if by_drafts && !moved.is_empty() {
            let rows = missed.iter().filter(|it| moved.contains(&it.section));
            made_in(moment, revision, rows.map(Missed::name))?
        } else {
            None
        };
        for section in moved {
            let read;
            let made = if let Some(made) = &by_draft {
                made
            } else {
                read = read_in(moment, room, &digests, section, missed)?;
                &read
            };
            let rows = missed.iter().zip(&mut found);
            for (it, found) in rows.filter(|(it, _)| it.section == section) {
                if let Some(row) = made.get(&it.name()).filter(|row| **row != found.0) {
                    *found = (*row, revision);
                }
            }
        }
        before = digests;
    }
    Ok(found)
}

/// How the revision with these digests has each of the rows that are of this section.
fn read_in<'a>(
    moment: &Transaction<'_>,
    room: &Room,
    of: &Digests,
    section: Section,
    missed: &'a [Missed],
) -> Result<RowDigests<'a>, NotReversed> {
    let (records, _held) = rows::section(moment, Some(of), section, |it| room.take(it))?;
    let wanted = missed.iter().filter(|it| it.section == section);
    let found = wanted.map(|it| {
        let records = records.get(&it.row.record);
        let row = text_of(&it.row, records.and_then(|rows| rows.get(&it.row.key)))?;
        Ok((it.name(), digest_of_row(row.as_deref())))
    });
    found.collect()
}
