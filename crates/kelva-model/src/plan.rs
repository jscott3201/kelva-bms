//! What a draft would do to the site configuration, and what is published of it.
//!
//! [`plan`] is a dry run: it compares, checks and changes nothing. It puts the changes of a draft on the head, compares
//! the two row by row, and checks the result [as a whole](crate::check). Nothing of it is stored. It is named by a
//! [`PlanToken`]: the draft and its revision, and the head and its digest.
//!
//! [`to_publish`] takes that name back from whoever has read the plan and wants it published. It gives the sections of
//! the next revision, or says why there is none.
//!
//! # A head that moved
//!
//! A plan is not refused only because there is another head by now:
//!
//! - **The new head changed a row that the draft changes.** The draft is refused with those rows, also when the head has
//!   made of one just what the draft wants. Somebody has decided something about the row that the plan did not show.
//! - **It changed other rows.** The changes of the draft are put on the new head, and all of it is checked again. A
//!   draft that gives somebody a role is refused when the new head has removed the role, although no row is in both.
//!
//! A row can also have moved between the edit and the plan. That blocks nothing, and the plan shows
//! [three values](PlannedField) there: what the author read, what the head has by now, and what the draft would set. It
//! goes on doing so when the author edits the row once more, until those changes are taken back and made again.
//!
//! The sections that come out belong to one head, which comes with them. [`publish`](crate::revision::publish) refuses
//! them on any other one, and [`published`](crate::draft::published) refuses a draft that somebody has changed since.
//! Both are in one change of the store, and so nothing can move in between that nobody notices. Whoever is refused
//! there asks here again.
//!
//! # Other drafts
//!
//! [Another open draft](OtherDrafts) that changes the same row is named in the plan. It blocks nothing: the first one that
//! is published wins, and the plan of the other shows then that the row is another.

mod compared;
mod others;
mod shown;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;

use kelva_base::digest::Digest;
use kelva_base::id::DraftId;
use kelva_base::store::StoreError;
use rusqlite::Transaction;
use serde_json::Value;

pub use self::others::{MOST_CHANGES, MOST_DRAFTS, OtherDraft, OtherDrafts};
use crate::canonical::{MAX_BYTES, MAX_VALUES, Reason};
use crate::check::{Finding, Listed, Place, Problem, check, not_checked};
use crate::document::{DocumentRefused, SectionDocument};
use crate::draft::{self, DraftRef, DraftRefused, Drafted};
use crate::record::{RECORDS, Record};
use crate::revision::{self, Digests, Unreadable};
use crate::rows::{self, Fields, RowId, Rows};
use crate::section::Section;

/// A revision that somebody has seen as the head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadRef {
    /// Its number.
    pub revision: u64,
    /// Its digest.
    pub digest: Digest,
}

impl From<&Digests> for HeadRef {
    fn from(digests: &Digests) -> Self {
        Self {
            revision: digests.revision(),
            digest: digests.digest(),
        }
    }
}

/// What names a plan. The same four values name the same comparison for as long as the store of the site only goes on.
/// One that was restored goes back, and then a draft can come to the same revision with other changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanToken {
    /// The draft, and the revision of it that was planned.
    pub draft: DraftRef,
    /// The head that it was planned on. `None` when nothing was published yet.
    pub head: Option<HeadRef>,
}

/// What a draft would do. As text it is a difference that a person can read. Its debug form shows neither the title nor
/// what a row says.
#[derive(Clone, PartialEq, Eq)]
pub struct Plan {
    /// What names it.
    pub token: PlanToken,
    /// The title of the draft.
    pub title: String,
    /// Every row that the draft changes, in the order of the records' names and then of the keys.
    pub rows: Vec<PlannedRow>,
    /// Why the draft cannot be published as it is. Without any it can be, unless it [changes
    /// nothing](Self::changes_nothing) or something moves.
    pub findings: Listed<Finding>,
    /// Where the draft puts something that nobody can check yet: the id of a thing that no revision holds, or a word of
    /// a list that is not known here. Only the form of it, and the kind of an id, was checked.
    pub not_checked: Listed<Place>,
    /// The other open drafts that change one of the rows. They block nothing.
    pub other_drafts: OtherDrafts,
}

impl Plan {
    /// Whether the head has every row as the draft wants it. There is nothing to publish then.
    #[must_use]
    pub fn changes_nothing(&self) -> bool {
        self.rows.iter().all(|row| row.before == row.after)
    }
}

/// Without the title and the rows, because this goes into the log.
impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan")
            .field("token", &self.token)
            .field("rows", &self.rows.len())
            .field("findings", &self.findings)
            .field("not_checked", &self.not_checked)
            .field("other_drafts", &self.other_drafts)
            .finish_non_exhaustive()
    }
}

/// A row that a draft changes. Its debug form does not show what the row says.
#[derive(Clone, PartialEq, Eq)]
pub struct PlannedRow {
    /// Which row.
    pub row: RowId,
    /// The site revision in which the author read the row, before the draft changed it for the first time. `None` when
    /// there was none.
    pub read_in: Option<u64>,
    /// The row as it is there. `None` when there was none.
    pub read: Option<Fields>,
    /// The row that the head has. `None` when it has none.
    pub before: Option<Fields>,
    /// The row that the draft makes of it. `None` when it takes the row away.
    pub after: Option<Fields>,
}

/// A field of a row, with what it says in each of the three. `None` where it is not there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PlannedField<'a> {
    /// Its name.
    pub name: &'a str,
    /// What the author read.
    pub read: Option<&'a Value>,
    /// What the head has.
    pub before: Option<&'a Value>,
    /// What the draft would set.
    pub after: Option<&'a Value>,
}

impl PlannedRow {
    /// Every field of which the three rows do not all say the same, by their names.
    pub fn fields(&self) -> impl Iterator<Item = PlannedField<'_>> {
        let rows = [&self.read, &self.before, &self.after].map(Option::as_ref);
        let names = rows.into_iter().flatten().flat_map(Fields::keys);
        let names: BTreeSet<_> = names.collect();
        let fields = names.into_iter().map(move |name| {
            let [read, before, after] = rows.map(|row| row.and_then(|row| row.get(name)));
            PlannedField {
                name,
                read,
                before,
                after,
            }
        });
        fields.filter(|it| it.read != it.before || it.before != it.after)
    }

    /// Whether the head has another row there than the one that the author read. Whoever publishes the plan undoes what
    /// somebody has done to it since.
    #[must_use]
    pub fn has_moved(&self) -> bool {
        self.read != self.before
    }
}

/// Without what the row says, because this goes into the log.
impl fmt::Debug for PlannedRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PlannedRow")
            .field("row", &self.row)
            .field("read_in", &self.read_in)
            .field("has_moved", &self.has_moved())
            .finish_non_exhaustive()
    }
}

/// What is to be published of a draft. Its debug form does not show what the sections say.
#[derive(Clone, PartialEq, Eq)]
pub struct ToPublish {
    /// The draft, and the revision of it that the sections were made from. [`published`](crate::draft::published) takes
    /// this one: a newer one can have changes that are not in them.
    pub draft: DraftRef,
    /// The number of the head that the sections are for: the base of the
    /// [publication](crate::revision::Publication::base).
    pub base: Option<u64>,
    /// The sections that are other ones then, each whole.
    pub sections: Vec<SectionDocument>,
}

/// Without what the sections say, because this goes into the log.
impl fmt::Debug for ToPublish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sections = self.sections.iter();
        let sections = sections.map(|it| (it.section(), it.digest()));
        f.debug_struct("ToPublish")
            .field("draft", &self.draft)
            .field("base", &self.base)
            .field("sections", &sections.collect::<Vec<_>>())
            .finish()
    }
}

/// The plan of the draft with this id, as it is now, on the head.
///
/// It reads whole sections, and the changes of other drafts. Ask for it in a [read](kelva_base::store::Writer::read),
/// which keeps nobody from writing, and never in a change.
///
/// # Errors
///
/// [`PlanRefused::Draft`] when the draft is not open or cannot be read, [`PlanRefused::Unreadable`] when the head cannot,
/// and [`PlanRefused::Content`]. What is wrong with the changes themselves is in the [findings](Plan::findings).
pub fn plan(moment: &Transaction<'_>, draft: DraftId) -> Result<Plan, PlanRefused> {
    plan_of(RECORDS, moment, draft)
}

/// Like [`plan`], for the rows of these records.
pub(crate) fn plan_of(
    declared: &[Record],
    moment: &Transaction<'_>,
    draft: DraftId,
) -> Result<Plan, PlanRefused> {
    let found = draft::read_open(moment, draft)?;
    let head = head_of(moment)?;
    let mut site = Rows::of(moment, head.as_ref());
    // Once, for both times that the changes are read.
    draft::size(moment, draft)?;
    let drafted = draft::drafted(moment, draft)?;

    let mut open_ends = Listed::default();
    for (row, Drafted { after, .. }) in &drafted {
        let record = record_of(declared, row);
        let after = record.zip(after.as_ref());
        let places = after.map(|(record, after)| not_checked(declared, record, &row.key, after));
        open_ends.extend(places.into_iter().flatten());
    }
    let mut before = Vec::with_capacity(drafted.len());
    for row in drafted.keys() {
        before.push(row_of(declared, &mut site, row)?.cloned());
    }
    let (_, findings) = changed(declared, site, drafted, head.as_ref())?;
    // The rows went into the site, which is gone by now. To have them twice at a time would double the memory.
    let rows = draft::drafted(moment, draft)?.into_iter().zip(before);
    let rows = rows.map(|((row, drafted), before)| PlannedRow {
        row,
        read_in: drafted.read_in,
        read: drafted.read,
        before,
        after: drafted.after,
    });
    let rows: Vec<_> = rows.collect();
    Ok(Plan {
        token: PlanToken {
            draft: found.at,
            head: head.as_ref().map(HeadRef::from),
        },
        title: found.title,
        other_drafts: others::find(moment, draft, &rows)?,
        rows,
        findings,
        not_checked: open_ends,
    })
}

/// The sections to publish for the plan with this name, on the head that there is now.
///
/// It reads whole sections, so ask for them in a [read](kelva_base::store::Writer::read) and not in the change that
/// publishes them.
///
/// On a head that moved, any finding refuses, whether the plan had it or not. This does not look at whether the class of
/// the change and its impact are still those that the person has approved, because nobody works them out yet. Whoever
/// does (AIO-725) compares them here, and refuses when one is another by now.
///
/// # Errors
///
/// [`PlanRefused`]. What may be published is planned again then.
pub fn to_publish(moment: &Transaction<'_>, plan: &PlanToken) -> Result<ToPublish, PlanRefused> {
    to_publish_of(RECORDS, moment, plan)
}

/// Like [`to_publish`], for the rows of these records.
pub(crate) fn to_publish_of(
    declared: &[Record],
    moment: &Transaction<'_>,
    plan: &PlanToken,
) -> Result<ToPublish, PlanRefused> {
    draft::expect_open(moment, plan.draft)?;
    let head = head_of(moment)?;
    // It is looked at also when it is still the head: a digest that is not its own is no plan of this site.
    let planned_on = match plan.head {
        None => None,
        Some(HeadRef { revision, digest }) => {
            let digests = revision::read_record(moment, revision)?.digests;
            if digests.digest() != digest {
                return Err(PlanRefused::OtherHead(revision));
            }
            Some(digests)
        }
    };
    draft::size(moment, plan.draft.id)?;
    let drafted = draft::drafted(moment, plan.draft.id)?;
    let base = head.as_ref().map(Digests::revision);
    let mut site = Rows::of(moment, head.as_ref());
    if planned_on != head {
        let mut old = Rows::of(moment, planned_on.as_ref());
        let mut shared = Listed::default();
        for row in drafted.keys() {
            if row_of(declared, &mut old, row)? != row_of(declared, &mut site, row)? {
                shared.extend([row.clone()]);
            }
        }
        if !shared.is_empty() {
            return Err(PlanRefused::SameRows {
                head: base,
                rows: shared,
            });
        }
    }
    let (sections, findings) = changed(declared, site, drafted, head.as_ref())?;
    if !findings.is_empty() {
        return Err(PlanRefused::NotValid {
            head: base,
            findings,
        });
    }
    if sections.is_empty() {
        return Err(PlanRefused::NothingToChange);
    }
    let draft = plan.draft;
    Ok(ToPublish {
        draft,
        base,
        sections,
    })
}

/// Puts what was drafted on `site`, which has the rows of `head`, and checks all of it. The sections that are other ones
/// then come out when there is no finding.
fn changed(
    declared: &[Record],
    site: Rows<'_, '_>,
    drafted: BTreeMap<RowId, Drafted>,
    head: Option<&Digests>,
) -> Result<(Vec<SectionDocument>, Listed<Finding>), PlanRefused> {
    let mut site = site.all()?;
    let mut touched = BTreeSet::new();
    let mut findings = Listed::default();
    // In this order already.
    let rows: Vec<_> = drafted.keys().cloned().collect();
    let is_drafted = |record: &str, key: &str| {
        let compared = rows.binary_search_by(|row| (&*row.record, &*row.key).cmp(&(record, key)));
        compared.is_ok()
    };
    for (row, Drafted { after, .. }) in drafted {
        let Some(record) = record_of(declared, &row) else {
            // The draft is older than this node, which has the record no more. A row that the head has of it stays there,
            // and the check finds it.
            let mut rows = site.values().filter_map(|records| records.get(&row.record));
            if !rows.any(|rows| rows.contains_key(&row.key)) {
                findings.extend([Finding {
                    place: Place { row, field: None },
                    problem: Problem::NoSuchRecord,
                    is_drafted: true,
                }]);
            }
            continue;
        };
        touched.insert(record.section);
        let records = site.entry(record.section).or_default();
        let rows = records.entry(row.record).or_default();
        match after {
            Some(after) => rows.insert(row.key, after),
            None => rows.remove(&row.key),
        };
    }
    findings.append(check(declared, &site, &is_drafted));
    let mut sections = Vec::new();
    if findings.is_empty() {
        for section in touched {
            let records = site.remove(&section).unwrap_or_default();
            let document = rows::document(declared, section, records);
            let document = document.map_err(|refused| PlanRefused::Content { section, refused })?;
            let was = head.map_or_else(
                || SectionDocument::empty(section).digest(),
                |head| head.cite(section).section_digest,
            );
            if document.digest() != was {
                sections.push(document);
            }
        }
    }
    Ok((sections, findings))
}

fn head_of(moment: &Transaction<'_>) -> Result<Option<Digests>, Unreadable> {
    Ok(revision::head_record(moment)?.map(|head| head.digests))
}

/// The row as `site` has it, also one of a record that this node does not know.
fn row_of<'a>(
    declared: &[Record],
    site: &'a mut Rows<'_, '_>,
    row: &RowId,
) -> Result<Option<&'a Fields>, Unreadable> {
    match record_of(declared, row) {
        Some(record) => site.row(record, &row.key),
        None => site.row_anywhere(&row.record, &row.key),
    }
}

fn record_of<'a>(declared: &'a [Record], row: &RowId) -> Option<&'a Record> {
    declared.iter().find(|record| record.name == row.record)
}

/// Why there is no plan of a draft, or why nothing is published for one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanRefused {
    /// The draft is not open, has another revision by now, or cannot be read.
    Draft(DraftRefused),
    /// The head cannot be read, or the one that the plan was made on: it was altered or is gone.
    Unreadable(Unreadable),
    /// The plan was made on a revision with this number and another digest. It is a plan of another site, or of this one
    /// before it was restored.
    OtherHead(u64),
    /// The head moved since the plan was made, and these rows, which the draft changes, are other ones there.
    SameRows {
        /// The number of the head.
        head: Option<u64>,
        /// The rows.
        rows: Listed<RowId>,
    },
    /// What would be published has something wrong with it.
    NotValid {
        /// The number of the head on which it was checked.
        head: Option<u64>,
        /// What is wrong.
        findings: Listed<Finding>,
    },
    /// Everything in the section is right, and all of it together cannot be published: there is too much.
    Content {
        /// The section.
        section: Section,
        /// Why.
        refused: DocumentRefused,
    },
    /// The site configuration is already as the draft wants it.
    NothingToChange,
}

impl From<DraftRefused> for PlanRefused {
    fn from(refused: DraftRefused) -> Self {
        Self::Draft(refused)
    }
}

impl From<Unreadable> for PlanRefused {
    fn from(error: Unreadable) -> Self {
        Self::Unreadable(error)
    }
}

impl From<StoreError> for PlanRefused {
    fn from(error: StoreError) -> Self {
        Self::Unreadable(error.into())
    }
}

impl fmt::Display for PlanRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Draft(refused) => refused.fmt(f),
            Self::Unreadable(error) => error.fmt(f),
            Self::OtherHead(revision) => write!(
                f,
                "the plan was made on another site revision {revision} than this site has"
            ),
            Self::SameRows { rows, .. } => write!(
                f,
                "the head moved since the plan was made, and changed what the draft changes:\n{rows}"
            ),
            Self::NotValid { findings, .. } => write!(
                f,
                "the site configuration would not be valid on the present head:\n{findings}"
            ),
            Self::Content { section, refused } => {
                let section = section.name();
                write!(f, "nothing is wrong with a row, but the section {section} ")?;
                let reason = match refused {
                    DocumentRefused::Form(refused) => Some(refused.reason),
                    _ => None,
                };
                // How large it is, nobody knows: it is not written to its end.
                match reason {
                    Some(Reason::TooLong) => {
                        write!(f, "would have more than {} MiB", MAX_BYTES / (1024 * 1024))?;
                    }
                    Some(Reason::TooManyValues) => {
                        write!(f, "would have more than {MAX_VALUES} values")?;
                    }
                    _ => return write!(f, "cannot be published as a whole: {refused}"),
                }
                f.write_str(
                    ", which is the most that one can have. Take some of the changes back, or split the draft and \
                     publish only a part of it, or remove rows that the site no longer needs",
                )
            }
            Self::NothingToChange => {
                f.write_str("the site configuration is already as the draft wants it")
            }
        }
    }
}

impl Error for PlanRefused {}

#[cfg(test)]
mod tests;
