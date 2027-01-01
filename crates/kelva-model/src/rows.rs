//! What a revision says, as records by id.
//!
//! The [plan](crate::plan) and a [draft](crate::draft) read rows, and never the document of a section or how it is
//! stored.
//!
//! Whoever has rows that did not come out of a draft, such as those that the node file says, reads those [of the
//! head](HeadRows) and asks for the [difference](Difference). It names each row as a plan does, and it is what a draft of
//! it is [filled](crate::draft::filling) with.

mod difference;
mod of_a_head;

use std::collections::BTreeMap;

use rusqlite::Transaction;
use serde_json::{Map, Value};

pub use self::difference::{Difference, NoDifference};
pub use self::of_a_head::{HeadNotRead, HeadRows};
use crate::canonical;
use crate::document::{DocumentRefused, SectionDocument};
use crate::record::Record;
use crate::revision::{Digests, Lists, Unreadable, section_parts::PartName};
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

/// The rows of a site configuration, or of some of its sections.
///
/// Nothing here says which section a row was in: that is the one which the declaration of its record names. So whoever
/// makes this out of the sections of a head refuses a record that is outside its section first, as [`HeadRows`] does.
pub type SiteRows = BTreeMap<RowId, Fields>;

/// The rows of a section: by the name of their record, and then by what they are found by.
pub(crate) type Records = BTreeMap<String, BTreeMap<String, Fields>>;

/// The rows of a revision, or of a site without one. A section is read when it is first asked for, and held against
/// its digest then.
///
/// They are always those that the revision has. Whoever wants others takes [all of them](Self::all) out and changes
/// those.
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

    /// Reads each of these sections that was not read before.
    fn read(&mut self, sections: &[Section]) -> Result<(), Unreadable> {
        let missing = sections.iter().copied();
        let missing = missing.filter(|it| !self.sections.contains_key(it));
        let missing: Vec<_> = missing.collect();
        let Some(of) = self.of.filter(|_| !missing.is_empty()) else {
            let none = missing.into_iter().map(|it| (it, Records::new()));
            self.sections.extend(none);
            return Ok(());
        };
        let lists = Lists::read(self.moment, of, missing.iter().copied())?;
        for section in missing {
            let (records, ()) = lists.rows(self.moment, section, |_| Ok::<_, Unreadable>(()))?;
            self.sections.insert(section, records);
        }
        Ok(())
    }

    /// Whether `section` has the same content here and there. It reads no part.
    pub(crate) fn has_the_same(&self, other: &Self, section: Section) -> bool {
        let digest = |of: &Digests| of.cite(section).section_digest;
        self.of.map(digest) == other.of.map(digest)
    }

    /// What these sections take in memory. It reads one of them at a time, and keeps none. Nothing is built of them from
    /// where they take more than `most` together.
    pub(crate) fn weight_of(&self, sections: &[Section], most: usize) -> Result<usize, Unreadable> {
        let Some(of) = self.of else {
            return Ok(0);
        };
        let lists = Lists::read(self.moment, of, sections.iter().copied())?;
        let mut weight = 0;
        for section in sections {
            lists.weight(self.moment, *section, |more| {
                weight += more;
                weight <= most
            })?;
        }
        Ok(weight)
    }

    /// The row of `record` that is found by `key`.
    pub(crate) fn row(
        &mut self,
        record: &Record,
        key: &str,
    ) -> Result<Option<&Fields>, Unreadable> {
        self.read(&[record.section])?;
        let records = self.sections.get(&record.section);
        let rows = records.and_then(|records| records.get(record.name));
        Ok(rows.and_then(|rows| rows.get(key)))
    }

    /// The row, of a record that nobody has declared here. It can be in any of these sections.
    pub(crate) fn row_in(
        &mut self,
        sections: &[Section],
        row: &RowId,
    ) -> Result<Option<&Fields>, Unreadable> {
        self.read(sections)?;
        let mut sections = sections.iter().filter_map(|it| self.sections.get(it));
        Ok(sections.find_map(|records| records.get(&row.record)?.get(&row.key)))
    }

    /// Every section, also one without a row. They belong to the caller then.
    pub(crate) fn all(mut self) -> Result<BTreeMap<Section, Records>, Unreadable> {
        self.read(&Section::ALL)?;
        Ok(self.sections)
    }
}

/// The rows of `section` in the revision with these digests, for somebody who keeps them, and none for `None`. Before
/// anything is built, `may` is told how much the section takes in memory, and can refuse it.
pub(crate) fn section<T, E: From<Unreadable>>(
    moment: &Transaction<'_>,
    of: Option<&Digests>,
    section: Section,
    may: impl FnOnce(usize) -> Result<T, E>,
) -> Result<(Records, T), E> {
    let Some(of) = of else {
        return Ok((Records::new(), may(0)?));
    };
    let lists = Lists::read(moment, of, [section])?;
    lists.rows(moment, section, |document| may(document.weight()))
}

/// The rows of the part with this name, which has this text. `None` when it is no part of this name: when something else
/// than rows is in it, a record without one, or a row whose key belongs to another part. No node writes such a one.
pub(crate) fn of_part(name: PartName, text: &str) -> Option<Records> {
    let records = canonical::read(text).ok().and_then(records)?;
    let is_right = records.values().all(|rows| {
        let mut keys = rows.keys();
        !rows.is_empty() && keys.all(|key| PartName::of_key(key) == name)
    });
    is_right.then_some(records)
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

/// The canonical text of a row that comes out of a revision, and `None` for no row.
pub(crate) fn text_of(fields: Option<&Fields>) -> Result<Option<String>, canonical::Refused> {
    // It was read from such a text.
    let write = |it| canonical::write_row(it, canonical::MAX_BYTES, canonical::DEPTH_OF_A_ROW);
    fields.map(write).transpose()
}

/// What `section` says when it has these rows, to be published.
pub(crate) fn document(
    declared: &[Record],
    section: Section,
    records: Records,
) -> Result<SectionDocument, DocumentRefused> {
    // A record without a row is left out.
    let records = records.into_iter().filter(|(_, rows)| !rows.is_empty());
    let records = records.map(|(name, rows)| {
        let rows = rows.into_iter();
        let rows = rows.map(|(key, fields)| (key, Value::Object(fields)));
        (name, Value::Object(rows.collect()))
    });
    SectionDocument::of(declared, section, &Value::Object(records.collect()))
}

#[cfg(test)]
pub(crate) mod tests;
