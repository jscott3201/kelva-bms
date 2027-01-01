//! The stream of revisions, over files on the disk.

mod altered;
pub(crate) mod hand;
mod last_change;
mod lock_time;
mod publishing;
mod records;
mod storage;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use kelva_base::clock::Clock;
use kelva_base::store::{ChangeError, Store, Writer};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Value, json};

use self::hand::Hand;
use super::*;
use crate::document::tests::{of_text, texts};
use crate::tests::declared;

/// An empty folder that is gone when the test ends.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub(crate) fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-model-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    /// The one that another process has made, and that is gone when this one is done with it.
    pub(crate) fn of_another_process(path: PathBuf) -> Self {
        Self(path)
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    fn log(&self) -> PathBuf {
        self.0.join("node.db-wal")
    }

    /// What the disk holds when the node is killed now, with only the first bytes of the log.
    pub(crate) fn as_after_a_kill(&self, log: u64) -> Self {
        let left = Self::new();
        fs::copy(self.file(), left.file()).unwrap();
        fs::copy(self.log(), left.log()).unwrap();
        let file = fs::File::options().write(true).open(left.log()).unwrap();
        file.set_len(log).unwrap();
        left
    }

    pub(crate) fn length_of_log(&self) -> u64 {
        fs::metadata(self.log()).unwrap().len()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn writer(folder: &Folder) -> Writer {
    Store::open(&folder.file())
        .unwrap()
        .writer(&SHAPES)
        .unwrap()
}

/// Somebody with another program for the same file.
pub(crate) fn by_hand(folder: &Folder, does: &str) {
    let other = Connection::open(folder.file()).unwrap();
    other.execute_batch(does).unwrap();
}

/// Every row of the tables, and a text as its bytes, because somebody can have written some that are none.
pub(crate) fn everything(folder: &Folder) -> Vec<(&'static str, Vec<rusqlite::types::Value>)> {
    let other = Connection::open(folder.file()).unwrap();
    let mut all = Vec::new();
    for table in SHAPES.map(|shape| shape.name) {
        let sql = format!("SELECT rowid, * FROM {table} ORDER BY rowid");
        let mut rows = other.prepare(&sql).unwrap();
        let columns = rows.column_count();
        let rows = rows.query_map([], |row| {
            let columns = (0..columns).map(|it| match row.get_ref(it)? {
                ValueRef::Text(text) => Ok(text.to_vec().into()),
                _ => row.get(it),
            });
            columns.collect()
        });
        all.extend(rows.unwrap().map(|row| (table, row.unwrap())));
    }
    all
}

pub(crate) fn build() -> Build {
    let pins = [("engine", "2fc24871"), ("library", "37b6f1f4")];
    let pins = pins.map(|(name, pin)| (name.to_owned(), pin.to_owned()));
    Build {
        node_version: "0.2.0".to_owned(),
        pins: pins.into(),
    }
}

/// The content of a section, with one of the records for the tests or of the node.
fn content(section: Section, document: &Value) -> SectionDocument {
    let records = if document.get("point").is_some() {
        declared::RECORDS
    } else {
        crate::record::RECORDS
    };
    SectionDocument::of(records, section, document).unwrap()
}

/// The `drivers` section with one point of this name.
fn point(name: &str) -> SectionDocument {
    let document = json!({ "point": { "pt_1": { "name": name } } });
    content(Section::Drivers, &document)
}

/// The name of one of the 1,024 parts for records with an id, in their order.
fn two_letters(at: usize) -> String {
    let letter = |at: usize| char::from(b"0123456789abcdefghjkmnpqrstvwxyz"[at]);
    String::from_iter([at / 32, at % 32].map(letter))
}

/// The `access` section with one grant of this right.
fn grant(right: &str) -> SectionDocument {
    let document = json!({ "grant": { "gt_1": { "right": right } } });
    content(Section::Access, &document)
}

/// The present head as somebody read it, or as somebody who believes that it has another number.
fn base_of(writer: &mut Writer, number: Option<u64>) -> Result<Base, ChangeError<NotPublished>> {
    let base = writer.read(Base::read);
    let mut base = base.map_err(|error| ChangeError::NotStored(error.into()))?;
    if base.number() != number {
        let another = Digest::of(b"another head");
        base.digests = number.map(|revision| Digests {
            revision,
            digest: another,
            sections: [another; Section::ALL.len()],
            changed_parts: another,
        });
    }
    Ok(base)
}

/// Publishes `sections` on `base`, in a change of its own.
pub(crate) fn publish_on(
    writer: &mut Writer,
    base: Option<u64>,
    sections: &[SectionDocument],
) -> Result<Digests, ChangeError<NotPublished>> {
    let now = micros(Clock::system().now().civil());
    publish_at(now, writer, base, sections)
}

/// Like [`publish_on`], at this time. So two stores with the same publications are the same to the byte.
pub(crate) fn publish_at(
    at_utc_us: i64,
    writer: &mut Writer,
    base: Option<u64>,
    sections: &[SectionDocument],
) -> Result<Digests, ChangeError<NotPublished>> {
    let (checked_by, base) = (build(), base_of(writer, base)?);
    let publication = Publication {
        base: &base,
        at_utc_us,
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "Supply fan renamed",
        checked_by: &checked_by,
        sections,
    };
    writer.change(|change| publish(change, &publication))
}

/// The refusal of a change of which nothing is stored.
fn refused(refusal: NotPublished) -> Result<Digests, ChangeError<NotPublished>> {
    Err(ChangeError::NotStored(refusal))
}

impl Base {
    /// The head, whatever it takes in memory.
    pub(crate) fn read(moment: &Transaction<'_>) -> Result<Self, Unreadable> {
        Self::read_within(moment, usize::MAX, |by| panic!("{by} bytes too many"))
    }
}

fn head_of(writer: &mut Writer) -> Result<Option<Revision>, Unreadable> {
    writer.read(head)
}

fn read_of(writer: &mut Writer, revision: u64) -> Result<Revision, Unreadable> {
    writer.read(|moment| read(moment, revision))
}

/// A site with three revisions: a point, then a grant, then another name for the point.
fn site() -> (Folder, Writer) {
    let folder = Folder::new();
    let mut writer = writer(&folder);
    publish_on(&mut writer, None, &[point("Fan")]).unwrap();
    publish_on(&mut writer, Some(1), &[grant("read")]).unwrap();
    publish_on(&mut writer, Some(2), &[point("Supply fan")]).unwrap();
    (folder, writer)
}
