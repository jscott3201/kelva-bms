//! A node store with site revisions in it, as a start finds one. The tests of the configuration use it too.

#![allow(dead_code, reason = "not both of the test binaries use all of it")]

use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, Clock};
use kelva_base::digest::Digest;
use kelva_base::id::{Id, Kind};
use kelva_base::journal::{self, NodeService, Stamps, Who};
use kelva_base::store::{Store, StoreError, Writer};
use kelva_model::draft::filling::{Filled, FilledBy, Filler, Filling};
use kelva_model::draft::{self, By, Source};
use kelva_model::publish::{Planned, PublishedBy, Publisher, Request, Subsystems};
use kelva_model::revision::{self, Build, LastChange, last_changes};
use kelva_model::rows::{Difference, HeadRows, RowId};
use kelva_model::section::Section;
use rusqlite::Transaction;
use serde_json::{Value, json};

pub struct SiteStore {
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
        let [documents, revisions] = revision::SHAPES;
        let [drafts, changes] = draft::SHAPES;
        let (entries, subjects) = (journal::SHAPE, journal::SUBJECT_SHAPE);
        let shapes = [documents, revisions, drafts, changes, entries, subjects];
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
            writer,
            publisher,
            stamps,
            drafts: 0,
        }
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
        let text_of = |section| {
            let mut these = sections.iter().filter(|(it, _)| *it == section);
            let text = these.next().map(|(_, records)| records.to_string());
            assert!(these.next().is_none(), "{section:?} is there once");
            text.unwrap_or_else(|| "{}".to_owned())
        };
        let texts = Section::ALL.map(text_of);
        let digests = texts.each_ref().map(|it| Digest::of(it.as_bytes()));
        let list = Section::ALL.map(Section::name).into_iter();
        let list: BTreeMap<_, _> = list.zip(digests.map(|it| it.to_string())).collect();
        let list = serde_json::to_string(&list).unwrap();
        let digest = Digest::of(list.as_bytes());
        let put = self.writer.change(|change| {
            for (text, digest) in texts.iter().zip(&digests) {
                let sql = "INSERT OR IGNORE INTO model_section_document VALUES (?1, ?2)";
                change.execute(sql, (digest.as_bytes(), text))?;
            }
            let next = "SELECT coalesce(max(number), 0) + 1 FROM model_revision";
            let number: i64 = change.query_row(next, [], |row| row.get(0))?;
            let record = json!([number, 0, "A", "B", "0", "{}", list, digest.to_string()]);
            let record = Digest::of(record.to_string().as_bytes());
            let sql = "INSERT INTO model_revision VALUES (?1, 0, 'A', 'B', '0', '{}', ?2, ?3, ?4)";
            let row = (number, &list, digest.as_bytes(), record.as_bytes());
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
