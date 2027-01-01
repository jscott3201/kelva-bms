//! The site revisions: the one stream of numbered revisions that all site configuration is in.
//!
//! A revision has the [document](crate::document) of every [section](crate::section), a digest for each, and one
//! digest over the list of those. A [publish](crate::publish) adds the next one, and nothing in the node changes or
//! removes one.
//!
//! # The tables
//!
//! Both hold content that never changes (record kind: content revision):
//!
//! - `model_section_document` has the text of each document once, by its digest, however many revisions have it.
//!   Most changes touch one section of the seven.
//! - `model_revision` has a row for each revision. `sections` is the list of the section digests, as the
//!   canonical text of an object with the sections' names, and `digest` is the SHA-256 of exactly that text.
//!   `record_digest` is that of the row itself, so that another publisher or time shows as well.
//!
//! # Altered by hand
//!
//! SQLite lets anybody who may write to the file change a row. So whatever is read is held against its digests.
//! What does not match is [`Unreadable::Altered`], with the revision and what of it is altered, and none of its
//! content comes out. The head is no exception: its reader gets that error and no older revision in its place,
//! because an older one may allow what the head no longer does. SQLite also keeps the highest number that it ever
//! gave. The head has to have exactly that one, so it is noticed when the last revision is gone.
//!
//! These tables cannot tell everything. Nobody notices here when somebody
//!
//! - removes the last revision and sets that number back to the one before, which is the head then,
//! - removes everything, that number too, as if nothing had been published, or
//! - works every digest out again.
//!
//! The node journal can tell that, because it has an entry for each publication of a draft. But it is in the same file: an
//! older copy of the whole file, or a journal that was cut back as well, shows nothing there either. Only a head of its
//! chain that is kept outside of the node tells then (`docs/design/configuration-identity.md`, "Tamper evidence").
//!
//! # The way out
//!
//! Only a restore helps when something of the head is altered or gone, be it its record or the document of any section.
//! Nothing in these tables is ever written over, and no draft can repair it: a [plan](crate::plan) reads every section of
//! the head and refuses, also when the draft would bring another one for the section that is damaged.
//!
//! That matters most for `{}`, because all sections with nothing in them share its one row: without it no revision with an
//! empty section can be read.
//!
//! # Outside of a transaction
//!
//! Everything here runs in a transaction of the caller. The next revision is stored in a
//! [change](kelva_base::store::Writer::change), with the draft that it was and its entry in the journal. Its documents
//! are made before that, and those that it keeps are [read](Base) before that, because the lock of the change is that of
//! the whole node store.

pub(crate) mod last_change;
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
use self::row::Row;
pub(crate) use self::row::{document, micros, time_from_micros};
use crate::document::SectionDocument;
use crate::section::Section;

/// The tables of the site revisions.
pub const SHAPES: [Shape; 2] = [row::DOCUMENTS, row::REVISIONS];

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
/// That takes time, so it is done before the change that publishes. That one takes a section that nobody touches from one
/// of these and from nowhere else, and so whoever is told of a new revision can read it. Somebody who
/// alters the file by hand after this reading is not noticed there, as nobody is who does it after the publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    digests: Option<Digests>,
    /// What each section takes in memory, in the order of [`Section::ALL`]. `None` for one that is altered.
    weights: [Option<usize>; Section::ALL.len()],
}

impl Base {
    /// The present head, or that there is none.
    ///
    /// # Errors
    ///
    /// Those of [`head_record`]. A section that is altered is none: the next revision can bring another one for it.
    pub fn read(moment: &Transaction<'_>) -> Result<Self, Unreadable> {
        let digests = head_record(moment)?.map(|head| head.digests);
        let mut weights =
            Section::ALL.map(|section| Some(SectionDocument::empty(section).weight()));
        for (section, weight) in Section::ALL.into_iter().zip(&mut weights) {
            let Some(digests) = &digests else { break };
            *weight = match document(moment, digests, section) {
                Ok(document) => Some(document.weight()),
                Err(Unreadable::Altered { .. }) => None,
                Err(error) => return Err(error),
            };
        }
        Ok(Self { digests, weights })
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
    ///
    /// # Errors
    ///
    /// [`Unreadable::Altered`] for a section that stays and is altered.
    pub(crate) fn weight_with(&self, these: &[SectionDocument]) -> Result<usize, Unreadable> {
        let weights = Section::ALL.map(|section| {
            let mut these = these.iter();
            match these.find(|it| it.section() == section) {
                Some(document) => Ok(document.weight()),
                None => self.weight_of(section),
            }
        });
        weights.into_iter().sum()
    }

    fn weight_of(&self, section: Section) -> Result<usize, Unreadable> {
        let revision = self.number().unwrap_or(0);
        let part = Part::Section(section);
        self.weights[section as usize].ok_or(Unreadable::Altered { revision, part })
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
/// A copy shares the text of every section with this one.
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
/// every section that was read there. Of each that stays only whether it is still there is looked at here, because
/// nobody else can write until the change ends.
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
    let row = next(publication)?;

    for section in Section::ALL {
        let document = match (publication.touched(section), base) {
            (Some(document), _) => document,
            (None, None) => &SectionDocument::empty(section),
            (None, Some(base)) => {
                row::expect(change, base, section)?;
                continue;
            }
        };
        if !row::keep(change, document)? {
            return Err(NotPublished::OtherContent(section));
        }
    }
    row.insert(change)?;
    row.digests().map_err(NotPublished::Unreadable)
}

/// What will name the revision that [`publish`] makes of `publication`, for whoever has to say so before the change.
///
/// # Errors
///
/// Those of [`publish`] that come from the publication and not from the store.
pub(crate) fn digests_of(publication: &Publication<'_>) -> Result<Digests, NotPublished> {
    next(publication)?
        .digests()
        .map_err(NotPublished::Unreadable)
}

/// The row of the revision that comes of `publication`. It needs nothing of the store.
fn next(publication: &Publication<'_>) -> Result<Row, NotPublished> {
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
    let mut sections = Section::ALL.map(|section| match &base.digests {
        Some(digests) => digests.sections[section as usize],
        None => SectionDocument::empty(section).digest(),
    });
    for section in Section::ALL {
        let all = publication.sections.iter();
        if all.filter(|it| it.section() == section).count() > 1 {
            return Err(NotPublished::SectionTwice(section));
        }
        match publication.touched(section) {
            Some(document) => sections[section as usize] = document.digest(),
            // One that is gone is put back when another section gets the same content.
            None if publication
                .sections
                .iter()
                .any(|it| it.digest() == sections[section as usize]) => {}
            None => drop(base.weight_of(section)?),
        }
    }
    Row::next(base.number().unwrap_or(0), publication, &sections)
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

/// The record of the newest revision, without its documents. `None` when nothing was published.
///
/// # Errors
///
/// Those of [`head`], but for a document that is altered: nobody looks at one.
pub fn head_record(moment: &Transaction<'_>) -> Result<Option<RevisionRecord>, Unreadable> {
    row::head(moment)?.map(Row::record).transpose()
}

/// The record of the revision with this number, without its documents.
///
/// # Errors
///
/// Those of [`read`](fn@read), but for a document that is altered: nobody looks at one.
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
    /// Who published it, when, why, what checked it, or the list of its section digests.
    Record,
    /// What it says in this section.
    Section(Section),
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
    /// The store has another text under the digest of the document for this section. An earlier revision has the
    /// same content there, and somebody has altered it. It is not written over.
    OtherContent(Section),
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
            Self::OtherContent(section) => write!(
                f,
                "the node store has another text for this content of the section {}: it was altered",
                section.name()
            ),
        }
    }
}

impl Error for Unreadable {}

impl Error for NotPublished {}

#[cfg(test)]
pub(crate) mod tests;
