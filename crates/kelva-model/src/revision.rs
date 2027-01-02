//! The site revisions: the one stream of numbered revisions that all site configuration is in.
//!
//! A revision has the [document](crate::document) of every [section](crate::section), a digest for each, and one
//! digest over the list of those. A [publish](crate::publish) adds the next one, and nothing in the node changes or
//! removes one.
//!
//! A section is stored in [parts](section_parts), so a change of one record stores one part, at any size of the site. The
//! digest of a section is that of the list of its parts.
//!
//! # The tables
//!
//! All three hold content that never changes (record kind: content revision):
//!
//! - `model_section_part` has the text of each part once, by its digest, however many revisions have it.
//! - `model_revision_part` has a row for each part that a revision changed, with the digest that the part has from then on,
//!   and without one when the revision emptied it. So what a section has in a revision is, for each part, the newest row up
//!   to that revision. An empty section has no part, and no row that says so.
//! - `model_revision` has a row for each revision. `sections` is the list of the section digests, as the
//!   canonical text of an object with the sections' names, and `digest` is the SHA-256 of exactly that text.
//!   `changed_parts` is the digest of [what the revision changed](section_parts::ChangedParts). `record_digest` is that of
//!   the row itself, so that another publisher or time shows as well.
//!
//! # Altered by hand
//!
//! SQLite lets anybody who may write to the file change a row. So whatever is read is held against its digests.
//! What does not match is [`Unreadable::Altered`], with the revision and what of it is altered, and none of its
//! content comes out. The head is no exception: its reader gets that error and no older revision in its place,
//! because an older one may allow what the head no longer does.
//!
//! The order of the looks is always the same, and the error is that of the first one that fails:
//!
//! 1. The row of the revision against its `record_digest`. Whoever reads only the [record](RevisionRecord) ends here.
//! 2. Whether any row of `model_revision_part` has a longer name than there can be, whatever its number: [`Part::Record`].
//!    So nobody takes one into memory.
//! 3. The list of the parts of each section that is read against the digest of the section: [`Part::Section`].
//! 4. What is stored under the number of the revision against its `changed_parts`. Nobody can say which row it is when they
//!    do not fit, so the error names the revision alone: [`Part::Record`].
//! 5. The text of each part against its digest: [`Part::OfSection`]. Nobody checks yet whether each key in it belongs to the
//!    part, and whether there is a row of each record (AIO-1414). No node writes such a part.
//!
//! So a part that is missing is never read as a shorter section, and a row that somebody has removed brings no older one
//! back. SQLite also keeps the highest number that it ever
//! gave. The head has to have exactly that one, so it is noticed when the last revision is gone.
//!
//! These tables cannot tell everything. Nobody notices here when somebody
//!
//! - removes the last revision with its rows of changed parts and sets that number back to the one before, which is the head
//!   then,
//! - removes everything, that number too, as if nothing had been published, or
//! - works every digest out again.
//!
//! The node journal can tell that, because it has an entry for each publication of a draft. But it is in the same file: an
//! older copy of the whole file, or a journal that was cut back as well, shows nothing there either. Only a head of its
//! chain that is kept outside of the node tells then (`docs/design/configuration-identity.md`, "Tamper evidence").
//!
//! # The way out
//!
//! Only a restore helps when something of the head is altered or gone, be it its record, a list or any part. Nothing in
//! these tables is ever written over, and no draft can repair it: a [plan](crate::plan) and a publish read every section of
//! the head and refuse, also when they would bring another one for the section that is damaged.
//!
//! In two cases every reader of the head is right, because nobody reads the row, and still there is no next revision, which
//! would take it for its own. Then the head can be used, and only a change needs the restore:
//!
//! - A part is named under a number above that of the head, or under any before the first one: [`NotPublished::NamedLater`].
//! - One is named under an older number in a section that is empty in the head: [`Part::EmptySection`].
//!
//! # Outside of a transaction
//!
//! Everything here runs in a transaction of the caller. The next revision is stored in a
//! [change](kelva_base::store::Writer::change), with the draft that it was and its entry in the journal. Its parts
//! are made before that, and those that it keeps are [read](Base) before that, because the lock of the change is that of
//! the whole node store.

pub(crate) mod last_change;
mod parts;
mod row;
pub mod section_parts;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;

use kelva_base::digest::Digest;
use kelva_base::redacted::Personal;
use kelva_base::site_revision::SiteRevisionRef;
use kelva_base::store::{Shape, StoreError};
use rusqlite::Transaction;

pub use self::last_change::{
    ChangedBy, LastChange, MOST_REVISIONS_BACK, MOST_TEXT_BACK, last_changes,
};
pub(crate) use self::parts::Lists;
use self::row::Row;
pub(crate) use self::row::{micros, time_from_micros};
use self::section_parts::{ChangedParts, PartList, PartName};
use crate::document::SectionDocument;
use crate::section::Section;

/// The tables of the site revisions.
pub const SHAPES: [Shape; 3] = [parts::PARTS, parts::CHANGES, row::REVISIONS];

/// The most bytes in each of the publisher, the summary and the version of the node.
pub const MAX_WORDS: usize = 256;

/// The most revisions in a [`page`], whatever is asked for. It is more than fit on a screen, and a page of them takes
/// milliseconds: each is a row of a few kilobytes.
pub const LONGEST_PAGE: usize = 100;

/// The most bytes in the pins of a build, as the JSON object that is stored.
pub const MAX_PINS: usize = 4096;

/// The build of the node that checked a revision: its version, and what it was built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    /// The version of the node, such as `0.2.0`. One line of at most [`MAX_WORDS`] bytes.
    pub node_version: String,
    /// The commit or the version of everything that the build pins, by its name. At most [`MAX_PINS`] bytes.
    pub pins: BTreeMap<String, String>,
}

/// What is to become the next revision. Its debug form shows no more than that of a [`RevisionRecord`].
#[derive(Clone, Copy)]
pub(crate) struct Publication<'a> {
    /// The head that this was made and checked against.
    pub base: &'a Base,
    /// When it is published: the time of day that the [stamp](kelva_base::journal::Stamp::at_utc_us) of the publication
    /// has, in microseconds since 1970.
    pub at_utc_us: i64,
    /// Who publishes it. Nobody checks here whether they may.
    ///
    /// This and the summary are one line of at most [`MAX_WORDS`] bytes. Whoever takes them from a person cleans
    /// them first, like any text from outside.
    pub publisher: &'a Personal<String>,
    /// What it changes, in the publisher's words.
    pub summary: &'a str,
    /// The build that checked it.
    pub checked_by: &'a Build,
    /// The sections that it touches, each once. Every other one stays as it is in the base, and has nothing in it
    /// when there is no base.
    pub sections: &'a [SectionDocument],
}

impl Publication<'_> {
    /// The new document of `section`.
    fn touched(&self, section: Section) -> Option<&SectionDocument> {
        self.sections.iter().find(|it| it.section() == section)
    }
}

/// Without the publisher, what they wrote and what the sections say, because this goes into the log.
impl fmt::Debug for Publication<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sections = self.sections.iter().map(SectionDocument::section);
        f.debug_struct("Publication")
            .field("base", &self.base.digests)
            .field("at_utc_us", &self.at_utc_us)
            .field("checked_by", &self.checked_by)
            .field("sections", &sections.collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// What names a revision and each of its sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Digests {
    revision: u64,
    digest: Digest,
    /// In the order of [`Section::ALL`].
    sections: [Digest; Section::ALL.len()],
    /// That of the parts that the revision changed.
    changed_parts: Digest,
}

impl Digests {
    /// The number of the revision. The first one is 1.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// The digest over the list of the section digests. Two revisions with the same one have the same content.
    #[must_use]
    pub const fn digest(&self) -> Digest {
        self.digest
    }

    /// How a record cites this revision when it relied on `section`.
    #[must_use]
    pub const fn cite(&self, section: Section) -> SiteRevisionRef {
        SiteRevisionRef {
            revision: self.revision,
            section_digest: self.sections[section as usize],
        }
    }
}

/// The head as the base of the next revision: each section of it was read and held against its digest.
///
/// That takes time, so it is done before the change that publishes. That one takes a part that nobody touches from one
/// of these and from nowhere else, and so whoever is told of a new revision can read it. Somebody who
/// alters the file by hand after this reading is not noticed there, as nobody is who does it after the publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    digests: Option<Digests>,
    /// The parts of each section, in the order of [`Section::ALL`].
    lists: [PartList; Section::ALL.len()],
    /// What each section takes in memory, in the same order.
    weights: [usize; Section::ALL.len()],
}

impl Base {
    /// The present head, or that there is none.
    ///
    /// # Errors
    ///
    /// Those of [`head`](fn@head), for whatever of it is altered, and [`Part::EmptySection`], which no reader of the head
    /// gets. There is no next revision then.
    pub fn read(moment: &Transaction<'_>) -> Result<Self, Unreadable> {
        let digests = head_record(moment)?.map(|head| head.digests);
        let (mut lists, mut weights) = (Default::default(), [0; Section::ALL.len()]);
        if let Some(digests) = &digests {
            let read = Lists::of_a_base(moment, digests)?;
            for (section, weight) in Section::ALL.into_iter().zip(&mut weights) {
                *weight = read.document(moment, section)?.weight();
            }
            lists = read.into_lists();
        }
        Ok(Self {
            digests,
            lists,
            weights,
        })
    }

    /// What names the head. `None` when nothing was published.
    #[must_use]
    pub const fn digests(&self) -> Option<&Digests> {
        self.digests.as_ref()
    }

    /// The number of the head.
    #[must_use]
    pub fn number(&self) -> Option<u64> {
        self.digests.as_ref().map(Digests::revision)
    }

    /// What the head takes in memory once `these` stand in the place of its own sections.
    pub(crate) fn weight_with(&self, these: &[SectionDocument]) -> usize {
        let weights = Section::ALL.map(|section| {
            let mut these = these.iter();
            let this = these.find(|it| it.section() == section);
            this.map_or(self.weights[section as usize], SectionDocument::weight)
        });
        weights.into_iter().sum()
    }
}

/// What the record of a published revision says, without what the revision says in any section. Its debug form shows
/// neither the publisher nor the summary.
#[derive(Clone, PartialEq, Eq)]
pub struct RevisionRecord {
    /// What names the revision and its sections.
    pub digests: Digests,
    /// When it was published, to the microsecond.
    pub published_at: SystemTime,
    /// Who published it.
    pub publisher: Personal<String>,
    /// What it changed, in the publisher's words.
    pub summary: String,
    /// The build that checked it.
    pub checked_by: Build,
}

/// Without the publisher and what they wrote, because this goes into the log.
impl fmt::Debug for RevisionRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RevisionRecord")
            .field("digests", &self.digests)
            .field("published_at", &self.published_at)
            .field("checked_by", &self.checked_by)
            .finish_non_exhaustive()
    }
}

/// A published revision, as it was published. Its debug form shows no more than that of a [`RevisionRecord`].
///
/// A copy shares the texts of every section with this one.
#[derive(Clone, PartialEq, Eq)]
pub struct Revision {
    /// What names it and its sections.
    pub digests: Digests,
    /// When it was published, to the microsecond.
    pub published_at: SystemTime,
    /// Who published it.
    pub publisher: Personal<String>,
    /// What it changed, in the publisher's words.
    pub summary: String,
    /// The build that checked it.
    pub checked_by: Build,
    /// In the order of [`Section::ALL`].
    documents: [Arc<SectionDocument>; Section::ALL.len()],
}

/// Without the publisher, what they wrote and what the sections say, because this goes into the log.
impl fmt::Debug for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Revision")
            .field("digests", &self.digests)
            .field("published_at", &self.published_at)
            .field("checked_by", &self.checked_by)
            .finish_non_exhaustive()
    }
}

impl Revision {
    /// What it says in `section`.
    #[must_use]
    pub fn document(&self, section: Section) -> &SectionDocument {
        &self.documents[section as usize]
    }
}

/// Adds the next revision inside `change`, and gives its number and its digests. It counts once the change is
/// [stored](kelva_base::store::Writer::change).
///
/// The writer of the change has the tables of [`SHAPES`]. The number is always the one after the head, so none is
/// given twice and none is left out. The head has to have the number and the digest of the [base](Base), and with them
/// every section that was read there. Of each part that stays only whether it is still there is looked at here, because
/// nobody else can write until the change ends. The digests of the new revision come from the lists of the base and from the
/// publication, and never from what the tables say by now.
///
/// It stores the parts that the new revision has and the head has not, or has with another digest, and names these and the
/// ones that it empties. So a section that is published as it was changes nothing.
///
/// # When nobody knows whether it was stored
///
/// The same publication can be given again. It is published when the first try was not, and nobody else has
/// published. [`NotPublished::HeadMoved`] says only that there is a next revision by now, and that can be somebody
/// else's. To find out, [read](fn@read) the revision after the base, and compare its publisher, its time to the
/// microsecond, its summary and the digests of the sections that were to change.
///
/// # Errors
///
/// [`NotPublished`]. The change is to be given up then.
pub(crate) fn publish(
    change: &Transaction<'_>,
    publication: &Publication<'_>,
) -> Result<Digests, NotPublished> {
    let head = row::head(change)?;
    let head = head.as_ref().map(Row::digests).transpose()?;
    let base = &publication.base.digests;
    if head != *base {
        let [base, head] = [base, &head].map(|it| it.as_ref().map(Digests::revision));
        return Err(NotPublished::HeadMoved { base, head });
    }
    let Next { row, changed } = next(publication)?;
    parts::expect_none_later(change, publication.base.number())?;

    let mut texts = parts::Texts::of(change)?;
    for (section, was) in Section::ALL.into_iter().zip(&publication.base.lists) {
        let touched = publication.touched(section);
        let touched = touched.map(|document| document.parts().parts());
        for (name, digest) in was.digests() {
            let stays = touched.is_none_or(|parts| {
                let part = parts.get(name);
                part.is_some_and(|part| part.digest() == *digest)
            });
            if stays && !texts.has(*digest)? {
                let revision = publication.base.number().unwrap_or(0);
                let part = Part::OfSection(section, *name);
                return Err(Unreadable::Altered { revision, part }.into());
            }
        }
        for (name, part) in touched.into_iter().flatten() {
            let is_new = was.digests().get(name) != Some(&part.digest());
            if is_new && !texts.keep(part)? {
                return Err(NotPublished::OtherContent(section, *name));
            }
        }
    }
    row.insert(change)?;
    parts::insert(change, row.number, &changed)?;
    row.digests().map_err(NotPublished::Unreadable)
}

/// What will name the revision that [`publish`] makes of `publication`, for whoever has to say so before the change.
///
/// # Errors
///
/// Those of [`publish`] that come from the publication and not from the store.
pub(crate) fn digests_of(publication: &Publication<'_>) -> Result<Digests, NotPublished> {
    let next = next(publication)?;
    next.row.digests().map_err(NotPublished::Unreadable)
}

/// The next revision, before anything of it is stored.
struct Next {
    row: Row,
    changed: ChangedParts,
}

/// The revision that comes of `publication`. It needs nothing of the store.
fn next(publication: &Publication<'_>) -> Result<Next, NotPublished> {
    for (what, words) in [
        (
            "publisher",
            publication.publisher.reveal_personal().as_str(),
        ),
        ("summary", publication.summary),
        ("node version", &publication.checked_by.node_version),
    ] {
        if words.is_empty() || words.len() > MAX_WORDS || words.contains(char::is_control) {
            return Err(NotPublished::NotOneLine(what));
        }
    }
    let base = publication.base;
    for section in Section::ALL {
        let all = publication.sections.iter();
        if all.filter(|it| it.section() == section).count() > 1 {
            return Err(NotPublished::SectionTwice(section));
        }
    }
    let lists = Section::ALL.map(|section| {
        let touched = publication.touched(section);
        touched.map(|document| document.parts().list())
    });
    let sections = Section::ALL.into_iter().zip(&base.lists).zip(&lists);
    let moved = sections.filter_map(|((section, was), is)| Some((section, was, is.as_ref()?)));
    let changed = ChangedParts::between(moved);
    let digests = Section::ALL.map(|section| {
        let stays = || base.lists[section as usize].digest();
        let touched = publication.touched(section);
        touched.map_or_else(stays, SectionDocument::digest)
    });
    let head = base.number().unwrap_or(0);
    let row = Row::next(head, publication, &digests, changed.digest())?;
    Ok(Next { row, changed })
}

/// The newest revision. `None` when nothing was published.
///
/// `moment` is a transaction, because the answers of several statements have to be of one moment.
///
/// # Errors
///
/// [`Unreadable`], also when the last revision is gone. The one before it is given only when somebody has also set
/// back the number that SQLite keeps, and `None` when nothing at all is left. The text of the [module](self) says
/// what can tell then.
pub fn head(moment: &Transaction<'_>) -> Result<Option<Revision>, Unreadable> {
    let row = row::head(moment)?;
    row.map(|row| row.revision(moment, &[])).transpose()
}

/// The revision with this number.
///
/// # Errors
///
/// [`Unreadable`], which tells a revision that was never published from one that is gone, as far as
/// [`head`] can.
pub fn read(moment: &Transaction<'_>, revision: u64) -> Result<Revision, Unreadable> {
    read_beside(moment, revision, &[])
}

/// Like [`read`](fn@read), for somebody who has these revisions in memory. A section that one of them has as well is not
/// read again, and is in memory once for all of them.
pub(crate) fn read_beside(
    moment: &Transaction<'_>,
    revision: u64,
    these: &[Arc<Revision>],
) -> Result<Revision, Unreadable> {
    found(moment, revision)?.revision(moment, these)
}

/// The record of the newest revision, without its sections. `None` when nothing was published.
///
/// # Errors
///
/// Those of [`head`], but for what is altered in a section or in what the revision changed: nobody looks at that.
pub fn head_record(moment: &Transaction<'_>) -> Result<Option<RevisionRecord>, Unreadable> {
    row::head(moment)?.map(Row::record).transpose()
}

/// The record of the revision with this number, without its sections.
///
/// # Errors
///
/// Those of [`read`](fn@read), but for what is altered in a section or in what the revision changed: nobody looks at that.
pub fn read_record(moment: &Transaction<'_>, revision: u64) -> Result<RevisionRecord, Unreadable> {
    found(moment, revision)?.record()
}

/// The records of at most `most` revisions, the newest first, and never more than [`LONGEST_PAGE`]. They are the ones
/// right before `older_than`, or the newest of all for `None`.
///
/// Whoever wants the next page asks for what is older than the last one here, until that is the revision 1. A page goes
/// by the number and not by a place in the list, so a revision that is published meanwhile moves nothing.
///
/// # Errors
///
/// Those of [`read_record`] for any revision of the page, also for one that is gone, and when the last revision is
/// gone. There is no page then, because one that leaves something out looks like a whole one.
pub fn page(
    moment: &Transaction<'_>,
    older_than: Option<u64>,
    most: usize,
) -> Result<Vec<RevisionRecord>, Unreadable> {
    let head = row::head(moment)?.map_or(0, |head| head.number.unsigned_abs());
    let newest = older_than.map_or(head, |number| head.min(number.saturating_sub(1)));
    let most = most.min(LONGEST_PAGE) as u64;
    let numbers = newest.saturating_sub(most) + 1..=newest;
    let records = numbers.rev().map(|number| read_record(moment, number));
    records.collect()
}

fn found(moment: &Transaction<'_>, revision: u64) -> Result<Row, Unreadable> {
    if let Some(row) = row::find(moment, revision)? {
        return Ok(row);
    }
    // The head is altered as well when it is not there, and that is told first.
    let head = row::head(moment)?.map(|row| row.digests()).transpose()?;
    if revision > 0 && head.is_some_and(|head| revision < head.revision) {
        let part = Part::Row;
        Err(Unreadable::Altered { revision, part })
    } else {
        Err(Unreadable::NeverPublished(revision))
    }
}

/// Why a revision cannot be read. Nothing of its content came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The node store itself.
    Store(StoreError),
    /// There is no revision with this number, and the head says that there never was.
    NeverPublished(u64),
    /// The revision is not as it was published: somebody has altered it, or the disk has.
    Altered {
        /// The number of the revision.
        revision: u64,
        /// What of it is altered.
        part: Part,
    },
}

/// A part of a revision that its digests show to be altered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The revision is gone.
    Row,
    /// That it is the last one: SQLite has not kept its number as the highest. A later one may be gone.
    Last,
    /// Who published it, when, why, what checked it, the list of its section digests, or which parts it changed. Or somebody
    /// has put a name into the store that is longer than any.
    Record,
    /// Which parts it has in this section.
    Section(Section),
    /// That it has nothing in this section: a part is named there. Whoever reads the revision does not look for one, so only
    /// what the next revision is made from is refused.
    EmptySection(Section),
    /// What it says in this part of this section: that is missing or altered, or it has something else in it than rows.
    OfSection(Section, PartName),
}

/// Why a revision was not published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotPublished {
    /// The head could not be read. It is what the next revision is made from.
    Unreadable(Unreadable),
    /// Another revision is the head by now, or one with the same number and another digest. Whoever wants this one
    /// checks it against that one first.
    HeadMoved {
        /// The number that the publication was made against.
        base: Option<u64>,
        /// The number of the head.
        head: Option<u64>,
    },
    /// The publisher, the summary or the version of the node, as this says, is empty, has more than [`MAX_WORDS`]
    /// bytes or a control character.
    NotOneLine(&'static str),
    /// The pins of the build have more than [`MAX_PINS`] bytes.
    TooManyPins,
    /// The same section is there twice.
    SectionTwice(Section),
    /// The store has another text under the digest of this part of this section. An earlier revision has the
    /// same content there, and somebody has altered it. It is not written over.
    OtherContent(Section, PartName),
    /// A part is named under a number above that of the head, or under any when there is no head, so somebody has written to
    /// the store. The revision that gets this number would take it for its own.
    NamedLater {
        /// The number. It is 0 for one that no revision can have, and 1 when nothing was published and the row cannot be
        /// found by its number.
        revision: u64,
        /// The section and the part, when the row names any that there can be.
        part: Option<(Section, PartName)>,
    },
}

impl From<StoreError> for Unreadable {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<rusqlite::Error> for Unreadable {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error.into())
    }
}

impl From<Unreadable> for NotPublished {
    fn from(error: Unreadable) -> Self {
        Self::Unreadable(error)
    }
}

impl From<StoreError> for NotPublished {
    fn from(error: StoreError) -> Self {
        Self::Unreadable(error.into())
    }
}

impl From<rusqlite::Error> for NotPublished {
    fn from(error: rusqlite::Error) -> Self {
        Self::Unreadable(error.into())
    }
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::NeverPublished(revision) => {
                write!(f, "there is no site revision {revision}")
            }
            Self::Altered { revision, part } => {
                write!(
                    f,
                    "the site revision {revision} is not as it was published: "
                )?;
                match part {
                    Part::Row => f.write_str("it is gone"),
                    Part::Last => {
                        f.write_str("it may not be the last one, and a later one be gone")
                    }
                    Part::Record => f.write_str("its record is altered"),
                    Part::Section(section) => {
                        write!(f, "its section {} is altered", section.name())
                    }
                    Part::EmptySection(section) => write!(
                        f,
                        "its section {} is empty, and the store has a part for it",
                        section.name()
                    ),
                    Part::OfSection(section, part) => write!(
                        f,
                        "the part {part} of its section {} is missing or altered",
                        section.name()
                    ),
                }
            }
        }
    }
}

impl fmt::Display for NotPublished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let number = |revision: &Option<u64>| {
            revision.map_or_else(|| "none".to_owned(), |number| number.to_string())
        };
        match self {
            Self::Unreadable(error) => error.fmt(f),
            Self::HeadMoved { base, head } => write!(
                f,
                "the head moved: this was made against the site revision {}, and the head is {}",
                number(base),
                number(head)
            ),
            Self::NotOneLine(what) => write!(
                f,
                "the {what} of a site revision is one line of 1 to {MAX_WORDS} bytes"
            ),
            Self::TooManyPins => {
                write!(f, "the pins of the build have more than {MAX_PINS} bytes")
            }
            Self::SectionTwice(section) => {
                write!(f, "the section {} is there twice", section.name())
            }
            Self::OtherContent(section, part) => write!(
                f,
                "the node store has another text for this content of the part {part} of the section {}: it was altered",
                section.name()
            ),
            Self::NamedLater { revision, part } => {
                write!(f, "the node store has ")?;
                match part {
                    Some((section, part)) => {
                        write!(f, "the part {part} of the section {}", section.name())?;
                    }
                    None => f.write_str("a part that cannot be read")?,
                }
                write!(
                    f,
                    " under the site revision {revision}, which nobody has published: it was altered"
                )
            }
        }
    }
}

impl Error for Unreadable {}

impl Error for NotPublished {}

#[cfg(test)]
pub(crate) mod tests;
