//! A node store with site revisions in it, as a start finds one. The tests of the configuration use it too.

#![allow(dead_code, reason = "not both of the test binaries use all of it")]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, Clock};
use kelva_base::digest::Digest;
use kelva_base::id::{DraftId, Id, Kind};
use kelva_base::journal::{self, Name, NodeService, Stamps, Who};
use kelva_base::store::{Store, StoreError, Writer};
use kelva_model::draft::filling::{Filled, FilledBy, Filler, Filling};
use kelva_model::draft::{self, By, DraftRef, RowChange, Source};
use kelva_model::publish::{Planned, PublishedBy, Publisher, Request, Subsystems};
use kelva_model::revision::section_parts::{ChangedParts, SectionParts};
use kelva_model::revision::{self, Build, Digests, LastChange, last_changes};
use kelva_model::rows::{Difference, HeadRows, RowId};
use kelva_model::section::Section;
use rusqlite::Transaction;
use serde_json::{Value, json};

pub struct SiteStore {
    store: Store,
    writer: Writer,
    publisher: Publisher,
    stamps: Stamps,
    drafts: u8,
}

fn id<K: Kind>(number: u8) -> Id<K> {
    Id::mint(UNIX_EPOCH, [number; 10]).unwrap()
}

impl SiteStore {
    /// A site without a revision, whose store is this file.
    pub fn at(file: &Path) -> Self {
        let store = Store::open(file).unwrap();
        let [parts, names, revisions] = revision::SHAPES;
        let [drafts, changes] = draft::SHAPES;
        let (entries, subjects) = (journal::SHAPE, journal::SUBJECT_SHAPE);
        let shapes = [parts, names, revisions, drafts, changes, entries, subjects];
        let writer = store.writer(&shapes).unwrap();
        let (clock, trust) = (Clock::system(), SimulatedTrust::untrusted().trust());
        let boot = BootId::new("boot-1").unwrap();
        let stamps = Stamps::new(clock.clone(), trust, boot, Some(1)).unwrap();
        let build = Build {
            node_version: "0.0.0".to_owned(),
            pins: BTreeMap::new(),
        };
        let nobody = Subsystems::NothingRuns;
        let publisher = Publisher::new(&store, nobody, clock, stamps.clone(), build).unwrap();
        Self {
            store,
            writer,
            publisher,
            stamps,
            drafts: 0,
        }
    }

    pub const fn store(&self) -> &Store {
        &self.store
    }

    /// The rows that the head has in these sections.
    pub fn head(&mut self, sections: &[Section]) -> HeadRows {
        let read = self.writer.read(|moment| HeadRows::read(moment, sections));
        read.unwrap()
    }

    /// Who has changed this row last. `None` for a site without a revision.
    pub fn last_change(&mut self, row: &RowId) -> Option<LastChange> {
        let head = self.head(&[]);
        let of = head.digests()?;
        let read = |moment: &Transaction<'_>| last_changes(moment, of, [row]);
        Some(self.writer.read(read).unwrap()[row])
    }

    /// Puts a new head into the store that has these records in its sections and nothing in the others. Nobody checks
    /// them, and every digest is right: it can be of another build, or of somebody who knows how the node makes them.
    pub fn put(&mut self, sections: &[(Section, Value)]) {
        let parts_of = |section| {
            let mut these = sections.iter().filter(|(it, _)| *it == section);
            let parts = these.next().map(|(_, it)| SectionParts::cut(it).unwrap());
            assert!(these.next().is_none(), "{section:?} is there once");
            parts.unwrap_or_default()
        };
        let sections = Section::ALL.map(|section| (section, parts_of(section)));
        let digests = sections.iter();
        let digests = digests.map(|(it, parts)| (it.name(), parts.list().digest().to_string()));
        let list = serde_json::to_string(&digests.collect::<BTreeMap<_, _>>()).unwrap();
        let digest = Digest::of(list.as_bytes());
        let put = self.writer.change(|change| {
            let head = revision::head(change).unwrap();
            let mut changed = Vec::new();
            for (section, parts) in &sections {
                let before = head.as_ref().map(|head| head.document(*section).parts());
                let mut digests: BTreeMap<_, _> = before
                    .map(SectionParts::list)
                    .into_iter()
                    .flat_map(|list| list.digests().clone())
                    .map(|(name, digest)| (name, (Some(digest), None)))
                    .collect();
                for (name, part) in parts.parts() {
                    let sql = "INSERT OR IGNORE INTO model_section_part VALUES (?1, ?2)";
                    change.execute(sql, (part.digest().as_bytes(), part.text()))?;
                    digests.entry(*name).or_default().1 = Some(part.digest());
                }
                let digests = digests
                    .into_iter()
                    .filter(|(_, (before, after))| before != after);
                changed.extend(digests.map(|(name, (_, after))| (*section, name, after)));
            }
            let next = "SELECT coalesce(max(number), 0) + 1 FROM model_revision";
            let number: i64 = change.query_row(next, [], |row| row.get(0))?;
            for (section, name, digest) in &changed {
                let sql = "INSERT INTO model_revision_part VALUES (?1, ?2, ?3, ?4)";
                let digest = digest.as_ref().map(Digest::as_bytes);
                change.execute(sql, (number, section.name(), name.to_string(), digest))?;
            }
            let changed = ChangedParts::of_rows(changed).unwrap().digest();
            let record = json!([
                number,
                0,
                "A",
                "B",
                "0",
                "{}",
                list,
                digest.to_string(),
                changed.to_string()
            ]);
            let record = Digest::of(record.to_string().as_bytes());
            let sql =
                "INSERT INTO model_revision VALUES (?1, 0, 'A', 'B', '0', '{}', ?2, ?3, ?4, ?5)";
            let row = (
                number,
                &list,
                digest.as_bytes(),
                changed.as_bytes(),
                record.as_bytes(),
            );
            change.execute(sql, row).map(drop).map_err(StoreError::from)
        });
        put.unwrap();
    }

    /// Fills a draft with the difference, as a start does, and gives its plan.
    pub fn plan(&mut self, difference: &Difference) -> Planned {
        let service = NodeService::NodeFile;
        let by = By {
            actor: Who::Service { service, id: id(1) }.into(),
            stamp: self.stamps.now(),
            operation: None,
        };
        let mark = Filling {
            by: FilledBy::NodeFile,
            changes: difference.rows().len(),
        };
        self.drafts += 1;
        let (draft, title, read_in) = (id(self.drafts), "The node file", difference.read_in());
        let filler = Filler::open(&mut self.writer, draft, title, mark, read_in, &by);
        let filled = difference
            .calls()
            .fold(Filled::Partly(filler.unwrap()), |filled, call| {
                let Filled::Partly(filler) = filled else {
                    panic!("it is whole before the last call");
                };
                let filled = filler.add(&mut self.writer, &call, Source::Node, &by);
                filled.unwrap()
            });
        assert!(matches!(filled, Filled::Whole(_)), "{filled:?}");
        self.publisher.plan(draft).unwrap()
    }

    /// Drafts this as the row, as a person who gives the draft the name of those of the node file.
    pub fn draft_of_a_person(&mut self, row: &RowId, after: &Value) -> DraftId {
        let number = self.head(&[]).digests().map(Digests::revision);
        self.drafts += 1;
        let draft = draft::open(id(self.drafts), "Node file", &self.person()).unwrap();
        let at = self.writer.change(|change| draft.store(change)).unwrap();
        self.add_as_a_person(at, number, row, after);
        at.id
    }

    /// Adds this as the row to a draft, as a person.
    pub fn add_as_a_person(
        &mut self,
        at: DraftRef,
        read_in: Option<u64>,
        row: &RowId,
        after: &Value,
    ) {
        let by = self.person();
        let change = RowChange {
            record: &row.record,
            key: &row.key,
            after: after.as_object(),
            reason: None,
        };
        let added = self.writer.read(|moment| {
            let workspace = Source::Workspace;
            draft::add(moment, at, read_in, &[change], workspace, &by)
        });
        let added = added.unwrap();
        self.writer.change(|change| added.store(change)).unwrap();
    }

    /// Publishes this as the row, as a person does.
    pub fn publish_as_a_person(&mut self, row: &RowId, after: &Value) {
        let draft = self.draft_of_a_person(row, after);
        let planned = self.publisher.plan(draft).unwrap();
        let published = self.publisher.publish(&Request {
            plan: planned.plan.token,
            by: PublishedBy::Actor(&self.person().actor),
            summary: "Theirs",
            operation: None,
        });
        published.unwrap();
    }

    fn person(&self) -> By {
        // It is called like the file, and is not the file.
        let name = Name::new("Node file").unwrap();
        By {
            actor: Who::Person { id: id(1), name }.into(),
            stamp: self.stamps.now(),
            operation: None,
        }
    }

    /// Publishes what was planned, as the node file with this digest.
    pub fn publish(&self, planned: &Planned, digest: Digest) {
        let published = self.publisher.publish(&Request {
            plan: planned.plan.token,
            by: PublishedBy::NodeFile { id: id(1), digest },
            summary: "The node file",
            operation: None,
        });
        published.unwrap();
    }
}
