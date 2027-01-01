//! The parts that a section is cut into, their names, and the digests over them.
//!
//! So far these are types and functions only: a revision still stores the [document](crate::document) of a whole section,
//! and nothing of this is in the store.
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

use kelva_base::digest::Digest;
use kelva_base::id::{first_by_form, is_ulid_character};
use serde_json::{Map, Value};

use crate::canonical::{self, Refused, SomeRows};
use crate::document::DocumentRefused;
use crate::record::shown;
use crate::section::Section;

/// The most parts that a section has: one for each two characters that an id can end in, and the part `_`.
pub const MOST_PARTS: usize = 32 * 32 + 1;

/// The bytes of the list of all [`MOST_PARTS`]. Each takes `"00":"",` and its digest. The comma that the last one does not
/// have and the second character that `_` does not have are the two braces.
const LONGEST_LIST: usize = MOST_PARTS * (r#""00":"","#.len() + 64);

/// The name of a part: the last two characters of an id, or `_` for the records without one.
///
/// It prints as, and parses from, its one spelling. Names are in the order of their texts, which is that of the canonical
/// form: a digit first, then `_`, then a letter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartName([u8; 2]);

impl PartName {
    /// `_`, the part of every record that has no id in its key. The character is in no id, so no other name begins with it.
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
    /// - [`DocumentRefused::Form`], when a part has no canonical form. The bounds of a document hold for each part by
    ///   itself here, and not for all of them together.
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
        let parts = parts.into_iter().map(|(name, records)| {
            let text = canonical::write_rows(records)?;
            let digest = Digest::of(text.as_bytes());
            Ok((name, SectionPart { text, digest }))
        });
        parts.collect::<Result<_, _>>().map(Self)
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
    /// Reads the text of a list, which can be anything: what is stored can be altered by hand.
    ///
    /// # Errors
    ///
    /// [`ListRefused`], for every text that [`text`](Self::text) never gives. One that is longer than the list of
    /// [`MOST_PARTS`] is not looked at, so the work and the memory have a bound.
    pub fn read(text: &str) -> Result<Self, ListRefused> {
        if text.len() > LONGEST_LIST {
            return Err(ListRefused::TooLong);
        }
        let list = canonical::read(text).map_err(ListRefused::Form)?;
        let list = list.as_object().ok_or(ListRefused::NotAnObject)?;
        let parts = list.iter().map(|(name, digest)| {
            let part = name.parse::<PartName>();
            let part = part.map_err(|_| ListRefused::Name { name: shown(name) })?;
            let digest = digest.as_str().and_then(|digest| digest.parse().ok());
            Ok((part, digest.ok_or(ListRefused::Digest { part })?))
        });
        let list = Self(parts.collect::<Result<_, _>>()?);
        if list.text() == text {
            Ok(list)
        } else {
            Err(ListRefused::NotCanonical)
        }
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

impl From<BTreeMap<PartName, Digest>> for PartList {
    fn from(digests: BTreeMap<PartName, Digest>) -> Self {
        Self(digests)
    }
}

/// Which parts of which sections a revision changed or emptied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedParts(BTreeMap<Section, BTreeMap<PartName, Option<Digest>>>);

impl ChangedParts {
    /// The canonical text, and `{}` when the revision changed none. A section without a changed part is left out.
    #[must_use]
    pub fn text(&self) -> String {
        let sections = self.0.iter().filter(|(_, parts)| !parts.is_empty());
        let mut sections: Vec<_> = sections.collect();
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

/// From the parts of each section, with the new digest of each part that was changed and `None` for one that was emptied.
impl From<BTreeMap<Section, BTreeMap<PartName, Option<Digest>>>> for ChangedParts {
    fn from(parts: BTreeMap<Section, BTreeMap<PartName, Option<Digest>>>) -> Self {
        Self(parts)
    }
}

/// The text of an object with these members, which come in the order of their names. No name here has a character that
/// would have to be escaped.
fn written(members: impl Iterator<Item = (impl fmt::Display, String)>) -> String {
    let members = members.map(|(name, value)| format!("\"{name}\":{value}"));
    format!("{{{}}}", members.collect::<Vec<_>>().join(","))
}

/// Why a text is not the list of the parts of a section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListRefused {
    /// It is longer than the list of [`MOST_PARTS`].
    TooLong,
    /// It is no document. This is also the reason when a name is there twice.
    Form(Refused),
    /// It is a document, and no object.
    NotAnObject,
    /// Something stands under a name that no part has.
    Name {
        /// The name, cut after 64 characters, with those that cannot be seen spelled out.
        name: String,
    },
    /// What stands under the name of this part is not 64 hexadecimal digits in lower case.
    Digest {
        /// The part.
        part: PartName,
    },
    /// It says what a list can say, in another way than the canonical one.
    NotCanonical,
}

impl fmt::Display for ListRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the list of the parts of a section ")?;
        match self {
            Self::TooLong => write!(f, "is longer than one of {MOST_PARTS} parts"),
            Self::Form(refused) => write!(f, "cannot be read: {refused}"),
            Self::NotAnObject => f.write_str("is no object"),
            Self::Name { name } => write!(f, "has the name \"{name}\": {NotAPartName}"),
            Self::Digest { part } => write!(f, "has no digest under the name of the part {part}"),
            Self::NotCanonical => f.write_str("is not in its canonical form"),
        }
    }
}

impl Error for ListRefused {}

#[cfg(test)]
mod tests;
