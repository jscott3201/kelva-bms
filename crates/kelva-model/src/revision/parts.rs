//! The two tables of the [parts](super::section_parts) of the sections, and what holds them against the digests of a
//! revision.
//!
//! Whoever reads what a revision says goes by [`Lists`], and by nothing else. What comes out is the whole section or an
//! error.

use std::collections::BTreeMap;

use kelva_base::digest::Digest;
use kelva_base::store::{Shape, StoreError};
use rusqlite::types::ValueRef;
use rusqlite::{OptionalExtension, Row, Statement, Transaction};

use super::row::{altered, unreadable};
use super::section_parts::{
    ChangedParts, MOST_PARTS, PartList, PartName, SectionPart, SectionParts,
};
use super::{Digests, NotPublished, Part, Unreadable};
use crate::canonical;
use crate::document::SectionDocument;
use crate::rows::{self, Records};
use crate::section::Section;

/// The text of every part that a revision has, once.
pub(super) const PARTS: Shape = Shape {
    name: "model_section_part",
    table: "\
CREATE TABLE model_section_part (
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    document TEXT NOT NULL
) STRICT",
    indexes: &[(
        "model_section_part_by_digest",
        "CREATE UNIQUE INDEX model_section_part_by_digest ON model_section_part (digest)",
    )],
};

/// Which parts a revision changed. One without a digest it emptied.
pub(super) const CHANGES: Shape = Shape {
    name: "model_revision_part",
    table: "\
CREATE TABLE model_revision_part (
    revision INTEGER NOT NULL CHECK (revision > 0),
    section TEXT NOT NULL CHECK (octet_length(section) <= 32),
    part TEXT NOT NULL CHECK (octet_length(part) <= 2),
    digest BLOB CHECK (length(digest) = 32)
) STRICT",
    indexes: &[
        (
            "model_revision_part_by_digest",
            "CREATE INDEX model_revision_part_by_digest ON model_revision_part (digest)",
        ),
        (
            "model_revision_part_by_part",
            "CREATE UNIQUE INDEX model_revision_part_by_part ON model_revision_part (section, part, revision)",
        ),
        (
            "model_revision_part_by_revision",
            "CREATE INDEX model_revision_part_by_revision ON model_revision_part (revision)",
        ),
    ],
};

/// The most bytes that the parts of one section have together when it is read.
const MOST_TEXT: usize = 128 * 1024 * 1024;

/// What a row says that it changed, for whoever finds it by its revision and so reads the table. Of a name or a digest with
/// more bytes than any has, it gives one that is none: SQLite knows the length of a value without reading it.
///
/// [`expect_no_long_name`] is no help there. It asks the index by section, part and revision, and in an altered store the
/// table can have a long name that this index does not have.
const SHORT: &str = "\
iif(octet_length(section) > 32, '', section), iif(octet_length(part) > 2, '', part), iif(octet_length(digest) > 32, x'', digest)";

/// Which parts some sections of a revision have.
///
/// The list of each was held against the digest of its section, and then what is stored under the number of the revision
/// against what its row says that it changed. So whoever has this is sure of both.
pub(crate) struct Lists<'a> {
    of: &'a Digests,
    lists: BTreeMap<Section, PartList>,
}

impl<'a> Lists<'a> {
    /// Those of these sections in the revision with these digests. Nothing is looked up for a section with nothing in it.
    pub(crate) fn read(
        moment: &Transaction<'_>,
        of: &'a Digests,
        sections: impl IntoIterator<Item = Section>,
    ) -> Result<Self, Unreadable> {
        expect_no_long_name(moment, of)?;
        Self::read_more(moment, of, sections)
    }

    /// The same for somebody who has [asked](expect_no_long_name) before in this transaction. That looks at every row, so who
    /// reads many revisions does it once.
    pub(crate) fn read_more(
        moment: &Transaction<'_>,
        of: &'a Digests,
        sections: impl IntoIterator<Item = Section>,
    ) -> Result<Self, Unreadable> {
        let nothing = PartList::default().digest();
        let list = |section| {
            let list = if of.cite(section).section_digest == nothing {
                PartList::default()
            } else {
                list(moment, of, section)?
            };
            Ok((section, list))
        };
        Self::held(moment, of, sections.into_iter().map(list))
    }

    /// Those of every section, for the next revision. A section with nothing in it is looked up as well: a row that
    /// somebody has put under an old number there is no part of this revision, and would be one of the next.
    pub(super) fn of_a_base(moment: &Transaction<'_>, of: &'a Digests) -> Result<Self, Unreadable> {
        expect_no_long_name(moment, of)?;
        let list = |section| Ok((section, list(moment, of, section)?));
        Self::held(moment, of, Section::ALL.into_iter().map(list))
    }

    fn held(
        moment: &Transaction<'_>,
        of: &'a Digests,
        lists: impl Iterator<Item = Result<(Section, PartList), Unreadable>>,
    ) -> Result<Self, Unreadable> {
        let lists = lists.collect::<Result<_, _>>()?;
        expect_its_changes(moment, of)?;
        Ok(Self { of, lists })
    }

    /// What the revision says in `section`, each part held against its digest. Nothing is built of it.
    pub(crate) fn document(
        &self,
        moment: &Transaction<'_>,
        section: Section,
    ) -> Result<SectionDocument, Unreadable> {
        self.texts(moment, section, MOST_TEXT)
    }

    /// The rows of `section`. Before any of them is built, `may` is shown what the section has, and can refuse it.
    pub(crate) fn rows<T, E: From<Unreadable>>(
        &self,
        moment: &Transaction<'_>,
        section: Section,
        may: impl FnOnce(&SectionDocument) -> Result<T, E>,
    ) -> Result<(Records, T), E> {
        let document = self.texts(moment, section, MOST_TEXT)?;
        let allowed = may(&document)?;
        let mut records = Records::new();
        // The text of a part is gone once its rows are there.
        for (name, part) in document.into_parts().into_parts() {
            for (record, rows) in self.rows_of(section, name, &part)? {
                records.entry(record).or_default().extend(rows);
            }
        }
        Ok((records, allowed))
    }

    /// The lists, in the order of [`Section::ALL`].
    pub(super) fn into_lists(mut self) -> [PartList; Section::ALL.len()] {
        Section::ALL.map(|section| self.lists.remove(&section).unwrap_or_default())
    }

    /// The texts of `section`, each held against its digest, and nothing else about them. They have `most` bytes together
    /// at most. One that is longer than a whole document is not the node's, and is not even read.
    fn texts(
        &self,
        moment: &Transaction<'_>,
        section: Section,
        most: usize,
    ) -> Result<SectionDocument, Unreadable> {
        let sql = "SELECT document FROM model_section_part WHERE digest = ?1 AND octet_length(document) <= ?2";
        let mut find = moment.prepare(sql)?;
        let list = self.lists.get(&section);
        let mut left = most;
        let mut parts = BTreeMap::new();
        for (name, digest) in list.into_iter().flat_map(PartList::digests) {
            let row = (digest.as_bytes(), canonical::MAX_BYTES as i64);
            let found = find.query_row(row, |row| row.get(0)).optional();
            let of_part = Part::OfSection(section, *name);
            let found = found.map_err(|error| unreadable(error, self.number(), of_part))?;
            let found = found.map(SectionPart::of);
            let found = found.filter(|found| found.digest() == *digest);
            let found = found.ok_or_else(|| altered(self.number(), of_part))?;
            let rest = left.checked_sub(found.text().len());
            left = rest.ok_or_else(|| altered(self.number(), Part::Section(section)))?;
            parts.insert(*name, found);
        }
        Ok(SectionDocument::with(section, SectionParts::of(parts)))
    }

    /// The rows of a part whose text has its digest. Somebody has worked that out again when no node writes such a text.
    fn rows_of(
        &self,
        section: Section,
        name: PartName,
        part: &SectionPart,
    ) -> Result<Records, Unreadable> {
        let rows = rows::of_part(part.text());
        rows.ok_or_else(|| altered(self.number(), Part::OfSection(section, name)))
    }

    const fn number(&self) -> i64 {
        self.of.revision as i64
    }
}

/// Refuses when a row has a longer name than there can be, whatever its number is. Each look-up that meets such a name in the
/// index loads it to compare it, so this is asked once before them. It loads none, and it asks the index that they go
/// through: in an altered store that one can have a name that the table does not have.
pub(super) fn expect_no_long_name(
    moment: &Transaction<'_>,
    of: &Digests,
) -> Result<(), Unreadable> {
    let sql = "\
SELECT EXISTS (
    SELECT 1 FROM model_revision_part INDEXED BY model_revision_part_by_part
    WHERE octet_length(section) > 32 OR octet_length(part) > 2
)";
    let has_one: bool = moment.query_row(sql, [], |row| row.get(0))?;
    // It can be in the way of any revision, so nothing else of this one is named.
    (!has_one)
        .then_some(())
        .ok_or_else(|| altered(of.revision as i64, Part::Record))
}

/// The parts that `section` has in the revision with these digests: for each name its newest row up to that revision, when
/// there is one and it has a digest.
///
/// It goes from one name to the next and looks each one up, so it takes as long for an old site as for a new one. It does so
/// whatever the names are and whether they count for this revision, so it ends when there is one more than there can be.
fn list(moment: &Transaction<'_>, of: &Digests, section: Section) -> Result<PartList, Unreadable> {
    let sql = "\
WITH RECURSIVE named (part) AS (
    SELECT min(part) FROM model_revision_part WHERE section = ?1
    UNION ALL
    SELECT (SELECT min(part) FROM model_revision_part WHERE section = ?1 AND part > named.part)
    FROM named WHERE named.part IS NOT NULL LIMIT ?3
)
SELECT named.part, iif(octet_length(newest.digest) > 32, x'', newest.digest)
FROM named LEFT JOIN model_revision_part AS newest ON newest.rowid = (
    SELECT rowid FROM model_revision_part WHERE section = ?1 AND part = named.part AND revision <= ?2
    ORDER BY revision DESC LIMIT 1
)
WHERE named.part IS NOT NULL";
    // Only who reads for the next revision looks for the parts of an empty section.
    let is_empty = of.cite(section).section_digest == PartList::default().digest();
    let part = if is_empty {
        Part::EmptySection(section)
    } else {
        Part::Section(section)
    };
    let number = of.revision as i64;
    let mut find = moment.prepare(sql)?;
    let mut read = || {
        let mut rows = find.query((section.name(), number, MOST_PARTS as i64 + 1))?;
        let (mut names, mut list) = (0, Vec::new());
        while let Some(row) = rows.next()? {
            names += 1;
            if names > MOST_PARTS {
                return Ok(None);
            }
            // One that the revision does not have or has emptied can have any name.
            let Some(digest) = row.get(1)? else { continue };
            let Some(name) = part_in(row.get_ref(0)?) else {
                return Ok(None);
            };
            list.push((name, Digest::from_bytes(digest)));
        }
        Ok(Some(list))
    };
    let rows = read().map_err(|error| unreadable(error, number, part))?;
    let list = rows.and_then(|rows| PartList::of_rows(rows).ok());
    let list = list.filter(|list| list.digest() == of.cite(section).section_digest);
    list.ok_or_else(|| altered(number, part))
}

/// Holds the rows that are stored under the number of the revision against the digest that its own row has of them.
fn expect_its_changes(moment: &Transaction<'_>, of: &Digests) -> Result<(), Unreadable> {
    // One more than any revision can have.
    let most = Section::ALL.len() * MOST_PARTS + 1;
    let number = of.revision as i64;
    let sql = format!("SELECT {SHORT} FROM model_revision_part WHERE revision = ?1 LIMIT ?2");
    let mut find = moment.prepare(&sql)?;
    let rows = find.query_map((number, most as i64), change_in)?;
    let rows = rows.collect::<rusqlite::Result<Option<Vec<_>>>>();
    let rows = rows.map_err(|error| unreadable(error, number, Part::Record))?;
    let changed = rows.and_then(|rows| ChangedParts::of_rows(rows).ok());
    let is_right = changed.is_some_and(|changed| changed.digest() == of.changed_parts);
    // Nobody can say which of them it is.
    is_right
        .then_some(())
        .ok_or_else(|| altered(number, Part::Record))
}

/// Refuses when a part is named under a number above that of the head. Nobody reads such a row, and the revision that gets
/// the number would take it for its own. It names the one with the lowest number, and of several the one that was stored
/// first. So it reads one row, however many there are, while nobody else can write.
///
/// The revision 1 is stored together with its names. So without a head any row refuses it, whatever its number and its names
/// are, and also one that only the table has, or only one of the two indexes that a reader goes through: nobody could read the
/// revision 1 beside it. No name is read for that. When the row cannot be found by its number, it is named under that one.
pub(super) fn expect_none_later(
    change: &Transaction<'_>,
    head: Option<u64>,
) -> Result<(), NotPublished> {
    let above = head.map_or(i64::MIN, |head| i64::try_from(head).unwrap_or(i64::MAX));
    let sql = format!(
        "SELECT {SHORT}, revision FROM model_revision_part WHERE revision > ? ORDER BY revision, rowid LIMIT 1"
    );
    let later = change.query_row(&sql, [above], |row| {
        // Whatever is wrong with the rest of the row, its number is above that of the head.
        let named = change_in(row).ok().flatten();
        Ok((
            row.get::<_, i64>(3)?,
            named.map(|(section, part, _)| (section, part)),
        ))
    });
    let any = "\
SELECT EXISTS (SELECT 1 FROM model_revision_part NOT INDEXED)
    OR EXISTS (SELECT 1 FROM model_revision_part INDEXED BY model_revision_part_by_part)
    OR EXISTS (SELECT 1 FROM model_revision_part INDEXED BY model_revision_part_by_revision)";
    let later = if head.is_none() && change.query_row(any, [], |row| row.get(0))? {
        // It is an error when only the index has the row, and the refusal says that already. But an I/O error has to end the
        // connection, and the store counts one only when it becomes a `StoreError`.
        Some(later.map_err(StoreError::from).unwrap_or((1, None)))
    } else {
        later.optional()?
    };
    match later {
        None => Ok(()),
        Some((revision, part)) => Err(NotPublished::NamedLater {
            revision: u64::try_from(revision).unwrap_or(0),
            part,
        }),
    }
}

/// Stores what the revision with this number changed.
pub(super) fn insert(
    change: &Transaction<'_>,
    number: i64,
    changed: &ChangedParts,
) -> rusqlite::Result<()> {
    let mut insert = change.prepare("INSERT INTO model_revision_part VALUES (?1, ?2, ?3, ?4)")?;
    for (section, part, digest) in changed.rows() {
        let digest = digest.map(|digest| *digest.as_bytes());
        insert.execute((number, section.name(), part.to_string(), digest))?;
    }
    Ok(())
}

/// The section, the part and the digest in the first three columns of `row`. `None` when one of the two is none.
fn change_in(row: &Row<'_>) -> rusqlite::Result<Option<(Section, PartName, Option<Digest>)>> {
    let section = row.get_ref(0)?.as_str().ok();
    let section = Section::ALL
        .into_iter()
        .find(|it| Some(it.name()) == section);
    let part = part_in(row.get_ref(1)?);
    let digest: Option<[u8; 32]> = row.get(2)?;
    let named = section.zip(part);
    Ok(named.map(|(section, part)| (section, part, digest.map(Digest::from_bytes))))
}

fn part_in(value: ValueRef<'_>) -> Option<PartName> {
    value.as_str().ok()?.parse().ok()
}

/// The texts of the parts, for the revision that is being stored.
pub(super) struct Texts<'t> {
    is_there: Statement<'t>,
    is_same: Statement<'t>,
    insert: Statement<'t>,
}

impl<'t> Texts<'t> {
    pub(super) fn of(change: &'t Transaction<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            is_there: change
                .prepare("SELECT EXISTS (SELECT 1 FROM model_section_part WHERE digest = ?)")?,
            // One of another length is not read.
            is_same: change.prepare(
                "\
SELECT CASE WHEN octet_length(document) = octet_length(?2) THEN document = ?2 ELSE FALSE END
FROM model_section_part WHERE digest = ?1",
            )?,
            insert: change
                .prepare("INSERT INTO model_section_part (digest, document) VALUES (?1, ?2)")?,
        })
    }

    /// Whether there is a part with this digest. What it says is not read.
    pub(super) fn has(&mut self, digest: Digest) -> rusqlite::Result<bool> {
        self.is_there
            .query_row([digest.as_bytes()], |row| row.get(0))
    }

    /// Stores `part`, unless it is there already. `false` when something else is there under its digest.
    pub(super) fn keep(&mut self, part: &SectionPart) -> rusqlite::Result<bool> {
        let digest = part.digest();
        let row = (digest.as_bytes(), part.text());
        let is_same = self.is_same.query_row(row, |row| row.get(0)).optional()?;
        if is_same.is_none() {
            self.insert.execute(row)?;
        }
        Ok(is_same.unwrap_or(true))
    }
}

#[cfg(test)]
mod tests;
