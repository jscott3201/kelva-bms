//! The two tables, their rows, and what holds a row against its digests.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::digest::Digest;
use kelva_base::redacted::Personal;
use kelva_base::store::Shape;
use rusqlite::{Error, OptionalExtension, Transaction, named_params};
use serde_json::Value;

use super::{
    Build, Digests, MAX_PINS, MAX_WORDS, NotPublished, Part, Publication, Revision, RevisionRecord,
    Unreadable,
};
use crate::canonical;
use crate::document::SectionDocument;
use crate::section::Section;

/// Every document that a revision has, once.
pub(super) const DOCUMENTS: Shape = Shape {
    name: "model_section_document",
    table: "\
CREATE TABLE model_section_document (
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    document TEXT NOT NULL
) STRICT",
    indexes: &[(
        "model_section_document_by_digest",
        "CREATE UNIQUE INDEX model_section_document_by_digest ON model_section_document (digest)",
    )],
};

/// The most bytes in the list of the section digests. It has about half of them.
const MAX_LIST: usize = 1024;

/// The revisions. With `AUTOINCREMENT` SQLite also keeps the highest number that the table ever had, in a table
/// of its own, and so it is noticed when somebody has deleted the last row.
pub(super) const REVISIONS: Shape = Shape {
    name: "model_revision",
    table: "\
CREATE TABLE model_revision (
    number INTEGER PRIMARY KEY AUTOINCREMENT CHECK (number > 0),
    published_utc_us INTEGER NOT NULL,
    publisher TEXT NOT NULL,
    summary TEXT NOT NULL,
    node_version TEXT NOT NULL,
    pins TEXT NOT NULL,
    sections TEXT NOT NULL,
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    record_digest BLOB NOT NULL CHECK (length(record_digest) = 32)
) STRICT",
    indexes: &[],
};

/// A row of `model_revision`. Nothing of it may be believed before [`digests`](Self::digests) has.
#[derive(Debug)]
pub(super) struct Row {
    pub(super) number: i64,
    published_utc_us: i64,
    publisher: Personal<String>,
    summary: String,
    node_version: String,
    pins: String,
    sections: String,
    digest: Digest,
    record_digest: Digest,
}

/// The row of the newest revision. `None` when there is none, and SQLite knows of none either.
pub(super) fn head(moment: &Transaction<'_>) -> Result<Option<Row>, Unreadable> {
    let number = |sql| moment.query_row(sql, [], |row| row.get::<_, Option<i64>>(0));
    let last = number("SELECT max(number) FROM model_revision")?;
    // Anybody can write a text of any length there. It is not read, and the short one is as wrong.
    let given = number(
        "\
SELECT max(iif(typeof(seq) = 'integer', seq, 'x')) FROM sqlite_sequence WHERE name = 'model_revision'",
    );
    let given = given.map_err(|error| unreadable(error, last.unwrap_or(0), Part::Last))?;
    match given {
        _ if given == last => last.map_or(Ok(None), |last| find_row(moment, last)),
        Some(gone) if given > last => Err(altered(gone, Part::Row)),
        _ => Err(altered(last.unwrap_or(0), Part::Last)),
    }
}

/// The row of the revision with this number.
pub(super) fn find(moment: &Transaction<'_>, revision: u64) -> Result<Option<Row>, Unreadable> {
    i64::try_from(revision).map_or(Ok(None), |number| find_row(moment, number))
}

/// A row with a value that is longer than the node writes it is altered, and is not even read: SQLite knows the
/// length without that.
fn find_row(moment: &Transaction<'_>, number: i64) -> Result<Option<Row>, Unreadable> {
    let fits = "\
SELECT max(octet_length(publisher), octet_length(summary), octet_length(node_version)) <= ?2
    AND octet_length(pins) <= ?3 AND octet_length(sections) <= ?4
    AND max(octet_length(digest), octet_length(record_digest)) <= 32
FROM model_revision WHERE number = ?1";
    let bounds = (number, MAX_WORDS as i64, MAX_PINS as i64, MAX_LIST as i64);
    match moment
        .query_row(fits, bounds, |row| row.get(0))
        .optional()?
    {
        None => return Ok(None),
        Some(false) => return Err(altered(number, Part::Record)),
        Some(true) => {}
    }
    let sql = "SELECT * FROM model_revision WHERE number = ?";
    let row = moment.query_row(sql, [number], |row| {
        Ok(Row {
            number: row.get("number")?,
            published_utc_us: row.get("published_utc_us")?,
            publisher: Personal::new(row.get("publisher")?),
            summary: row.get("summary")?,
            node_version: row.get("node_version")?,
            pins: row.get("pins")?,
            sections: row.get("sections")?,
            digest: Digest::from_bytes(row.get("digest")?),
            record_digest: Digest::from_bytes(row.get("record_digest")?),
        })
    });
    row.optional()
        .map_err(|error| unreadable(error, number, Part::Record))
}

/// Stores `document`, unless it is there already. `false` when something else is there under its digest.
pub(super) fn keep(change: &Transaction<'_>, document: &SectionDocument) -> rusqlite::Result<bool> {
    let digest = document.digest();
    let row = (digest.as_bytes(), document.text());
    // One of another length is not read.
    let same = "\
SELECT CASE WHEN octet_length(document) = octet_length(?2) THEN document = ?2 ELSE FALSE END
FROM model_section_document WHERE digest = ?1";
    let is_same = change.query_row(same, row, |row| row.get(0)).optional()?;
    if is_same.is_none() {
        let insert = "INSERT INTO model_section_document (digest, document) VALUES (?1, ?2)";
        change.execute(insert, row)?;
    }
    Ok(is_same.unwrap_or(true))
}

impl Row {
    /// The row of the revision after the one with the number `head`, which is 0 before the first.
    pub(super) fn next(
        head: u64,
        publication: &Publication<'_>,
        sections: &[Digest; Section::ALL.len()],
    ) -> Result<Self, NotPublished> {
        // Nobody gets to the last number by publishing, so somebody has written the head.
        let number = i64::try_from(head)
            .ok()
            .and_then(|head| head.checked_add(1));
        let part = Part::Record;
        let revision = head;
        let number = number.ok_or(Unreadable::Altered { revision, part })?;
        let sections = list(sections);
        let pins = publication.checked_by.pins.iter();
        let pins = pins.map(|(name, pin)| (name.clone(), pin.as_str().into()));
        let pins = Value::Object(pins.collect()).to_string();
        if pins.len() > MAX_PINS {
            return Err(NotPublished::TooManyPins);
        }
        let mut row = Self {
            number,
            published_utc_us: micros(publication.at.civil()),
            publisher: publication.publisher.clone(),
            summary: publication.summary.to_owned(),
            node_version: publication.checked_by.node_version.clone(),
            pins,
            digest: Digest::of(sections.as_bytes()),
            sections,
            record_digest: Digest::from_bytes([0; 32]),
        };
        row.record_digest = row.digest_of_record();
        Ok(row)
    }

    pub(super) fn insert(&self, change: &Transaction<'_>) -> rusqlite::Result<()> {
        let insert = "\
INSERT INTO model_revision VALUES (:number, :published_utc_us, :publisher, :summary, :node_version, :pins,
    :sections, :digest, :record_digest)";
        let columns = named_params! {
            ":number": self.number,
            ":published_utc_us": self.published_utc_us,
            ":publisher": self.publisher.reveal_personal(),
            ":summary": self.summary,
            ":node_version": self.node_version,
            ":pins": self.pins,
            ":sections": self.sections,
            ":digest": self.digest.as_bytes(),
            ":record_digest": self.record_digest.as_bytes(),
        };
        change.execute(insert, columns).map(drop)
    }

    /// The digest of every other column, in their order, as a JSON list.
    fn digest_of_record(&self) -> Digest {
        let mut columns = vec![Value::from(self.number), self.published_utc_us.into()];
        let digest = self.digest.to_string();
        let texts = [
            self.publisher.reveal_personal(),
            &self.summary,
            &self.node_version,
            &self.pins,
            &self.sections,
            &digest,
        ];
        columns.extend(texts.map(|text| Value::from(text.as_str())));
        Digest::of(Value::Array(columns).to_string().as_bytes())
    }

    /// The number and the digests, when the row is as it was written.
    pub(super) fn digests(&self) -> Result<Digests, Unreadable> {
        let is_whole = self.record_digest == self.digest_of_record()
            && self.digest == Digest::of(self.sections.as_bytes());
        let revision = u64::try_from(self.number).ok().filter(|_| is_whole);
        let digests = revision.zip(listed(&self.sections));
        let digests = digests.map(|(revision, sections)| Digests {
            revision,
            digest: self.digest,
            sections,
        });
        digests.ok_or_else(|| altered(self.number, Part::Record))
    }

    /// What the row says, when it is as it was written. It reads no document.
    pub(super) fn record(self) -> Result<RevisionRecord, Unreadable> {
        let digests = self.digests()?;
        let published_at = time_from_micros(self.published_utc_us);
        let pins = serde_json::from_str(&self.pins).ok();
        let (published_at, pins) = published_at
            .zip(pins)
            .ok_or_else(|| altered(self.number, Part::Record))?;
        Ok(RevisionRecord {
            digests,
            published_at,
            publisher: self.publisher,
            summary: self.summary,
            checked_by: Build {
                node_version: self.node_version,
                pins,
            },
        })
    }

    /// The revision with its documents, when all of it is as it was written. What one of `these` has is taken from there.
    pub(super) fn revision(
        self,
        moment: &Transaction<'_>,
        these: &[Arc<Revision>],
    ) -> Result<Revision, Unreadable> {
        let RevisionRecord {
            digests,
            published_at,
            publisher,
            summary,
            checked_by,
        } = self.record()?;
        let mut documents = Section::ALL.map(|section| Arc::new(SectionDocument::empty(section)));
        for (section, document) in Section::ALL.into_iter().zip(&mut documents) {
            let digest = digests.cite(section).section_digest;
            let mut there = these.iter().map(|it| &it.documents[section as usize]);
            *document = match there.find(|it| it.digest() == digest) {
                Some(there) => Arc::clone(there),
                None => Arc::new(self::document(moment, &digests, section)?),
            };
        }
        Ok(Revision {
            digests,
            published_at,
            publisher,
            summary,
            checked_by,
            documents,
        })
    }
}

/// What the revision with these digests says in `section`, when it is as it was written. A text that is longer
/// than any document is not the node's, and is not even read.
pub(crate) fn document(
    moment: &Transaction<'_>,
    digests: &Digests,
    section: Section,
) -> Result<SectionDocument, Unreadable> {
    let digest = digests.cite(section).section_digest;
    let sql = "\
SELECT document FROM model_section_document WHERE digest = ?1 AND octet_length(document) <= ?2";
    let row = (digest.as_bytes(), canonical::MAX_BYTES as i64);
    let found = moment.query_row(sql, row, |row| row.get(0)).optional();
    let (number, part) = (digests.revision as i64, Part::Section(section));
    let found = found.map_err(|error| unreadable(error, number, part))?;
    let found = found.map(|text| SectionDocument::with(section, text));
    let found = found.filter(|found| found.digest() == digest);
    found.ok_or_else(|| altered(number, part))
}

/// Whether the document of `section` is still there. It does not read what the document says.
pub(super) fn expect(
    change: &Transaction<'_>,
    digests: &Digests,
    section: Section,
) -> Result<(), Unreadable> {
    let digest = digests.cite(section).section_digest;
    let sql = "SELECT EXISTS (SELECT 1 FROM model_section_document WHERE digest = ?)";
    let is_there = change.query_row(sql, [digest.as_bytes()], |row| row.get(0))?;
    if is_there {
        return Ok(());
    }
    Err(altered(digests.revision as i64, Part::Section(section)))
}

/// The list of the section digests, of which the digest of the revision is made: the canonical text of an object
/// with a digest under the name of each section.
fn list(sections: &[Digest; Section::ALL.len()]) -> String {
    let mut by_name = Section::ALL;
    by_name.sort_unstable_by_key(|section| section.name());
    let digests =
        by_name.map(|section| format!("\"{}\":\"{}\"", section.name(), sections[section as usize]));
    format!("{{{}}}", digests.join(","))
}

/// The digests in such a list. `None` when it is not one of exactly the sections.
fn listed(list: &str) -> Option<[Digest; Section::ALL.len()]> {
    let list: BTreeMap<String, String> = serde_json::from_str(list).ok()?;
    let mut digests = Section::ALL.map(|section| SectionDocument::empty(section).digest());
    for section in Section::ALL {
        digests[section as usize] = list.get(section.name())?.parse().ok()?;
    }
    (list.len() == digests.len()).then_some(digests)
}

fn altered(number: i64, part: Part) -> Unreadable {
    Unreadable::Altered {
        revision: u64::try_from(number).unwrap_or(0),
        part,
    }
}

/// Why this part of the revision could not be read. A value of a kind that the node does not write there is one
/// that somebody has altered.
fn unreadable(error: Error, number: i64, part: Part) -> Unreadable {
    match error {
        Error::InvalidColumnType(..)
        | Error::FromSqlConversionFailure(..)
        | Error::IntegralValueOutOfRange(..)
        | Error::Utf8Error(..) => altered(number, part),
        _ => error.into(),
    }
}

/// The microsecond since 1970 that `time` is in. It is negative before that: a clock that somebody has set can be
/// anywhere. A time that does not fit becomes the nearest one that does.
pub(crate) fn micros(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_micros()).unwrap_or(i64::MAX),
        Err(before) => {
            let micros = before.duration().as_nanos().div_ceil(1000);
            i64::try_from(micros).map_or(i64::MIN, |micros| -micros)
        }
    }
}

/// `None` for a time that this system cannot hold.
pub(crate) fn time_from_micros(micros: i64) -> Option<SystemTime> {
    let distance = Duration::from_micros(micros.unsigned_abs());
    if micros < 0 {
        UNIX_EPOCH.checked_sub(distance)
    } else {
        UNIX_EPOCH.checked_add(distance)
    }
}
