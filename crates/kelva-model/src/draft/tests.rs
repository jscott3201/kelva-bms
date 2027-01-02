//! That a draft keeps what somebody put into it, whatever happens, and takes nothing that it should not.

pub(crate) mod all_of_one;
mod altered;
mod author;
mod bounds;
mod changes;
mod digest;
pub(crate) mod filling;
mod lock_time;
mod moving;
mod refusals;
mod steps;
mod storage;

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, Clock, SimulatedClock};
use kelva_base::id::{Id, Kind, kind};
use kelva_base::journal::{self, Mark, Name, Stamps, Who};
use kelva_base::store::{ChangeError, Shape, Store, StoreError, Writer};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Value, json};

use super::*;
use crate::document::{SectionDocument, tests::of_text};
use crate::revision::section_parts::PartName;
use crate::revision::tests::{Folder, by_hand, publish_on};
use crate::section::Section;
use crate::tests::declared;

/// The name of the person in these tests, which nothing but the column for it may show.
const PERSON: &str = "Ada Example";

/// A node with a site revision, in which `pt_1` is a fan and `pt_2` a pump.
pub(crate) struct Site {
    pub(crate) folder: Folder,
    pub(crate) writer: Writer,
    pub(crate) clock: SimulatedClock,
    pub(crate) stamps: Stamps,
}

fn tables() -> [Shape; 7] {
    let [parts, changed_parts, revisions] = revision::SHAPES;
    let [drafts, changes] = SHAPES;
    let (entries, subjects) = (journal::SHAPE, journal::SUBJECT_SHAPE);
    [
        parts,
        changed_parts,
        revisions,
        drafts,
        changes,
        entries,
        subjects,
    ]
}

fn writer(folder: &Folder) -> Writer {
    let store = Store::open(&folder.file()).unwrap();
    store.writer(&tables()).unwrap()
}

/// The id number `number` of its kind.
pub(crate) fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

/// The same as text.
pub(crate) fn text_id<K: Kind>(number: u8) -> String {
    id::<K>(number).to_string()
}

/// The `drivers` section with a point of this name for each key.
fn points(names: &[(&str, &str)]) -> SectionDocument {
    let rows = names.iter();
    let rows = rows.map(|(key, name)| ((*key).to_owned(), Value::Object(named(name))));
    let document = json!({ "point": Value::Object(rows.collect()) });
    SectionDocument::of(declared::RECORDS, Section::Drivers, &document).unwrap()
}

/// A row that has only a name.
fn named(name: &str) -> Fields {
    fields(json!({ "name": name }))
}

pub(crate) fn fields(row: Value) -> Fields {
    let Value::Object(fields) = row else {
        panic!("{row} is no row");
    };
    fields
}

/// That this point is to be so.
fn point<'a>(key: &'a str, after: Option<&'a Fields>) -> RowChange<'a> {
    RowChange {
        record: "point",
        key,
        after,
        reason: None,
    }
}

impl Site {
    fn new() -> Self {
        let mut site = Self::empty();
        let head = points(&[("pt_1", "Fan"), ("pt_2", "Pump")]);
        publish_on(&mut site.writer, None, &[head]).unwrap();
        site
    }

    /// A site without a revision.
    pub(crate) fn empty() -> Self {
        Self::at(Folder::new())
    }

    /// The one in this folder, as a node finds it that starts there.
    fn at(folder: Folder) -> Self {
        let writer = writer(&folder);
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(1_766_400_000));
        let boot = BootId::new("boot-1").unwrap();
        let stamps = Stamps::new(
            clock.clock(),
            SimulatedTrust::untrusted().trust(),
            boot,
            Some(7),
        )
        .unwrap();
        Self {
            folder,
            writer,
            clock,
            stamps,
        }
    }

    /// A person, now.
    pub(crate) fn by(&self) -> By {
        let name = Name::new(PERSON).unwrap();
        By {
            actor: Actor {
                who: Who::Person { id: id(9), name },
                session: Some(Mark::new("session-4").unwrap()),
                origin: None,
            },
            stamp: self.stamps.now(),
            operation: Some("draft.change"),
        }
    }

    /// The same site, as a node finds it that starts again.
    pub(crate) fn after_a_restart(self) -> Self {
        let Self {
            folder,
            writer: open,
            clock,
            stamps,
        } = self;
        drop(open);
        let writer = writer(&folder);
        Self {
            folder,
            writer,
            clock,
            stamps,
        }
    }

    /// The same site with a file of its own, as it is now.
    pub(crate) fn copy(&self) -> Self {
        self.on(self.folder.as_after_a_kill(self.folder.length_of_log()))
    }

    /// The same site, as it is in another folder.
    pub(crate) fn on(&self, folder: Folder) -> Self {
        Self {
            writer: writer(&folder),
            folder,
            clock: self.clock.clone(),
            stamps: self.stamps.clone(),
        }
    }

    /// Stores a step in a change of its own.
    pub(crate) fn store(&mut self, step: &Prepared) -> Result<DraftRef, ChangeError<DraftRefused>> {
        self.writer.change(|change| step.store(change))
    }

    /// Opens the draft number `number`.
    pub(crate) fn open(&mut self, number: u8) -> DraftRef {
        let step = open(id(number), "Rename the fans", &self.by()).unwrap();
        self.store(&step).unwrap()
    }

    /// Prepares changes of the records for the tests, as somebody does who has read the present head.
    fn prepared(
        &mut self,
        draft: DraftRef,
        changes: &[RowChange<'_>],
    ) -> Result<Prepared, DraftRefused> {
        let head = self.writer.read(revision::head_record);
        // One that is altered was read before that.
        let seen = head.map_or(Some(1), |head| head.map(|head| head.digests.revision()));
        self.prepared_on(draft, seen, changes)
    }

    /// The same, as somebody who has read the site revision `seen`.
    fn prepared_on(
        &mut self,
        draft: DraftRef,
        seen: Option<u64>,
        changes: &[RowChange<'_>],
    ) -> Result<Prepared, DraftRefused> {
        let (by, source) = (self.by(), Source::Workspace);
        let writer = &mut self.writer;
        let declared = declared::RECORDS;
        writer.read(|moment| add_of(declared, moment, draft, seen, changes, source, &by))
    }

    /// Publishes these points, as somebody else does.
    fn publish(&mut self, names: &[(&str, &str)]) -> Digests {
        let head = self.writer.read(revision::head_record).unwrap();
        let base = head.map(|head| head.digests.revision());
        publish_on(&mut self.writer, base, &[points(names)]).unwrap()
    }

    /// Adds changes that a draft can take.
    fn add(&mut self, draft: DraftRef, changes: &[RowChange<'_>]) -> DraftRef {
        let step = self.prepared(draft, changes).unwrap();
        self.store(&step).unwrap()
    }

    /// Prepares to take a change back.
    pub(crate) fn taking_back(
        &mut self,
        draft: DraftRef,
        ordinal: u64,
    ) -> Result<Prepared, DraftRefused> {
        let by = self.by();
        let writer = &mut self.writer;
        writer.read(|moment| take_back(moment, draft, ordinal, &by))
    }

    pub(crate) fn take_back(&mut self, draft: DraftRef, ordinal: u64) -> DraftRef {
        let step = self.taking_back(draft, ordinal).unwrap();
        self.store(&step).unwrap()
    }

    pub(crate) fn discard(&mut self, draft: DraftRef) -> DraftRef {
        let step = discard(draft, &self.by()).unwrap();
        self.store(&step).unwrap()
    }

    pub(crate) fn read(&mut self, id: DraftId) -> Result<Draft, DraftRefused> {
        self.writer.read(|moment| read(moment, id))
    }

    /// The changes of a draft after the one with this number.
    fn page(&mut self, id: DraftId, after: u64) -> Result<Vec<DraftChange>, DraftRefused> {
        let writer = &mut self.writer;
        let page = writer.read(|moment| changes_of(declared::RECORDS, moment, id, after));
        page.map(|page| page.changes)
    }

    /// The first page of a draft, with records of all kinds in it.
    pub(crate) fn first_page(&mut self, id: DraftId) -> Page {
        let declared = crate::plan::tests::ALL;
        let page = |moment: &Transaction<'_>| changes_of(declared, moment, id, 0);
        self.writer.read(page).unwrap()
    }

    /// Every change of a draft, page by page.
    fn changes(&mut self, id: DraftId) -> Vec<DraftChange> {
        let mut all: Vec<DraftChange> = Vec::new();
        loop {
            let last = all.last().map_or(0, |change| change.ordinal);
            let page = self.page(id, last).unwrap();
            if page.is_empty() {
                return all;
            }
            // Or it would never end.
            assert!(page[0].ordinal > last);
            all.extend(page);
        }
    }

    /// The kind, the subject and the body of every entry of the journal.
    pub(crate) fn entries(&self) -> Vec<(String, String, Value)> {
        let reader = Connection::open(self.folder.file()).unwrap();
        let sql = "SELECT kind, subject, body FROM base_journal ORDER BY sequence";
        let mut query = reader.prepare(sql).unwrap();
        let rows = query.query_map([], |row| {
            let body: String = row.get("body")?;
            let body = serde_json::from_str(&body).unwrap();
            Ok((row.get("kind")?, row.get("subject")?, body))
        });
        rows.unwrap().map(Result::unwrap).collect()
    }

    /// Everything that the drafts and the journal have, as text.
    pub(crate) fn everything(&self) -> Vec<String> {
        let reader = Connection::open(self.folder.file()).unwrap();
        let of = |table: &str| {
            let sql = format!("SELECT * FROM {table}");
            let mut query = reader.prepare(&sql).unwrap();
            let count = query.column_count();
            let rows = query.query_map([], |row| {
                let columns = (0..count).map(|at| match row.get_ref(at).unwrap() {
                    // Somebody can have written bytes that are none.
                    ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
                    other => format!("{other:?}"),
                });
                let columns: Vec<_> = columns.collect();
                Ok(format!("{table}: {columns:?}"))
            });
            rows.unwrap().map(Result::unwrap).collect::<Vec<_>>()
        };
        let tables = [
            "model_revision",
            "model_draft",
            "model_draft_change",
            "base_journal",
            "base_journal_subject",
        ];
        tables.into_iter().flat_map(of).collect()
    }
}

/// Publishes the next revision, in which `pt_1` is a blower.
fn publish_next(change: &Transaction<'_>) -> Digests {
    let base = revision::Base::read(change).unwrap();
    let checked_by = revision::Build {
        node_version: "0.2.0".to_owned(),
        pins: BTreeMap::new(),
    };
    let publication = revision::Publication {
        base: &base,
        at_utc_us: revision::micros(Clock::system().now().civil()),
        publisher: &Personal::new("J. Meyer".to_owned()),
        summary: "Fan renamed",
        checked_by: &checked_by,
        sections: &[points(&[("pt_1", "Blower"), ("pt_2", "Pump")])],
    };
    revision::publish(change, &publication).unwrap()
}

/// Does this to the drafts as damage does it: no check and no `NOT NULL` keeps it out, and neither index learns of it.
fn damage(does: &str) -> String {
    format!(
        "PRAGMA ignore_check_constraints = ON; PRAGMA foreign_keys = OFF; PRAGMA writable_schema = ON; \
         CREATE TEMP TABLE was AS SELECT name, sql FROM sqlite_schema; UPDATE sqlite_schema \
         SET sql = iif(type = 'index', sql || ' WHERE id IS NULL', replace(sql, ' NOT NULL', '')) \
         WHERE tbl_name = 'model_draft'; PRAGMA writable_schema = RESET; {does}; PRAGMA writable_schema = ON; \
         UPDATE sqlite_schema SET sql = was.sql FROM was WHERE was.name = sqlite_schema.name; \
         PRAGMA wal_checkpoint(TRUNCATE)"
    )
}

/// The index of the ids loses the draft number `number`. Its row stays as it is, and so do its changes.
pub(crate) fn lost(number: u8) -> String {
    let id = text_id::<kind::Draft>(number);
    let back = damage(&format!(
        "UPDATE model_draft SET id = '{id}' WHERE id = 'x'"
    ));
    format!("PRAGMA foreign_keys = OFF; UPDATE model_draft SET id = 'x' WHERE id = '{id}'; {back}")
}

/// The row of the draft number `number` has the id of the draft number `other`. The index still leads from either id to its own
/// row.
pub(crate) fn leads_to(number: u8, other: u8) -> String {
    let [id, other] = [number, other].map(text_id::<kind::Draft>);
    damage(&format!(
        "UPDATE model_draft SET id = '{other}' WHERE id = '{id}'"
    ))
}

/// Publishes the next revision as `draft`, in the same change.
fn publish_as(change: &Transaction<'_>, draft: DraftRef) -> Result<(), DraftRefused> {
    let digests = publish_next(change);
    published(change, draft, &digests)
}

/// The refusal of a step of which nothing is stored.
pub(crate) fn refused<T: Debug>(result: Result<T, ChangeError<DraftRefused>>) -> DraftRefused {
    match result {
        Err(ChangeError::NotStored(refusal)) => refusal,
        other => panic!("{other:?} is no refusal"),
    }
}

/// The refusal of a step that was not even prepared.
pub(crate) fn unprepared(result: Result<Prepared, DraftRefused>) -> DraftRefused {
    // A step has no debug form.
    match result {
        Err(refusal) => refusal,
        Ok(_) => panic!("it was prepared"),
    }
}
