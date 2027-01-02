//! Starts of a node on one store, as far as they read the head and publish the file. No node runs.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use kelva_base::clock::trust::SimulatedTrust;
use kelva_base::clock::{BootId, SimulatedClock};
use kelva_base::id::kind;
use kelva_base::journal::{NodeService, SHAPE, SUBJECT_SHAPE, Stamps, Who};
use kelva_base::store::{StoreError, open_to_read};
use kelva_model::revision::{Digests, LastChange};
use kelva_model::rows::RowId;
use kelva_node::configuration::{Configuration, Wanted, time_zone_row};
use kelva_node::head::{
    Cleared, NoHead, NobodySays, NodeFile, RunsBy, SaidByTheHead, TABLES, ToRun, WholeDraft, read,
    who_set_the_zone, work_out,
};
use kelva_runtime::record::binding::{BindingContent, Newest, save_if_new};
use kelva_runtime::record::program::{LibraryRule, take_in};
use kelva_runtime::record::{By, SHAPES};
use serde_json::json;

use crate::fixture::{Folder, id};
use crate::site_store::SiteStore;

pub struct Starts {
    pub store: SiteStore,
    /// It stands in the year 2020.
    pub clock: SimulatedClock,
    folder: Folder,
}

/// What was said of who has decided what feeds the rule.
type Decided = Result<Option<BTreeMap<RowId, LastChange>>, NobodySays>;

impl Starts {
    /// A site without a revision.
    pub fn new() -> Self {
        Self::on(Folder::new())
    }

    /// Those on the store that this folder has.
    pub fn on(folder: Folder) -> Self {
        let year_2020 = Duration::from_secs(50 * 31_557_600);
        let store = SiteStore::at(&folder.at("node.db"));
        // As a start does before all of this.
        let mut writer = store.store().writer(&TABLES).unwrap();
        writer.change(|_| Ok::<_, StoreError>(())).unwrap();
        Self {
            store,
            clock: SimulatedClock::starting_at(UNIX_EPOCH + year_2020),
            folder,
        }
    }

    /// One after a first start with this file.
    pub async fn after(file: &Configuration) -> Self {
        let mut starts = Self::new();
        assert!(starts.start(file).await.unwrap().is_some());
        starts
    }

    pub fn file(&self) -> PathBuf {
        self.folder.at("node.db")
    }

    /// Everything that a start does with the head, in its order. Gives the new head when it has published one.
    pub async fn start(&mut self, file: &Configuration) -> Result<Option<Digests>, NoHead> {
        let wanted = self.wanted(file).await?;
        let rows = wanted.rows.clone();
        let published = match self.clear(file)?.fill(wanted.difference)? {
            Some(draft) => Some(draft.publish()?.revision().clone()),
            None => None,
        };
        // What was worked out before is there, whether something had to be published or not.
        let head = read(self.store.store())?;
        assert_eq!(head.rows(), &rows);
        if published.is_some() {
            assert_eq!(head.digests(), published.as_ref());
        }
        Ok(published)
    }

    /// The first steps, which write nothing.
    pub async fn wanted(&self, file: &Configuration) -> Result<Wanted, NoHead> {
        let head = read(self.store.store())?;
        let zone_set = who_set_the_zone(self.store.store(), file, &head).await;
        work_out(file, head, &zone_set)
    }

    fn stamps(&self) -> Stamps {
        let trust = SimulatedTrust::untrusted().trust();
        let boot = BootId::new("boot-1").unwrap();
        Stamps::new(self.clock.clock(), trust, boot, Some(1)).unwrap()
    }

    pub fn clear(&self, file: &Configuration) -> Result<Cleared, NoHead> {
        let file = NodeFile {
            id: id::<kind::Service>(9),
            digest: file.file(),
            stamps: self.stamps(),
            clock: self.clock.clock(),
        };
        Cleared::of(self.store.store(), file)
    }

    /// The rest of a start that has worked this out, up to the site that the head says.
    pub fn reads(&self, file: &Configuration, wanted: Wanted) -> Result<SaidByTheHead, NoHead> {
        let (to_run, difference) = ToRun::of(wanted, file);
        if let Some(draft) = self.clear(file)?.fill(difference)? {
            let _ = draft.publish()?;
        }
        SaidByTheHead::read(self.store.store(), &self.file(), to_run)
    }

    pub async fn said_by_the_head(&self, file: &Configuration) -> Result<SaidByTheHead, NoHead> {
        self.reads(file, self.wanted(file).await?)
    }

    /// Everything up to the site that the node runs by, with what was said of who has decided it.
    pub async fn runs_by(&self, file: &Configuration) -> Result<(RunsBy, Decided), NoHead> {
        let said = self.said_by_the_head(file).await?;
        let decided = said.who_decided(self.store.store()).await;
        Ok((said.by(&decided), decided))
    }

    /// Stores what feeds the rule, as a start does later. Says whether that was new.
    pub fn stores_the_binding_of(&self, runs_by: &RunsBy) -> bool {
        let (rule, inputs) = (runs_by.rule(), runs_by.inputs().to_vec());
        let bundle = open_control_library::bundle(rule.id()).unwrap();
        let program = LibraryRule::of(bundle, rule.identity()).unwrap();
        let key = rule.identity().key;
        let content = BindingContent::new(key, runs_by.equipment(), inputs).unwrap();
        let shapes = [&SHAPES[..], &[SHAPE, SUBJECT_SHAPE]].concat();
        let mut writer = self.store.store().writer(&shapes).unwrap();
        let newest = Newest::read(&open_to_read(&self.file(), "node", &SHAPES).unwrap());
        let (service, stamp) = (NodeService::Node, self.stamps().now());
        let number = self.ask("SELECT count(*) || '' FROM runtime_binding");
        let fresh = id(number[0].parse().unwrap());
        let actor = Who::Service { service, id: id(8) }.into();
        let by = By { actor, stamp };
        let stored = writer.change(|change| {
            take_in(change, &program, id(1), &by)?;
            save_if_new(
                change,
                newest,
                &content,
                Some(runs_by.saved_by()),
                fresh,
                &by,
            )
        });
        stored.unwrap().is_new
    }

    /// A start with something to publish, which ends just before it does so.
    pub async fn filled(&self, file: &Configuration) -> WholeDraft {
        let difference = self.wanted(file).await.unwrap().difference;
        let filled = self.clear(file).unwrap().fill(difference);
        filled.unwrap().expect("something differs")
    }

    /// The answer of the store to a question with one text for each row.
    pub fn ask(&self, sql: &str) -> Vec<String> {
        let store = rusqlite::Connection::open(self.file()).unwrap();
        let mut query = store.prepare(sql).unwrap();
        let rows = query.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    /// Changes the file of the store by hand, beside the node.
    pub fn by_hand(&self, sql: &str) {
        let store = rusqlite::Connection::open(self.file()).unwrap();
        store.execute_batch(sql).unwrap();
        // One that has the name of something wrong would leave a test green that shows nothing.
        let is_done = !sql.starts_with("UPDATE") || store.changes() > 0;
        assert!(is_done, "no row was changed: {sql}");
    }

    /// How many revisions there are, and how many open drafts.
    pub fn count(&self) -> [String; 2] {
        let count = |table: &str| {
            self.ask(&format!("SELECT count(*) || '' FROM {table}"))
                .remove(0)
        };
        ["model_revision", "model_draft WHERE state = 'open'"].map(count)
    }

    /// Has a person publish this time zone.
    pub fn person_sets(&mut self, zone: &str) {
        let row = json!({ "value": zone });
        self.store.publish_as_a_person(&time_zone_row(), &row);
    }

    /// The time zone that the head has.
    pub fn zone(&self) -> Option<String> {
        let head = read(self.store.store()).unwrap();
        let zone = head.rows().get(&time_zone_row())?;
        Some(zone["value"].as_str().unwrap().to_owned())
    }
}
