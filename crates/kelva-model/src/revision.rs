//! The site revisions: the one stream of numbered revisions that all site configuration is in.
//!
//! A revision has the [document](crate::document) of every [section](crate::section), a digest for each, and one
//! digest over the list of those. [`publish`] adds the next one, and nothing ever changes or removes one.
//!
//! # The tables
//!
//! Both hold content that never changes (record kind: content revision):
//!
//! - `model_section_document` has the text of each document once, by its digest, however many revisions have it.
//!   Most changes touch one section of the seven.
//! - `model_revision` has a row for each revision. `sections` is the list of the section digests, as the
//!   canonical text of an object with the sections' names, and `digest` is the SHA-256 of exactly that text.
//!   `record_digest` is that of the row itself, so that who published it and when cannot be altered unseen
//!   either.
//!
//! # Altered by hand
//!
//! SQLite lets anybody who may write to the file change a row. So whatever is read is held against its digests.
//! What does not match is [`Unreadable::Altered`], with the revision and what of it is altered, and none of its
//! content comes out. The head is no exception: a reader gets that error and never an older revision in its
//! place, because an older one may allow what the head no longer does. Nothing can be published on a head whose
//! record is altered, and the way out is a restore. When it is the document of a section, a revision with
//! another document for that section can be read again. Somebody who also works every digest out again is not
//! noticed here; the node journal is what tells then.
//!
//! # Outside of a transaction
//!
//! Everything here runs in a transaction of the caller. For [`publish`] it is that of a
//! [change](kelva_base::store::Writer::change), in which the caller can store what belongs to the revision with
//! it. A document is made before that, because the lock of the change is that of the whole node store.

mod row;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::time::SystemTime;

use kelva_base::clock::Moment;
use kelva_base::digest::Digest;
use kelva_base::site_revision::SiteRevisionRef;
use kelva_base::store::{Shape, StoreError};
use rusqlite::Transaction;

use self::row::Row;
use crate::document::SectionDocument;
use crate::section::Section;

/// The tables of the site revisions.
pub const SHAPES: [Shape; 2] = [row::DOCUMENTS, row::REVISIONS];

/// The most bytes in the publisher and in the summary of a revision.
pub const MAX_WORDS: usize = 256;

/// The build of the node that checked a revision: its version, and what it was built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    /// The version of the node, such as `0.2.0`.
    pub node_version: String,
    /// The commit or the version of everything that the build pins, by its name.
    pub pins: BTreeMap<String, String>,
}

/// What is to become the next revision.
#[derive(Clone, Copy, Debug)]
pub struct Publication<'a> {
    /// The number of the head that this was made and checked against. `None` when there was no revision.
    pub base: Option<u64>,
    /// When it is published.
    pub at: Moment,
    /// Who publishes it. Nobody checks here whether they may.
    ///
    /// This and the summary are one line of at most [`MAX_WORDS`] bytes. Whoever takes them from a person cleans
    /// them first, like any text from outside.
    pub publisher: &'a str,
    /// What it changes, in the publisher's words.
    pub summary: &'a str,
    /// The build that checked it.
    pub checked_by: &'a Build,
    /// The sections that it touches, each once. Every other one stays as it is in the base, and has nothing in it
    /// when there is no base.
    pub sections: &'a [SectionDocument],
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

/// A published revision, as it was published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    /// What names it and its sections.
    pub digests: Digests,
    /// When it was published, to the microsecond.
    pub published_at: SystemTime,
    /// Who published it.
    pub publisher: String,
    /// What it changed, in the publisher's words.
    pub summary: String,
    /// The build that checked it.
    pub checked_by: Build,
    /// In the order of [`Section::ALL`].
    documents: [SectionDocument; Section::ALL.len()],
}

impl Revision {
    /// What it says in `section`.
    #[must_use]
    pub const fn document(&self, section: Section) -> &SectionDocument {
        &self.documents[section as usize]
    }
}

/// Adds the next revision inside `change`, and gives its number and its digests. It counts once the change is
/// [stored](kelva_base::store::Writer::change).
///
/// The writer of the change has the tables of [`SHAPES`]. The number is always the one after the head, so none is
/// given twice and none is left out. When nobody knows whether a change was stored, the same publication can be
/// tried again: it is refused with [`NotPublished::HeadMoved`] when the first one is there.
///
/// The documents of the base are not read again here. One that somebody has altered shows when the revision is
/// read.
///
/// # Errors
///
/// [`NotPublished`]. The change is to be given up then.
pub fn publish(
    change: &Transaction<'_>,
    publication: &Publication<'_>,
) -> Result<Digests, NotPublished> {
    for (what, words) in [
        ("publisher", publication.publisher),
        ("summary", publication.summary),
    ] {
        if words.is_empty() || words.len() > MAX_WORDS || words.contains(char::is_control) {
            return Err(NotPublished::NotOneLine(what));
        }
    }
    let head = row::head(change)?;
    let base = head.as_ref().map(Row::digests).transpose()?;
    let head = base.as_ref().map(Digests::revision);
    if head != publication.base {
        let base = publication.base;
        return Err(NotPublished::HeadMoved { base, head });
    }

    let nothing = Section::ALL.map(SectionDocument::empty);
    let mut sections = base.as_ref().map_or_else(
        || nothing.each_ref().map(SectionDocument::digest),
        |base| base.sections,
    );
    for section in Section::ALL {
        let touched = publication.sections.iter();
        let mut touched = touched.filter(|document| document.section() == section);
        let document = match touched.next() {
            Some(document) => document,
            None if base.is_none() => &nothing[section as usize],
            None => continue,
        };
        if touched.next().is_some() {
            return Err(NotPublished::SectionTwice(section));
        }
        if !row::keep(change, document)? {
            return Err(NotPublished::OtherContent(section));
        }
        sections[section as usize] = document.digest();
    }
    let row = Row::next(head.unwrap_or(0), publication, &sections)?;
    row.insert(change)?;
    row.digests().map_err(NotPublished::Unreadable)
}

/// The newest revision. `None` when nothing was ever published.
///
/// `moment` is a transaction, because the answers of several statements have to be of one moment.
///
/// # Errors
///
/// [`Unreadable`], also when the last revision that was published is gone. Nothing older stands in for the head.
pub fn head(moment: &Transaction<'_>) -> Result<Option<Revision>, Unreadable> {
    let row = row::head(moment)?;
    row.map(|row| row.revision(moment)).transpose()
}

/// The revision with this number.
///
/// # Errors
///
/// [`Unreadable`], which tells a revision that was never published from one that is gone.
pub fn read(moment: &Transaction<'_>, revision: u64) -> Result<Revision, Unreadable> {
    if let Some(row) = row::find(moment, revision)? {
        return row.revision(moment);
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
    /// There never was a revision with this number.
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
    /// Another revision is the head by now. Whoever wants this one checks it against that one first.
    HeadMoved {
        /// The number that the publication was made against.
        base: Option<u64>,
        /// The number of the head.
        head: Option<u64>,
    },
    /// The publisher or the summary, as this says, is empty, has more than [`MAX_WORDS`] bytes or a control
    /// character.
    NotOneLine(&'static str),
    /// The same section is there twice.
    SectionTwice(Section),
    /// The store has another text under the digest of the document for this section. An earlier revision has the
    /// same content there, and somebody has altered it.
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
mod tests;
