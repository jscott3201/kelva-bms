//! What the parts of the node run by: the site, as one value.
//!
//! A start makes [`RunsBy`] once, before its first part, and builds every part from it. So no part can run by another site
//! than the others.
//!
//! **The node file still says what the site is,** and [`RunsBy::of_the_file`] makes it of that. Once a start publishes the
//! file (AIO-1029), the head says it, and that way goes. The other one is here already, and a start does not take it yet:
//!
//! 1. [`ToRun::of`] takes the site out of what was worked out before the start was counted.
//! 2. [`SaidByTheHead::read`] reads the head once more after the publication, and holds every row of it against that site.
//!    The node runs only when both say the same.
//! 3. [`SaidByTheHead::who_decided`] asks who has decided what feeds the rule, when the record of that is a new one. The
//!    start waits for the answer for [so long](super::LONGEST_QUESTION) and no longer.
//! 4. [`SaidByTheHead::by`] puts them into the site that the node runs by. No answer refuses the start.
//!
//! # Who has decided it
//!
//! The record of a binding names who chose the point of each input, who approved that one passes a fault, and who saved all of
//! it. A row says none of that. It is the node file that has changed the row last, and for the whole of it the newest of
//! those. While the store has a binding that says the same, that one stands, and nobody is asked. When nobody can say who it
//! was, or when it was somebody else, it is the node file of this start, which says the same as the head.
//!
//! The design is the configuration and identity note, `docs/design/configuration-identity.md` (AIO-17), "How a running node
//! takes a change".

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use kelva_base::digest::Digest;
use kelva_base::id::EquipmentId;
use kelva_base::store::{Store, open_to_read};
use kelva_base::time_zone::TimeZone;
use kelva_drivers::bacnet::{IpPort, NetworkSettings};
use kelva_model::record::{FAULT_RULE, RULE_INPUT};
use kelva_model::revision::{ChangedBy, Digests, LastChange};
use kelva_model::rows::{Difference, RowId, SiteRows};
use kelva_runtime::author::Author;
use kelva_runtime::binding::DeviceFault;
use kelva_runtime::record::SHAPES;
use kelva_runtime::record::binding::{BindingContent, BindingRevision, ChosenInput, Newest};
use kelva_runtime::rule::FaultRule;

use super::{NoHead, NobodySays, who_changed};
use crate::configuration::{
    Configuration, ConfiguredPoint, NoRow, Site, Wanted, row_of_input, rows_of,
};

/// The site that the parts of this start run by. Nothing in it changes. Its debug form has no name and no reason that a
/// person has written.
pub struct RunsBy {
    port: IpPort,
    network: NetworkSettings,
    points: Vec<ConfiguredPoint>,
    rule: Arc<FaultRule>,
    equipment: EquipmentId,
    inputs: Vec<ChosenInput>,
    saved_by: Digest,
    zone: TimeZone,
    rows: SiteRows,
}

impl RunsBy {
    /// The site of the node file.
    ///
    /// # Errors
    ///
    /// [`NoRow`] when something of the site has no row. A fault rule goes on after a stop only when the rows say that its
    /// points are bound to the same things, so without them it would start fresh each time. No file that was checked comes
    /// to this.
    pub fn of_the_file(configuration: &Configuration) -> Result<Self, NoRow> {
        let site = configuration.site();
        let zone = configuration.zone_of_the_check().clone();
        Ok(Self::of(site, rows_of(site)?, zone, configuration.file()))
    }

    /// This site, with `file` as the one that has decided what feeds the rule. The site has it as the one that has approved
    /// each pass already.
    fn of(site: &Site, rows: SiteRows, zone: TimeZone, file: Digest) -> Self {
        let inputs = site.inputs().iter().map(|binding| ChosenInput {
            binding: binding.clone(),
            chosen_by: Author::NodeFile(file),
        });
        Self {
            port: site.port(),
            network: site.network().clone(),
            points: site.points().to_vec(),
            rule: Arc::clone(site.rule()),
            equipment: site.equipment(),
            inputs: inputs.collect(),
            saved_by: file,
            zone,
            rows,
        }
    }

    /// Makes the node file that `file_of` has for the name of an input the one that has decided about it.
    fn decided_by(&mut self, file_of: impl Fn(&str) -> Digest) {
        for ChosenInput { binding, chosen_by } in &mut self.inputs {
            let file = Author::NodeFile(file_of(&binding.input));
            if let DeviceFault::Pass { approved_by, .. } = &mut binding.device_fault {
                approved_by.clone_from(&file);
            }
            *chosen_by = file;
        }
    }

    /// The UDP port of the node on the BACnet/IP network.
    #[must_use]
    pub const fn port(&self) -> IpPort {
        self.port
    }

    /// The network and its one device, with the limits of the driver.
    #[must_use]
    pub const fn network(&self) -> &NetworkSettings {
        &self.network
    }

    /// The points, each of which is collected. Nothing may go by their order: it is not that of the node file.
    #[must_use]
    pub fn points(&self) -> &[ConfiguredPoint] {
        &self.points
    }

    /// The fault rule.
    #[must_use]
    pub const fn rule(&self) -> &Arc<FaultRule> {
        &self.rule
    }

    /// The piece of equipment that the rule watches.
    #[must_use]
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }

    /// What feeds each input of the rule, and who chose that. Nothing may go by their order: the rule and the store have one of
    /// their own.
    #[must_use]
    pub fn inputs(&self) -> &[ChosenInput] {
        &self.inputs
    }

    /// The node file that saves what feeds the rule, when the store does not have it yet.
    #[must_use]
    pub const fn saved_by(&self) -> Digest {
        self.saved_by
    }

    /// The time zone of the site, with the zone data that every other zone comes from too. Whoever needs either asks here,
    /// and nobody reads the key of the node file.
    ///
    /// It is UTC when the site has none. It is never that of the operating system.
    #[must_use]
    pub const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    /// The rows that say the site. Those of the head can have others beside them, by which nothing runs.
    #[must_use]
    pub const fn rows(&self) -> &SiteRows {
        &self.rows
    }

    /// The newest binding in this store, when it says what this does. `None` as well when nobody can read it: whoever stores
    /// the binding after that says so.
    fn stored(&self, store: &Path) -> Option<BindingRevision> {
        let (program, inputs) = (self.rule.identity().key, self.inputs.iter().cloned());
        let content = BindingContent::new(program, self.equipment, inputs).ok()?;
        let newest = Newest::read(&mut open_to_read(store, &SHAPES).ok()?);
        newest.that_says(&content).cloned()
    }
}

impl fmt::Debug for RunsBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Each field stands here, so whoever adds one decides whether it can be shown.
        let Self {
            port,
            network,
            points,
            rule,
            equipment,
            inputs,
            saved_by,
            zone,
            rows,
        } = self;
        let points: Vec<_> = points.iter().map(|it| it.point.id).collect();
        let inputs = inputs
            .iter()
            .map(|it| (&it.binding.input, it.binding.point));
        f.debug_struct("RunsBy")
            .field("port", port)
            .field("network", network)
            .field("points", &points)
            .field("rule", &rule.id())
            .field("equipment", equipment)
            .field("inputs", &inputs.collect::<Vec<_>>())
            .field("saved_by", saved_by)
            .field("zone", zone.name())
            .field("rows", &rows.len())
            .finish_non_exhaustive()
    }
}

/// The site that was [worked out](super::work_out) for a node file. **Nothing may run by it** before
/// [`SaidByTheHead::read`] has seen that the head says the same.
#[derive(Debug)]
pub struct ToRun(RunsBy);

impl ToRun {
    /// Takes it out of what was worked out for this file, and gives what is to be published beside it.
    #[must_use]
    pub fn of(wanted: Wanted, file: &Configuration) -> (Self, Difference) {
        let Wanted {
            rows,
            site,
            zone,
            difference,
            ignored_zone: _,
        } = wanted;
        let to_run = Self(RunsBy::of(&site, rows, zone, file.file()));
        (to_run, difference)
    }
}

/// The site that was worked out before the publication, of which the head says all, and nothing else.
#[derive(Debug)]
pub struct SaidByTheHead {
    /// By the node file of this start, or by the binding that the store has.
    runs_by: RunsBy,
    head: Digests,
    /// Whether the store has a binding that says the same.
    is_stored: bool,
}

impl SaidByTheHead {
    /// Reads the head once more: after the publication, or once it is clear that there is nothing to publish. `path` is where
    /// the store is. It writes nothing.
    ///
    /// # Errors
    ///
    /// [`NoHead::NotRead`], and [`NoHead::NotTheSame`] when the head has any other row. Nothing may run then: neither by what
    /// this start has worked out, which nobody has published, nor by the head, which nobody has checked.
    pub fn read(store: &Store, path: &Path, to_run: ToRun) -> Result<Self, NoHead> {
        let ToRun(mut runs_by) = to_run;
        let head = super::read(store)?;
        let is_the_same = *head.rows() == runs_by.rows;
        let head = head.digests().filter(|_| is_the_same).cloned();
        let head = head.ok_or(NoHead::NotTheSame)?;
        let stored = runs_by.stored(path);
        let is_stored = stored.is_some();
        if let Some(BindingRevision {
            content, saved_by, ..
        }) = stored
        {
            // To the last bit the same as those of the head, but for who has decided it.
            runs_by.inputs = content.inputs().to_vec();
            if let Author::NodeFile(file) = saved_by {
                runs_by.saved_by = file;
            }
        }
        Ok(Self {
            runs_by,
            head,
            is_stored,
        })
    }

    /// Which site revision it is.
    #[must_use]
    pub const fn head(&self) -> &Digests {
        &self.head
    }

    /// Who has changed the rows of the rule and of its inputs last. `None` when that decides nothing, because the store has a
    /// binding that says the same.
    ///
    /// So only a start with a new binding asks at all: the first one, one after an edit of the rule or of an input, and one
    /// that cannot read the newest binding.
    ///
    /// # Errors
    ///
    /// [`NobodySays`]. The node file of this start stands for whoever it was, and the start says why.
    pub async fn who_decided(
        &self,
        store: &Store,
    ) -> Result<Option<BTreeMap<RowId, LastChange>>, NobodySays> {
        if self.is_stored {
            return Ok(None);
        }
        // The site has one rule.
        let is_of_it = |row: &&RowId| {
            [FAULT_RULE, RULE_INPUT]
                .iter()
                .any(|it| it.name() == row.record)
        };
        let rows = self.runs_by.rows.keys().filter(is_of_it);
        let decided = who_changed(store, &self.head, rows.cloned().collect());
        decided.await.map(Some)
    }

    /// The site to run by, with what [`who_decided`](Self::who_decided) has said of it.
    #[must_use]
    pub fn by(self, decided: &Result<Option<BTreeMap<RowId, LastChange>>, NobodySays>) -> RunsBy {
        let mut runs_by = self.runs_by;
        // Nobody was asked, or nobody has answered.
        let Ok(Some(decided)) = decided else {
            return runs_by;
        };
        let of_this_start = runs_by.saved_by;
        // With the number of its site revision. This start says it later than any.
        let last = |change: Option<&LastChange>| match change {
            Some(LastChange {
                site_revision: Some(number),
                by: ChangedBy::NodeFile(file),
            }) => (*number, *file),
            _ => (u64::MAX, of_this_start),
        };
        let newest = decided.values().map(|change| last(Some(change)));
        let newest = newest.max_by_key(|(number, _)| *number);
        runs_by.saved_by = newest.map_or(of_this_start, |(_, file)| file);
        let rule = Arc::clone(&runs_by.rule);
        runs_by.decided_by(|input| {
            let (_, file) = last(decided.get(&row_of_input(rule.id(), input)));
            file
        });
        runs_by
    }
}
