//! What differs between the rows of the head and those that somebody wants there.
//!
//! It is what the [plan](crate::plan) of a draft with these changes shows, for somebody who has the rows and no draft yet. So
//! whoever tells of the difference before anything is stored uses the words of the plan. For the log it has
//! [words of its own](Difference::in_words), which name nobody.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use serde_json::Value;

use super::{Fields, HeadRows, RowId, SiteRows, text_of};
use crate::canonical::{self, Reason, Refused};
use crate::draft::{Bound, DraftRefused, LARGEST_CALL, NotAChange, RowChange, in_calls};
use crate::load::{beside_the_fields, weight};
use crate::plan::{PlannedRow, Rules, in_words, megabytes, more_than, record_of};
use crate::record::{Classes, RECORDS, shown};
use crate::revision::Digests;
use crate::section::Section;

/// The rows that a draft has to change so that the head has the wanted ones. Its debug form does not show what they say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    read_in: Option<u64>,
    rows: Vec<PlannedRow>,
    /// How many of the rows each call brings.
    calls: Vec<usize>,
}

impl Difference {
    /// What makes the rows of this head to the `wanted` ones. A row of the head that is not among those goes away.
    ///
    /// Two rows are the same when they have the same [canonical] text, as in a draft: `1.0` is `1` there. A
    /// field that is `null` is none that is left out, and no draft can hold it. What is the same in both is not looked at any
    /// further, whatever it is.
    ///
    /// What a draft or its plan would be refused for because of one of the rows or of how much they are is known here, before
    /// anything is stored. Only the plan finds that a section would have more than [`MAX_BYTES`](canonical::MAX_BYTES), or that
    /// the whole head would be too large, and nothing is published then. What is wrong with the site configuration is for the
    /// [check](crate::check::of_rows) to say.
    ///
    /// It takes the rows of the head, so that nobody has them in memory while the difference is published.
    ///
    /// # Errors
    ///
    /// [`NoDifference`].
    pub fn of(head: HeadRows, wanted: &SiteRows) -> Result<Self, NoDifference> {
        Self::of_by(&Rules::OF_THE_NODE, head, wanted)
    }

    /// Like [`of`](Self::of), by these rules.
    pub(crate) fn of_by(
        rules: &Rules,
        head: HeadRows,
        wanted: &SiteRows,
    ) -> Result<Self, NoDifference> {
        let read_in = head.head.as_ref().map(Digests::revision);
        let here = head.rows.into_iter();
        let mut both: BTreeMap<RowId, (Option<Fields>, Option<&Fields>)> =
            here.map(|(row, is)| (row, (Some(is), None))).collect();
        for (row, after) in wanted {
            both.entry(row.clone()).or_default().1 = Some(after);
        }
        // What a plan of the draft would load, but for the sections that were not asked for.
        let mut load = head.weight;
        let (mut rows, mut bytes) = (Vec::new(), Vec::new());
        for (row, (before, after)) in both {
            if before.as_ref() == after {
                continue;
            }
            let refused = |why| {
                let row = row.clone();
                NoDifference::Row { row, why }
            };
            let record = record_of(rules.declared, &row);
            let record =
                record.ok_or_else(|| refused(NotAChange::NoSuchRecord(shown(&row.record))))?;
            if !head.sections.contains(&record.section) {
                let section = record.section;
                return Err(NoDifference::NotRead { row, section });
            }
            let after = RowChange::to(&row, after).checked(record);
            let after = after.map_err(refused)?;
            let is = text_of(before.as_ref()).map_err(|form| refused(NotAChange::Form(form)))?;
            if is == after {
                continue;
            }
            let texts = || is.iter().chain(&after);
            let length = row.key.len() + texts().map(String::len).sum::<usize>();
            if length > LARGEST_CALL {
                return Err(refused(NotAChange::TooLong));
            }
            load += beside_the_fields(&row.key) + texts().map(|it| weight(it)).sum::<usize>();
            if let Some(by) = more_than(rules.heaviest_load, load) {
                return Err(NoDifference::TooLarge { by });
            }
            // As a draft gives it back, so that a number that is written in another way is no other one.
            let after = after.as_deref().map(fields_of).transpose();
            let after = after.map_err(|form| refused(NotAChange::Form(form)))?;
            bytes.push(length);
            rows.push(PlannedRow {
                read_in,
                read: before.clone(),
                classes: Classes::of(Some(record), before.as_ref(), after.as_ref()),
                before,
                after,
                row,
            });
        }
        Bound::ChangesInADraft.holds(rows.len())?;
        Bound::BytesInADraft.holds(bytes.iter().sum())?;
        Ok(Self {
            read_in,
            rows,
            calls: in_calls(bytes.into_iter()),
        })
    }

    /// The site revision that the difference is held against, for the [filler](crate::draft::filling::Filler::open) of a
    /// draft. `None` when there was none.
    #[must_use]
    pub const fn read_in(&self) -> Option<u64> {
        self.read_in
    }

    /// Every row that differs, in the order of the records' names and then of the keys. There is none when the head is as it
    /// is wanted.
    #[must_use]
    pub fn rows(&self) -> &[PlannedRow] {
        &self.rows
    }

    /// The same as changes, as many at a time as one [call](crate::draft::filling::Filler::add) of a draft can bring, and
    /// always in the same order.
    pub fn calls(&self) -> impl Iterator<Item = Vec<RowChange<'_>>> {
        let mut rows = self.rows.iter();
        self.calls.iter().map(move |count| {
            let call = rows.by_ref().take(*count);
            call.map(|it| RowChange::to(&it.row, it.after.as_ref()))
                .collect()
        })
    }

    /// What it changes, as lines for the log and for whoever only looks at a file: one for each row with its record, its key
    /// and each field that changes, before and after. The rows with the strongest [class](crate::record::ChangeClass) come
    /// first, and after 100 of them one more line says how many are left of each record. A new row and one that is removed
    /// are their record and key, and the first revision of a site is one line with its counts. There is none without a
    /// difference.
    ///
    /// Of a name and of a reason a line says only that they changed, because either can name a person. Nothing in a line is
    /// unsafe to show, and it has an end whatever the rows say.
    #[must_use]
    pub fn in_words(&self) -> Vec<String> {
        in_words(RECORDS, self.read_in.is_none(), &self.rows)
    }
}

fn fields_of(text: &str) -> Result<Fields, Refused> {
    match canonical::read(text)? {
        Value::Object(fields) => Ok(fields),
        _ => Err(Refused {
            reason: Reason::NotJson,
            at: None,
        }),
    }
}

/// Why no draft can make the wanted rows of the head. Nothing is stored then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoDifference {
    /// This row would change, and no draft can hold that.
    Row {
        /// The row.
        row: RowId,
        /// Why.
        why: NotAChange,
    },
    /// This row is wanted in a section that was not read of the head. Nobody knows whether it is there already.
    NotRead {
        /// The row.
        row: RowId,
        /// The section that it belongs to.
        section: Section,
    },
    /// No draft can have as many changes or bytes.
    Draft(DraftRefused),
    /// The head and the changes take more memory than there may be for one plan:
    /// [`HEAVIEST_LOAD`](crate::load::HEAVIEST_LOAD).
    TooLarge {
        /// By how many bytes at least.
        by: usize,
    },
}

impl From<DraftRefused> for NoDifference {
    fn from(refused: DraftRefused) -> Self {
        Self::Draft(refused)
    }
}

impl fmt::Display for NoDifference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Row { row, why } => write!(f, "{row} cannot be changed: {why}"),
            Self::NotRead { row, section } => write!(
                f,
                "{row} is wanted, and the section {} of the site configuration was not read",
                section.name()
            ),
            Self::Draft(refused) => refused.fmt(f),
            Self::TooLarge { by } => write!(
                f,
                "the site configuration and what is to change are {} too large for one plan",
                megabytes(*by)
            ),
        }
    }
}

impl Error for NoDifference {}
