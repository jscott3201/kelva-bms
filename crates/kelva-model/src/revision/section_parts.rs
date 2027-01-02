//! The parts that a section is cut into, their names, and the digests over them.
//!
//! Here are the types, and nothing that reads or writes them. Where a revision keeps its parts is in the text of the
//! [module above](super).
//!
//! # Which part a record belongs to
//!
//! A part holds the records whose id ends in the same two characters, and these are its [name](PartName). What counts is
//! the first id in the key of a record: its own, or that of the record that it hangs on. An id is known there [by its form
//! alone](first_by_form), so a new kind of entity moves no record to another part. A record without an id in its key is in
//! the part `_`. So a section has at most [`MOST_PARTS`], and one that is empty does not exist.
//!
//! # What is digested
//!
//! Each digest is the SHA-256 of exactly one text, and that is the [canonical] one of an object:
//!
//! - **A part** is the document of its section with only its records: `{"point":{"pt_01…":{"name":"Fan"}}}`.
//! - **The list of the parts** of a section has the digest of each under its name, as 64 hexadecimal digits in lower case:
//!   `{"3k":"9f86…","_":"60f4…"}`. Its digest is that of the section. A section with nothing in it has the list `{}`.
//! - **What a revision changed** has an object under the name of each section that it changed. In it is the digest under the
//!   name of each part that it changed, and `null` for one that it emptied: `{"drivers":{"3k":"9f86…","7q":null}}`, and `{}`
//!   when it changed none. This is the one text with a `null`, which [`canonical::write`] refuses.
//!
//! The same records have the same digests, in whatever order somebody entered them. Once a revision is stored with these
//! digests, a change of one byte in how a text is made leaves it unreadable.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::str::FromStr;
use std::sync::LazyLock;

use kelva_base::digest::Digest;
use kelva_base::id::{first_by_form, is_ulid_character};
use serde_json::{Map, Value};

use crate::canonical::{self, MAX_BYTES, MAX_VALUES, Reason, Refused, SomeRows};
use crate::document::DocumentRefused;
use crate::section::Section;

/// The most parts that a section has: one for each two characters that an id can end in, and the part `_`.
pub const MOST_PARTS: usize = 32 * 32 + 1;

/// The digest of `{}`, which a section without a record has. No part has it, because one that is empty does not exist: with
/// such a part beside the others, the same records would have two digests.
static OF_NOTHING: LazyLock<Digest> = LazyLock::new(|| Digest::of(b"{}"));

/// The name of a part: the last two characters of an id, or `_` for the records without one.
///
/// It prints as, and parses from, its one spelling. Names are in the order of their texts, which is that of the canonical
/// form: a digit first, then `_`, then a letter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartName([u8; 2]);

impl PartName {
    /// `_`, the part of every record that has no id in its key. It is no character of a ULID, so no other name begins with it.
    pub const WITHOUT_ID: Self = Self(*b"__");

    /// The part that a record with this key belongs to. Any text has one, and always the same.
    #[must_use]
    pub fn of_key(key: &str) -> Self {
        match first_by_form(key).map(str::as_bytes) {
            Some([.., last_but_one, last]) => Self([*last_but_one, *last]),
            _ => Self::WITHOUT_ID,
        }
    }
}

impl fmt::Display for PartName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::WITHOUT_ID {
            return f.write_str("_");
        }
        let [last_but_one, last] = self.0.map(char::from);
        write!(f, "{last_but_one}{last}")
    }
}

/// The name's text, so that a log line or a failed test names the part.
impl fmt::Debug for PartName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for PartName {
    type Err = NotAPartName;

    fn from_str(text: &str) -> Result<Self, NotAPartName> {
        match *text.as_bytes() {
            [b'_'] => Ok(Self::WITHOUT_ID),
            [one, other] if is_ulid_character(one) && is_ulid_character(other) => {
                Ok(Self([one, other]))
            }
            _ => Err(NotAPartName),
        }
    }
}

/// A text is not the name of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAPartName;

impl fmt::Display for NotAPartName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the name of a part is two characters that an id can end in, or `_`")
    }
}

impl Error for NotAPartName {}

/// One part of a section: its canonical text, which has at least one record, and the digest of exactly that text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionPart {
    text: String,
    digest: Digest,
}

impl SectionPart {
    /// The part with this text, which a part of this kind has had before.
    pub(crate) fn of(text: String) -> Self {
        let digest = Digest::of(text.as_bytes());
        Self { text, digest }
    }

    /// The document of the section with only the records of this part.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The digest of the text.
    #[must_use]
    pub const fn digest(&self) -> Digest {
        self.digest
    }
}

/// A section, cut into its parts. Each record is in the part that its key names, and no part is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SectionParts(BTreeMap<PartName, SectionPart>);

impl SectionParts {
    /// The parts of the section that `document` says. Whether its records belong to a section is for whoever makes a
    /// [`SectionDocument`](crate::document::SectionDocument) of it.
    ///
    /// # Errors
    ///
    /// - [`DocumentRefused::NotRows`], when it is not made of records, rows and fields, or has a record without a row.
    /// - [`DocumentRefused::Form`], when a part has no canonical form, or when all parts together have more than
    ///   [`MAX_BYTES`] or [`MAX_VALUES`]. Each part counts as a document, so a section in many parts has some more of both
    ///   than it has in one.
    pub fn cut(document: &Value) -> Result<Self, DocumentRefused> {
        let mut parts: BTreeMap<PartName, SomeRows<'_>> = BTreeMap::new();
        for (record, rows) in object(document)? {
            let rows = object(rows)?;
            if rows.is_empty() {
                return Err(DocumentRefused::NotRows);
            }
            for (key, row) in rows {
                object(row)?;
                let part = parts.entry(PartName::of_key(key)).or_default();
                part.entry(record).or_default().insert(key, row);
            }
        }
        let (mut bytes, mut values) = (0, 0);
        let parts = parts.into_iter().map(|(name, records)| {
            let (text, of_part) = canonical::write_rows(records)?;
            bytes += text.len();
            values += of_part;
            let reason = match () {
                () if bytes > MAX_BYTES => Reason::TooLong,
                () if values > MAX_VALUES => Reason::TooManyValues,
                () => return Ok((name, SectionPart::of(text))),
            };
            Err(Refused { reason, at: None }.into())
        });
        parts.collect::<Result<_, _>>().map(Self)
    }

    /// These parts, as somebody has read them from a store.
    pub(crate) const fn of(parts: BTreeMap<PartName, SectionPart>) -> Self {
        Self(parts)
    }

    pub(crate) fn into_parts(self) -> BTreeMap<PartName, SectionPart> {
        self.0
    }

    /// Every part, by its name.
    #[must_use]
    pub const fn parts(&self) -> &BTreeMap<PartName, SectionPart> {
        &self.0
    }

    /// The list of the parts, whose digest is that of the section.
    #[must_use]
    pub fn list(&self) -> PartList {
        let digests = self.0.iter().map(|(name, part)| (*name, part.digest));
        PartList(digests.collect())
    }
}

fn object(value: &Value) -> Result<&Map<String, Value>, DocumentRefused> {
    value.as_object().ok_or(DocumentRefused::NotRows)
}

/// The digest of each part of a section, by the name of the part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartList(BTreeMap<PartName, Digest>);

impl PartList {
    /// The list with these parts, in any order. They come from a store, where somebody can have altered them by hand.
    ///
    /// It stops at the first row that it refuses, and so at the latest after [`MOST_PARTS`] and one more: there are no more
    /// names, and the next row has one of them again.
    ///
    /// # Errors
    ///
    /// [`PartRefused`], with the first part that is there twice or that has the digest of nothing.
    pub fn of_rows(
        rows: impl IntoIterator<Item = (PartName, Digest)>,
    ) -> Result<Self, PartRefused> {
        let mut list = Self::default();
        for (part, digest) in rows {
            add(&mut list.0, part, digest)?;
        }
        Ok(list)
    }

    /// The digest of each part.
    #[must_use]
    pub const fn digests(&self) -> &BTreeMap<PartName, Digest> {
        &self.0
    }

    /// The canonical text, and `{}` for a section without parts.
    #[must_use]
    pub fn text(&self) -> String {
        let digests = self.0.iter();
        written(digests.map(|(name, digest)| (name, format!("\"{digest}\""))))
    }

    /// The digest of the text, which is that of the section.
    #[must_use]
    pub fn digest(&self) -> Digest {
        Digest::of(self.text().as_bytes())
    }
}

/// Which parts of which sections a revision changed or emptied. No section in it is without a part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedParts(BTreeMap<Section, BTreeMap<PartName, Option<Digest>>>);

impl ChangedParts {
    /// What a revision changes in these sections, each with its list before and after. A part has changed when it has
    /// another digest after, or when only one of the two lists has it, and for no other reason.
    pub(crate) fn between<'a>(
        sections: impl IntoIterator<Item = (Section, &'a PartList, &'a PartList)>,
    ) -> Self {
        let mut changed = Self::default();
        for (section, before, after) in sections {
            let (before, after) = (before.digests(), after.digests());
            let emptied = before.keys().filter(|name| !after.contains_key(name));
            let emptied = emptied.map(|name| (*name, None));
            let new = after
                .iter()
                .filter(|(name, digest)| before.get(name) != Some(digest));
            let new = new.map(|(name, digest)| (*name, Some(*digest)));
            let parts: BTreeMap<_, _> = emptied.chain(new).collect();
            if !parts.is_empty() {
                changed.0.insert(section, parts);
            }
        }
        changed
    }

    /// Each part, with its new digest or `None` when the revision emptied it.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (Section, PartName, Option<Digest>)> {
        let sections = self.0.iter();
        sections.flat_map(|(section, parts)| {
            let parts = parts.iter();
            parts.map(|(name, digest)| (*section, *name, *digest))
        })
    }

    /// What a revision changed that has these rows, in any order: the section, the part, and its new digest or `None` when
    /// the revision emptied it. They come from a store too.
    ///
    /// It stops at the first row that it refuses, and so at the latest after one row more than all sections together have
    /// parts, which is [`MOST_PARTS`] for each.
    ///
    /// # Errors
    ///
    /// [`ChangeRefused`], with the first part that is there twice in its section, or that has the digest of nothing and is
    /// not emptied.
    pub fn of_rows(
        rows: impl IntoIterator<Item = (Section, PartName, Option<Digest>)>,
    ) -> Result<Self, ChangeRefused> {
        let mut changed = Self::default();
        for (section, part, digest) in rows {
            let parts = changed.0.entry(section).or_default();
            add(parts, part, digest).map_err(|part| ChangeRefused { section, part })?;
        }
        Ok(changed)
    }

    /// The canonical text, and `{}` when the revision changed none.
    #[must_use]
    pub fn text(&self) -> String {
        let mut sections: Vec<_> = self.0.iter().collect();
        sections.sort_unstable_by_key(|(section, _)| section.name());
        written(sections.into_iter().map(|(section, parts)| {
            let digest = |digest: &Option<Digest>| match digest {
                Some(digest) => format!("\"{digest}\""),
                None => "null".to_owned(),
            };
            let parts = parts.iter().map(|(name, part)| (name, digest(part)));
            (section.name(), written(parts))
        }))
    }

    /// The digest of the text.
    #[must_use]
    pub fn digest(&self) -> Digest {
        Digest::of(self.text().as_bytes())
    }
}

/// Puts a part with this digest to the others of its section. `None` is that of one that was emptied.
fn add<D: Copy + Into<Option<Digest>>>(
    parts: &mut BTreeMap<PartName, D>,
    part: PartName,
    digest: D,
) -> Result<(), PartRefused> {
    if digest.into() == Some(*OF_NOTHING) {
        return Err(PartRefused::OfNothing { part });
    }
    match parts.insert(part, digest) {
        None => Ok(()),
        Some(_) => Err(PartRefused::Twice { part }),
    }
}

/// The text of an object with these members, which come in the order of their names. No name here has a character that
/// would have to be escaped.
fn written(members: impl Iterator<Item = (impl fmt::Display, String)>) -> String {
    let members = members.map(|(name, value)| format!("\"{name}\":{value}"));
    format!("{{{}}}", members.collect::<Vec<_>>().join(","))
}

/// Why a part cannot be one of a section, beside the others that were given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartRefused {
    /// It is there twice.
    Twice {
        /// The part.
        part: PartName,
    },
    /// Its digest is that of `{}`, and a part that is empty does not exist.
    OfNothing {
        /// The part.
        part: PartName,
    },
}

impl fmt::Display for PartRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Twice { part } => write!(f, "the part {part} is there twice"),
            Self::OfNothing { part } => write!(f, "the part {part} has the digest of nothing"),
        }
    }
}

impl Error for PartRefused {}

/// Why a revision cannot have changed this part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeRefused {
    /// The section that the part is one of.
    pub section: Section,
    /// The part, and why.
    pub part: PartRefused,
}

impl fmt::Display for ChangeRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { section, part } = self;
        write!(f, "in the section {}, {part}", section.name())
    }
}

impl Error for ChangeRefused {}

#[cfg(test)]
mod tests;
