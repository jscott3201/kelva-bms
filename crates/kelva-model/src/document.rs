//! What one section of a site revision says, in the [parts](crate::revision::section_parts) whose bytes are digested and
//! stored.
//!
//! A section is an object of its [records](crate::record), by their names. Each record is an object of its rows,
//! by what a row is found by, and each row an object of its fields:
//!
//! ```json
//! {"grant":{"gt_01…":{"principal":"us_01…","right":"publish","scope":"st_01…"}}}
//! ```
//!
//! That is all that a document is held to here. Only the names of records and of fields are looked at. The value
//! of a field can be any JSON, an object with any keys included. Whether it makes sense, and whether an id leads to
//! something, is for whoever checks a draft before it is published.

use std::error::Error;
use std::fmt;

use kelva_base::digest::Digest;
use serde_json::Value;

use crate::canonical::{self, Reason, Refused};
use crate::load;
use crate::record::{FieldRefused, RECORDS, Record, shown};
use crate::revision::section_parts::{SectionPart, SectionParts};
use crate::section::Section;

/// The content of one section: the [canonical] text of each of its parts, and the digest of the list of them.
///
/// Every record in one that [`new`](Self::new) made belongs to the section, and every field is declared and
/// [configured](crate::record). One of a published revision is as it was published, whatever is declared now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SectionDocument {
    section: Section,
    parts: SectionParts,
    digest: Digest,
    weight: usize,
}

impl SectionDocument {
    /// The content of `section` that `document` says.
    ///
    /// `serde_json` makes a `null` of a number that is not finite. It is refused here like any other, and only
    /// the caller can say which number it was.
    ///
    /// # Errors
    ///
    /// [`DocumentRefused`], when it has no canonical form or something in it does not belong there.
    pub fn new(section: Section, document: &Value) -> Result<Self, DocumentRefused> {
        Self::of(RECORDS, section, document)
    }

    /// Like [`new`](Self::new), for the fields of these records.
    pub(crate) fn of(
        records: &[Record],
        section: Section,
        document: &Value,
    ) -> Result<Self, DocumentRefused> {
        check(records, section, document)?;
        Ok(Self::with(section, SectionParts::cut(document)?))
    }

    /// The content of a section that has nothing in it.
    #[must_use]
    pub fn empty(section: Section) -> Self {
        Self::with(section, SectionParts::default())
    }

    /// The content with these parts, which are some that this module has made before.
    pub(crate) fn with(section: Section, parts: SectionParts) -> Self {
        let texts = parts.parts().values().map(SectionPart::text);
        Self {
            section,
            digest: parts.list().digest(),
            weight: texts.map(load::weight).sum(),
            parts,
        }
    }

    /// Which section it is the content of.
    #[must_use]
    pub const fn section(&self) -> Section {
        self.section
    }

    /// The parts. [`canonical::read`] makes a document of the text of each again, with its records.
    #[must_use]
    pub const fn parts(&self) -> &SectionParts {
        &self.parts
    }

    pub(crate) fn into_parts(self) -> SectionParts {
        self.parts
    }

    /// How many bytes the texts of the parts have together.
    pub(crate) fn length(&self) -> usize {
        let parts = self.parts.parts().values();
        parts.map(|part| part.text().len()).sum()
    }

    /// The digest of the list of the parts.
    #[must_use]
    pub const fn digest(&self) -> Digest {
        self.digest
    }

    /// What the content takes in memory, as [`load`] counts it: the sum over the parts.
    pub(crate) const fn weight(&self) -> usize {
        self.weight
    }
}

/// Whether every record of `document` belongs to `section`, and every field of it into a revision. It looks at no
/// value of a field. Whether there is a row in each record, and only objects, [`SectionParts::cut`] looks at as well.
fn check(records: &[Record], section: Section, document: &Value) -> Result<(), DocumentRefused> {
    for (name, rows) in object(document)? {
        let of_section = |record: &&Record| record.section == section && record.name == name;
        let Some(record) = records.iter().find(of_section) else {
            let record = shown(name);
            return Err(DocumentRefused::NoSuchRecord { section, record });
        };
        let rows = object(rows)?;
        if rows.is_empty() {
            return Err(DocumentRefused::NotRows);
        }
        for row in rows.values() {
            for field in object(row)?.keys() {
                record.configured(field)?;
            }
        }
    }
    Ok(())
}

fn object(value: &Value) -> Result<&serde_json::Map<String, Value>, DocumentRefused> {
    match value {
        Value::Object(members) => Ok(members),
        // It can be a number that is not finite, and not only something in the wrong place.
        Value::Null => Err(Refused {
            reason: Reason::Null,
            at: None,
        }
        .into()),
        _ => Err(DocumentRefused::NotRows),
    }
}

/// Why something is not the content of a section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentRefused {
    /// It has no canonical form.
    Form(canonical::Refused),
    /// It is not made of records, rows and fields, or it has a record without a row, which is left out instead.
    NotRows,
    /// The section has no record of this name.
    NoSuchRecord {
        /// The section.
        section: Section,
        /// The name that was given, cut after 64 characters, with those that cannot be seen spelled out.
        record: String,
    },
    /// A record has a field that belongs into no revision, or that nobody has declared.
    Field(FieldRefused),
}

impl From<canonical::Refused> for DocumentRefused {
    fn from(refused: canonical::Refused) -> Self {
        Self::Form(refused)
    }
}

impl From<FieldRefused> for DocumentRefused {
    fn from(refused: FieldRefused) -> Self {
        Self::Field(refused)
    }
}

impl fmt::Display for DocumentRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Form(refused) => refused.fmt(f),
            Self::NotRows => f.write_str(
                "a section is an object of records, a record an object of at least one row, and a row an object",
            ),
            Self::NoSuchRecord { section, record } => write!(
                f,
                "the section {} has no record with the name \"{record}\"",
                section.name()
            ),
            Self::Field(refused) => refused.fmt(f),
        }
    }
}

impl Error for DocumentRefused {}

#[cfg(test)]
pub(crate) mod tests;
