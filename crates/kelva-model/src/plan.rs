//! What a draft would do to the site configuration, and what is published of it.
//!
//! A [`Plan`] is a dry run: it compares, checks and changes nothing. It puts the changes of a draft on the head, compares
//! the two row by row, and checks the result [as a whole](crate::check). Nothing of it is stored. It is named by a
//! [`PlanToken`]: the draft and its revision, the head and its digest, the digest of the changes and their classes.
//!
//! Whoever has read the plan and wants it published gives that name back. All of it is worked out once more then, and what
//! comes out is what [to publish](ToPublish), or [why there is nothing](PlanRefused). The [publisher](crate::publish) does
//! both, one at a time, because either can take [much memory](crate::load).
//!
//! # The class of a change
//!
//! It comes from the row: from what the head has there, what is to be there, and the [class](crate::record::ChangeClass)
//! that each field is declared with. On a head that moved it can only be another one when that row is another one, and
//! then the draft is refused for it. So nothing is published in another class than the plan showed.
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
//! The sections that come out belong to one head, which comes with them. The change that publishes them refuses any other
//! one, and a draft that somebody has changed since. So nothing can move in between that nobody notices.
//!
//! # A draft that is not whole yet
//!
//! One that is [still being filled](crate::draft::filling) has a [finding](Finding::BeingFilled) before all others, whatever
//! its rows are, and is not published. A publish looks for that itself, before it looks at any row: whatever else is wrong
//! with a part, nobody can put it right.
//!
//! # Other drafts
//!
//! [Another open draft](OtherDrafts) that changes the same row is named in the plan. It blocks nothing: the first one that
//! is published wins, and the plan of the other shows then that the row is another.

mod compared;
mod finding;
mod others;
mod shown;
mod words;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;

use kelva_base::digest::Digest;
use kelva_base::id::DraftId;
use kelva_base::store::StoreError;
use rusqlite::Transaction;
use serde_json::Value;

pub use self::finding::Finding;
pub use self::others::{MOST_CHANGES, MOST_DRAFTS, OtherDraft, OtherDrafts};
pub(crate) use self::words::in_words;
use crate::canonical::{MAX_BYTES, MAX_VALUES, Reason};
use crate::check::{Listed, Place, Problem, RowFinding, check, not_checked};
use crate::document::{DocumentRefused, SectionDocument};
use crate::draft::{self, DraftRef, DraftRefused};
use crate::load::{HEAVIEST_HEAD, HEAVIEST_LOAD};
use crate::record::{ClassCounts, Classes, RECORDS, Record, digest_of_classes};
use crate::revision::{self, Base, Digests, Unreadable};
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

/// What names a plan: what somebody has seen who wants it published.
///
/// A store that was restored goes back, and then a draft can come to the same revision with other changes. Their digest
/// tells that. So this names the same comparison also there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanToken {
    /// The draft, and the revision of it that was planned.
    pub draft: DraftRef,
    /// The head that it was planned on. `None` when nothing was published yet.
    pub head: Option<HeadRef>,
    /// The digest of all changes of the draft, also of those that were taken back.
    pub changes: Digest,
    /// How many rows of each class the plan showed. Whoever may publish is decided by these.
    pub classes: ClassCounts,
    /// The digest of the classes that each single row had, in the order of the rows. No row is published in other ones:
    /// one that has moved is refused, and so is a plan from before an update of the node that has given a field another
    /// class. The counts alone do not tell when an update has given two fields the class of each other.
    pub row_classes: Digest,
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
    /// What the change does to a running site. There is none when the head has the row already.
    pub classes: Classes,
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
            .field("classes", &self.classes)
            .finish_non_exhaustive()
    }
}

/// What is to be published of a draft. Its debug form does not show what the sections say.
#[derive(Clone, PartialEq, Eq)]
pub struct ToPublish {
    /// The draft, and the revision of it that the sections were made from.
    pub draft: DraftRef,
    /// The head that the sections are for. The revision would follow it.
    pub base: Base,
    /// The digest of all changes of the draft, from the same read of the store.
    pub changes: Digest,
    /// Every row that the draft changes, with the classes of the change.
    pub rows: Vec<(RowId, Classes)>,
    /// The sections that are other ones then, each whole.
    pub sections: Vec<SectionDocument>,
}

impl ToPublish {
    /// How many rows of each class it changes.
    #[must_use]
    pub fn classes(&self) -> ClassCounts {
        self.rows.iter().map(|(_, classes)| *classes).collect()
    }
}

/// Without what the sections say, because this goes into the log.
impl fmt::Debug for ToPublish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sections = self.sections.iter();
        let sections = sections.map(|it| (it.section(), it.digest()));
        f.debug_struct("ToPublish")
            .field("draft", &self.draft)
            .field("base", &self.base.number())
            .field("changes", &self.changes)
            .field("rows", &self.rows.len())
            .field("sections", &sections.collect::<Vec<_>>())
            .finish()
    }
}

/// What a site is held to.
#[derive(Clone, Copy)]
pub(crate) struct Rules {
    /// The records that there are.
    pub(crate) declared: &'static [Record],
    /// How much a plan or a publish loads at most.
    pub(crate) heaviest_load: usize,
    /// How large a head is at most.
    pub(crate) heaviest_head: usize,
}

impl Rules {
    /// Those of the node.
    pub(crate) const OF_THE_NODE: Self = Self {
        declared: RECORDS,
        heaviest_load: HEAVIEST_LOAD,
        heaviest_head: HEAVIEST_HEAD,
    };
}

/// The plan of the draft with this id, as it is now, on the head, and what would be published of it: nothing while there
/// is a finding, or when it changes nothing.
///
/// It reads whole sections, and the changes of other drafts. Ask for it in a [read](kelva_base::store::Writer::read),
/// which keeps nobody from writing, and never in a change.
///
/// # Errors
///
/// [`PlanRefused::Draft`] when the draft is not open or cannot be read, [`PlanRefused::Unreadable`] when the head cannot,
/// and those that say that there is too much. What is wrong with the changes themselves is in the
/// [findings](Plan::findings).
pub(crate) fn plan_of(
    rules: &Rules,
    moment: &Transaction<'_>,
    draft: DraftId,
) -> Result<(Plan, Option<ToPublish>), PlanRefused> {
    let declared = rules.declared;
    let found = draft::read_open(moment, draft)?;
    draft::expect_never_published(moment, draft)?;
    let base = read_base(rules, moment)?;
    let changes = draft::digest(moment, draft)?;
    let texts = draft::texts(moment, draft)?;
    let load = base.weight_with(&[]) + texts.weight();
    if let Some(by) = more_than(rules.heaviest_load, load) {
        return Err(PlanRefused::TooLarge { by });
    }
    let drafted = texts.after()?;
    let mut open_ends = Listed::default();
    for (row, after) in &drafted {
        let record = record_of(declared, row).zip(after.as_ref());
        let places = record.map(|(record, after)| not_checked(declared, record, &row.key, after));
        open_ends.extend(places.into_iter().flatten());
    }
    let site = Rows::of(moment, base.digests());
    let being_filled = Finding::of_filling(moment, &found)?;
    let Changed {
        rows,
        sections,
        findings,
    } = changed(rules, site, drafted, &base, being_filled)?;
    let token = PlanToken {
        draft: found.at,
        head: base.digests().map(HeadRef::from),
        changes,
        classes: rows.iter().map(|it| it.classes).collect(),
        row_classes: digest_of_classes(rows.iter().map(|it| it.classes)),
    };
    let to_publish = (!sections.is_empty()).then(|| ToPublish {
        draft: found.at,
        base,
        changes,
        rows: classes(&rows),
        sections,
    });
    // What the rows are to be went into the site, which is gone by now. To have them twice at a time would take twice the
    // memory.
    let drafted = draft::texts(moment, draft)?.drafted().zip(rows);
    let rows = drafted.map(|(drafted, changed)| {
        let (row, drafted) = drafted?;
        Ok(PlannedRow {
            row,
            read_in: drafted.read_in,
            read: drafted.read,
            before: changed.before,
            after: drafted.after,
            classes: changed.classes,
        })
    });
    let rows = rows.collect::<Result<Vec<_>, DraftRefused>>()?;
    let plan = Plan {
        token,
        title: found.title,
        other_drafts: others::find(moment, draft, &rows)?,
        rows,
        findings,
        not_checked: open_ends,
    };
    Ok((plan, to_publish))
}

/// What to publish for the plan with this name, on the head that there is now.
///
/// It reads whole sections, so ask for it in a [read](kelva_base::store::Writer::read) and not in the change that
/// publishes them. Everything is worked out again here, and nothing of it comes from whoever has the plan: they only say
/// what they have seen.
///
/// # Errors
///
/// [`PlanRefused`]. What may be published is planned again then. On a head that moved, any finding refuses, whether the
/// plan had it or not.
pub(crate) fn to_publish_of(
    rules: &Rules,
    moment: &Transaction<'_>,
    plan: &PlanToken,
) -> Result<ToPublish, PlanRefused> {
    let (declared, draft) = (rules.declared, plan.draft);
    let found = draft::expect_open(moment, draft)?;
    draft::expect_never_published(moment, draft.id)?;
    // The name of a plan does not say whether it had a finding.
    if let Some(being_filled) = Finding::of_filling(moment, &found)? {
        let head = revision::head_record(moment)?.map(|head| head.digests.revision());
        let mut findings = Listed::default();
        findings.extend([being_filled]);
        return Err(PlanRefused::NotValid { head, findings });
    }
    let base = read_base(rules, moment)?;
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
    if draft::digest(moment, draft.id)? != plan.changes {
        return Err(PlanRefused::OtherChanges);
    }
    let texts = draft::texts(moment, draft.id)?;
    let head = base.number();
    let mut site = Rows::of(moment, base.digests());
    let mut old = Rows::of(moment, planned_on.as_ref());
    let load = base.weight_with(&[]) + texts.weight();
    if let Some(by) = more_than(rules.heaviest_load, load) {
        return Err(PlanRefused::TooLarge { by });
    }
    let touched = texts
        .rows()
        .map(|row| record_of(declared, row).map(|record| record.section));
    // A record that nobody has declared can be in any section.
    let touched: Option<BTreeSet<_>> = touched.collect();
    let moved = touched.unwrap_or_else(|| Section::ALL.into()).into_iter();
    let moved: Vec<_> = moved.filter(|it| !old.has_the_same(&site, *it)).collect();
    let room = rules.heaviest_load - load;
    if let Some(by) = more_than(room, old.weight_of(&moved, room)?) {
        return Err(PlanRefused::HeadsTooLarge { by });
    }
    let mut shared = Listed::default();
    for row in texts.rows() {
        let is_same = match record_of(declared, row) {
            Some(record) if !moved.contains(&record.section) => true,
            Some(record) => old.row(record, &row.key)? == site.row(record, &row.key)?,
            None => old.row_in(&moved, row)? == site.row_in(&moved, row)?,
        };
        if !is_same {
            shared.extend([row.clone()]);
        }
    }
    drop(old);
    if !shared.is_empty() {
        let rows = shared;
        return Err(PlanRefused::SameRows { head, rows });
    }
    let Changed {
        rows,
        sections,
        findings,
    } = changed(rules, site, texts.after()?, &base, None)?;
    if !findings.is_empty() {
        return Err(PlanRefused::NotValid { head, findings });
    }
    let of_each = rows.iter().map(|it| it.classes);
    // The counts come from whoever asks, so they are compared too: somebody has looked at them to say who may publish.
    if digest_of_classes(of_each.clone()) != plan.row_classes
        || of_each.collect::<ClassCounts>() != plan.classes
    {
        return Err(PlanRefused::OtherClasses);
    }
    if sections.is_empty() {
        return Err(PlanRefused::NothingToChange);
    }
    Ok(ToPublish {
        draft,
        base,
        changes: plan.changes,
        rows: classes(&rows),
        sections,
    })
}

/// The head, unless it alone is already more than a plan may load.
fn read_base(rules: &Rules, moment: &Transaction<'_>) -> Result<Base, PlanRefused> {
    let too_large = |by| PlanRefused::TooLarge { by };
    Base::read_within(moment, rules.heaviest_load, too_large)
}

/// By how much `found` is more than there may be.
pub(crate) fn more_than(most: usize, found: usize) -> Option<usize> {
    found.checked_sub(most).filter(|by| *by > 0)
}

fn classes(rows: &[ChangedRow]) -> Vec<(RowId, Classes)> {
    let rows = rows.iter().map(|it| (it.row.clone(), it.classes));
    rows.collect()
}

/// What comes of a draft on a head.
struct Changed {
    /// In the order in which the changes came.
    rows: Vec<ChangedRow>,
    /// The sections that are other ones then. None while there is a finding.
    sections: Vec<SectionDocument>,
    findings: Listed<Finding>,
}

/// A row that a draft changes, with what the head has there.
struct ChangedRow {
    row: RowId,
    before: Option<Fields>,
    classes: Classes,
}

/// Puts what was drafted on `site`, which has the rows of `base`, and checks all of it. `being_filled` is what is wrong with
/// the draft itself, and comes first.
fn changed(
    rules: &Rules,
    site: Rows<'_, '_>,
    drafted: BTreeMap<RowId, Option<Fields>>,
    base: &Base,
    being_filled: Option<Finding>,
) -> Result<Changed, PlanRefused> {
    let declared = rules.declared;
    let mut site = site.all()?;
    let mut touched = BTreeSet::new();
    let mut findings = Listed::default();
    findings.extend(being_filled);
    let mut changed: Vec<ChangedRow> = Vec::with_capacity(drafted.len());
    for (row, after) in drafted {
        let record = record_of(declared, &row);
        let before = if let Some(record) = record {
            touched.insert(record.section);
            let records = site.entry(record.section).or_default();
            // It is not copied: the row that it was goes out of the site when the new one goes in.
            let rows = records.entry(row.record.clone()).or_default();
            let before = rows.remove(&row.key);
            let classes = Classes::of(Some(record), before.as_ref(), after.as_ref());
            if let Some(after) = after {
                rows.insert(row.key.clone(), after);
            }
            (before, classes)
        } else {
            // The draft is older than this node, which has the record no more. A row that the head has of it stays there,
            // and the check finds it.
            let mut rows = site.values().filter_map(|records| records.get(&row.record));
            let before = rows.find_map(|rows| rows.get(&row.key)).cloned();
            if before.is_none() {
                let (row, field) = (row.clone(), None);
                findings.extend([Finding::Row(RowFinding {
                    place: Place { row, field },
                    problem: Problem::NoSuchRecord,
                    is_drafted: true,
                })]);
            }
            let classes = Classes::of(None, before.as_ref(), after.as_ref());
            (before, classes)
        };
        let (before, classes) = before;
        changed.push(ChangedRow {
            row,
            before,
            classes,
        });
    }
    // In this order already.
    let is_drafted = |record: &str, key: &str| {
        let compared =
            changed.binary_search_by(|it| (&*it.row.record, &*it.row.key).cmp(&(record, key)));
        compared.is_ok()
    };
    let of_the_rows = check(declared, &site, &is_drafted);
    findings.append(of_the_rows.map(|it| Finding::Row(it.clone())));
    let mut sections = Vec::new();
    if findings.is_empty() {
        for section in touched {
            let records = site.remove(&section).unwrap_or_default();
            let document = rows::document(declared, section, records);
            let document = document.map_err(|refused| PlanRefused::Content { section, refused })?;
            let was = base.digests().map_or_else(
                || SectionDocument::empty(section).digest(),
                |head| head.cite(section).section_digest,
            );
            if document.digest() != was {
                sections.push(document);
            }
        }
        let (was, is) = (base.weight_with(&[]), base.weight_with(&sections));
        // One that an older node has let grow past it can still be made smaller.
        if let Some(by) = more_than(rules.heaviest_head.max(was), is) {
            return Err(PlanRefused::HeadTooLarge { by });
        }
    }
    Ok(Changed {
        rows: changed,
        sections,
        findings,
    })
}

pub(crate) fn record_of<'a>(declared: &'a [Record], row: &RowId) -> Option<&'a Record> {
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
    /// The draft has other changes than those that were planned, although it has the same revision. The store was restored
    /// since, or somebody has altered the draft in it.
    OtherChanges,
    /// The rows would be published in other classes than the plan showed: the node was updated since.
    OtherClasses,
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
    /// The head and the draft together take more memory than a plan may have: [`HEAVIEST_LOAD`].
    TooLarge {
        /// By how many bytes at least. When the head alone is too much already, the draft is not counted.
        by: usize,
    },
    /// The head moved since the plan was made, and both heads and the draft together are past [`HEAVIEST_LOAD`]. The draft
    /// is planned again, which needs only the present one.
    HeadsTooLarge {
        /// By how many bytes.
        by: usize,
    },
    /// The site configuration would be larger than the largest that can still be changed: [`HEAVIEST_HEAD`].
    HeadTooLarge {
        /// By how many bytes.
        by: usize,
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
            Self::OtherChanges => f.write_str("the draft has changed since it was planned"),
            Self::OtherClasses => f.write_str(
                "the changes count as other ones since the node was updated: look at a new plan",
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
            Self::TooLarge { by } => write!(
                f,
                "the site configuration and the changes together are {} too large for a plan. Take some of the changes \
                 back, or split the draft and publish only a part of it",
                megabytes(*by)
            ),
            Self::HeadsTooLarge { by } => write!(
                f,
                "the head moved since the plan was made, and the changes and what they were planned on are {} too large \
                 to be put on it: plan the draft again",
                megabytes(*by)
            ),
            Self::HeadTooLarge { by } => write!(
                f,
                "the site configuration would be {} larger than the largest that a node can still change. Take some of the \
                 changes back, or remove rows that the site no longer needs",
                megabytes(*by)
            ),
            Self::NothingToChange => {
                f.write_str("the site configuration is already as the draft wants it")
            }
        }
    }
}

/// So many bytes of memory, rounded up.
pub(crate) fn megabytes(bytes: usize) -> String {
    format!("{:.1} MB", (bytes as f64 / 100_000.0).ceil() / 10.0)
}

impl Error for PlanRefused {}

#[cfg(test)]
pub(crate) mod tests;
