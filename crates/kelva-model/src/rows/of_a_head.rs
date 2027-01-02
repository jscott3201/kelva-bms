//! The rows of the head, for whoever holds them against others or builds a part of the node from them.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;

use kelva_base::store::StoreError;
use rusqlite::Transaction;

use super::{RowId, SiteRows};
use crate::load::by_itself;
use crate::plan::{Rules, megabytes, more_than};
use crate::revision::{Digests, Lists, Unreadable, head_record};
use crate::section::Section;

/// The rows that some sections of the head have, with what names that head.
///
/// The two were read in one moment and are not taken apart, so the rows are always those of this revision. Each section was
/// held against its digest. Its debug form does not show what the rows say.
#[derive(Clone, PartialEq, Eq)]
pub struct HeadRows {
    pub(super) head: Option<Digests>,
    pub(super) sections: BTreeSet<Section>,
    pub(super) rows: SiteRows,
    /// What the sections take in memory, as a plan counts them.
    pub(super) weight: usize,
}

impl HeadRows {
    /// Those of the present head in these sections, and in no other one. A site without a revision has none, and that is no
    /// error.
    ///
    /// A record that nobody has declared comes along as it is, in whatever section it stands: the
    /// [check of the rows](crate::check::of_rows) has a finding for each of its rows. When two sections have such a record of
    /// the same name, one row of each key is there.
    ///
    /// It reads whole sections, one after the other, and what they take in memory is counted before anything is built of
    /// them, like [all that a plan loads](crate::load) and with the same limit. A head that a node with this limit has
    /// published is always inside of it. So ask for it in a [read](kelva_base::store::Writer::read), and never in a change.
    ///
    /// # Errors
    ///
    /// [`HeadNotRead`]. A section that is not asked for is not read, so whatever is wrong there is none.
    pub fn read(moment: &Transaction<'_>, sections: &[Section]) -> Result<Self, HeadNotRead> {
        Self::read_by(&Rules::OF_THE_NODE, moment, sections)
    }

    /// Like [`read`](Self::read), by these rules.
    pub(crate) fn read_by(
        rules: &Rules,
        moment: &Transaction<'_>,
        sections: &[Section],
    ) -> Result<Self, HeadNotRead> {
        let head = head_record(moment)?.map(|head| head.digests);
        let sections: BTreeSet<_> = sections.iter().copied().collect();
        let (mut rows, mut weight, mut beside) = (SiteRows::new(), 0, 0);
        let lists = head
            .as_ref()
            .map(|head| Lists::read(moment, head, sections.iter().copied()));
        let lists = lists.transpose()?;
        let fits = |taken| match more_than(rules.heaviest_load, taken) {
            Some(by) => Err(HeadNotRead::TooLarge { by }),
            None => Ok(taken),
        };
        for is_in in &sections {
            let Some(lists) = &lists else { break };
            let (records, _) = lists.rows(moment, *is_in, |document| {
                weight += document.weight();
                fits(weight + beside)
            })?;
            for (record, of_record) in &records {
                let mut declared = rules.declared.iter();
                let elsewhere = declared.find(|it| it.name == *record && it.section != *is_in);
                if let Some(declared) = elsewhere {
                    return Err(HeadNotRead::OutsideItsSection {
                        record: declared.name,
                        is_in: *is_in,
                        belongs_to: declared.section,
                    });
                }
                beside += of_record.len() * by_itself(record);
            }
            fits(weight + beside)?;
            for (record, of_record) in records {
                for (key, fields) in of_record {
                    let record = record.clone();
                    rows.entry(RowId { record, key }).or_insert(fields);
                }
            }
        }
        Ok(Self {
            head,
            sections,
            rows,
            weight,
        })
    }

    /// What names the head. `None` when nothing was published.
    #[must_use]
    pub const fn digests(&self) -> Option<&Digests> {
        self.head.as_ref()
    }

    /// The rows of the sections that were asked for.
    #[must_use]
    pub const fn rows(&self) -> &SiteRows {
        &self.rows
    }
}

/// Without what the rows say, because this goes into the log.
impl fmt::Debug for HeadRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeadRows")
            .field("head", &self.head)
            .field("sections", &self.sections)
            .field("rows", &self.rows.len())
            .finish_non_exhaustive()
    }
}

/// Why nobody has the rows of the head. None of them is given out then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadNotRead {
    /// The head or one of the sections cannot be read, or is not as it was published.
    Unreadable(Unreadable),
    /// A section has rows of a record that belongs to another one. Everybody who looks for them looks there, so nobody
    /// would see that these are in force as well.
    OutsideItsSection {
        /// The name of the record.
        record: &'static str,
        /// The section that has the rows.
        is_in: Section,
        /// The one that the record is declared for.
        belongs_to: Section,
    },
    /// The sections take more memory than there may be for one plan: [`HEAVIEST_LOAD`](crate::load::HEAVIEST_LOAD).
    TooLarge {
        /// By how many bytes at least.
        by: usize,
    },
}

impl From<Unreadable> for HeadNotRead {
    fn from(error: Unreadable) -> Self {
        Self::Unreadable(error)
    }
}

impl From<StoreError> for HeadNotRead {
    fn from(error: StoreError) -> Self {
        Self::Unreadable(error.into())
    }
}

impl fmt::Display for HeadNotRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => error.fmt(f),
            Self::OutsideItsSection {
                record,
                is_in,
                belongs_to,
            } => write!(
                f,
                "the section {} of the site configuration has rows of the record {record}, which belongs to the section {}",
                is_in.name(),
                belongs_to.name()
            ),
            Self::TooLarge { by } => write!(
                f,
                "the site configuration is {} larger than a node can read at a time",
                megabytes(*by)
            ),
        }
    }
}

impl Error for HeadNotRead {}
