//! What a revision says, as records by id.
//!
//! This is the one place that knows how a section is stored. A [draft](crate::draft) reads rows, and
//! never the document of a section.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use rusqlite::Transaction;
use serde_json::{Map, Value};

use crate::canonical;
use crate::record::Record;
use crate::revision::{self, Digests, Part, Unreadable};
use crate::section::Section;

/// The fields of one row, by their names.
pub type Fields = Map<String, Value>;

/// Which row it is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowId {
    /// The name of its record.
    pub record: String,
    /// What it is found by.
    pub key: String,
}

/// The rows of a section: by the name of their record, and then by what they are found by.
type Records = BTreeMap<String, BTreeMap<String, Fields>>;

/// The rows of a revision, or of a site without one. A section is read when it is first asked for, and held against
/// its digest then.
pub(crate) struct Rows<'a, 'c> {
    moment: &'a Transaction<'c>,
    of: Option<&'a Digests>,
    sections: BTreeMap<Section, Records>,
}

impl<'a, 'c> Rows<'a, 'c> {
    /// Those of the revision with these digests, and none at all for `None`.
    pub(crate) const fn of(moment: &'a Transaction<'c>, revision: Option<&'a Digests>) -> Self {
        Self {
            moment,
            of: revision,
            sections: BTreeMap::new(),
        }
    }

    /// The rows of `section`.
    fn section(&mut self, section: Section) -> Result<&mut Records, Unreadable> {
        match self.sections.entry(section) {
            Entry::Occupied(records) => Ok(records.into_mut()),
            Entry::Vacant(place) => {
                let of = self.of;
                let records = of.map(|revision| read(self.moment, revision, section));
                Ok(place.insert(records.transpose()?.unwrap_or_default()))
            }
        }
    }

    /// Whether the section of `record` has the same content here and there. It reads no document.
    pub(crate) fn has_the_section_of(&self, other: &Self, record: &Record) -> bool {
        let digest = |of: &Digests| of.cite(record.section).section_digest;
        self.of.map(digest) == other.of.map(digest)
    }

    /// The row of `record` that is found by `key`.
    pub(crate) fn row(
        &mut self,
        record: &Record,
        key: &str,
    ) -> Result<Option<&Fields>, Unreadable> {
        let records = self.section(record.section)?;
        Ok(records.get(record.name).and_then(|rows| rows.get(key)))
    }
}

fn read(moment: &Transaction<'_>, of: &Digests, section: Section) -> Result<Records, Unreadable> {
    let document = revision::document(moment, of, section)?;
    let records = canonical::read(document.text()).ok().and_then(records);
    // The digest is right, so somebody has worked it out again for something that no node writes.
    records.ok_or(Unreadable::Altered {
        revision: of.revision(),
        part: Part::Section(section),
    })
}

fn records(document: Value) -> Option<Records> {
    let object = |value| match value {
        Value::Object(members) => Some(members),
        _ => None,
    };
    let rows = |(name, rows)| {
        let rows = object(rows)?.into_iter();
        let rows = rows.map(|(key, row)| Some((key, object(row)?)));
        Some((name, rows.collect::<Option<_>>()?))
    };
    object(document)?.into_iter().map(rows).collect()
}
