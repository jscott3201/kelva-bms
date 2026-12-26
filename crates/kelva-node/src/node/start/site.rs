//! The steps of a start between the store that is open and the site that every part runs by.
//!
//! They are those of [`crate::head`], in its order, and the start counts itself between the two halves:
//!
//! 1. [`WorkedOut::of`] works out what the head is to be. It takes the node file and does not give it back, so nothing that
//!    comes later can go by the site of the file. Whatever is wrong with the site is known here, and a start that is refused
//!    leaves nothing in the store but empty tables. It releases nothing either: what the last run has left on the equipment
//!    stays there, and in the ledger, until a start gets through.
//! 2. [`WorkedOut::publish`] makes the head say that, and reads it again. Only this gives a [`RunsBy`].
//!
//! Each step at the disk has the [time of a step](LONGEST_STEP) for itself. The start looks before each of them whether it
//! is to stop, and while it waits for the answer to a question. One that ends between two steps leaves what a kill there
//! does, and the next one finishes it.

use std::path::Path;
use std::sync::Arc;

use kelva_base::digest::Digest;
use kelva_base::store::Store;
use kelva_base::time_zone::TimeZone;
use kelva_model::revision::LastChange;
use kelva_model::rows::Difference;
use tokio::select;
use tokio::sync::watch;

use super::{LONGEST_STEP, NO_LONGER, TABLES, go_on, on_disk};
use crate::configuration::{Configuration, IgnoredZone};
use crate::head::{
    self, Cleared, LONGEST_QUESTION, LONGEST_WAIT, NoHead, NobodySays, NodeFile, RunsBy,
    SaidByTheHead, ToRun, tell_altered_drafts, tell_head, tell_ignored_zone, tell_who_decided,
};
use crate::node::supervisor::Supervisor;
use crate::node::{Part, StartFailed};

/// To fill a draft takes four waits for a busy store at most.
const _: () = assert!(4 * LONGEST_WAIT.as_secs() < LONGEST_STEP.as_secs());
/// A question has no step to itself, and ends no start. It is shorter all the same: nobody waits for one for longer than for
/// the disk.
const _: () = assert!(LONGEST_QUESTION.as_secs() < LONGEST_STEP.as_secs());

/// What a start has worked out before it is counted: the site that the head is to say. **Nothing may run by it yet.**
pub(super) struct WorkedOut {
    file: Digest,
    to_run: ToRun,
    zone: TimeZone,
    difference: Difference,
    ignored_zone: Option<IgnoredZone>,
    zone_set: Result<Option<LastChange>, NobodySays>,
}

impl WorkedOut {
    /// Works out what the head in `store` is to be for this node file.
    ///
    /// Every table is looked at before anything is written, so a store with a table of another shape is left as it was. Then
    /// those that are missing are made: a service starts without its table when the store is busy, and whoever reads that
    /// table does not.
    pub(super) async fn of(
        file: Configuration,
        supervisor: &Supervisor,
        store: &Store,
        asked: &watch::Receiver<bool>,
    ) -> Result<Self, StartFailed> {
        go_on(asked)?;
        let at = store.clone();
        let tables = move || {
            at.refuse_tables(&NO_LONGER)?;
            at.check(&TABLES)?;
            at.writer(&TABLES).map(drop)
        };
        let are_there = on_disk(supervisor, Part::Store, tables).await?;
        are_there.map_err(StartFailed::Store)?;
        let at = store.clone();
        let head = step(supervisor, asked, move || head::read(&at)).await?;
        let zone_set = or_stop(
            supervisor,
            asked,
            head::who_set_the_zone(store, &file, &head),
        )
        .await?;
        // It can read the zone data of the machine.
        let work_out = move || {
            let mut wanted = head::work_out(&file, head, &zone_set)?;
            let (zone, ignored_zone) = (wanted.zone.clone(), wanted.ignored_zone.take());
            let (to_run, difference) = ToRun::of(wanted, &file);
            Ok(Self {
                file: file.file(),
                to_run,
                zone,
                difference,
                ignored_zone,
                zone_set,
            })
        };
        step(supervisor, asked, work_out).await
    }

    /// The digest of the node file.
    pub(super) const fn file(&self) -> Digest {
        self.file
    }

    /// The time zone that the site is to have. The start is counted with it.
    pub(super) const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    /// Makes the head say it, unless it does already, and gives the site that the head says. `path` is where the store is.
    ///
    /// The log has what has changed, and which site revision the node runs by.
    pub(super) async fn publish(
        self,
        file: NodeFile,
        supervisor: &Supervisor,
        store: &Store,
        path: &Arc<Path>,
        asked: &watch::Receiver<bool>,
    ) -> Result<RunsBy, StartFailed> {
        let Self {
            to_run, difference, ..
        } = self;
        let at = store.clone();
        let cleared = step(supervisor, asked, move || Cleared::of(&at, file)).await?;
        tell_altered_drafts(cleared.discarded());
        if let Some(draft) = step(supervisor, asked, move || cleared.fill(difference)).await? {
            step(supervisor, asked, move || draft.publish())
                .await?
                .tell();
        }
        let (at, path) = (store.clone(), Arc::clone(path));
        let said = step(supervisor, asked, move || {
            SaidByTheHead::read(&at, &path, to_run)
        })
        .await?;
        tell_head(&said);
        if let Some(ignored) = &self.ignored_zone {
            tell_ignored_zone(ignored, &self.zone_set);
        }
        let decided = or_stop(supervisor, asked, said.who_decided(store)).await?;
        tell_who_decided(&decided);
        Ok(said.by(&decided))
    }
}

/// One step at the disk, unless the node is to stop.
async fn step<T: Send + 'static>(
    supervisor: &Supervisor,
    asked: &watch::Receiver<bool>,
    work: impl FnOnce() -> Result<T, NoHead> + Send + 'static,
) -> Result<T, StartFailed> {
    go_on(asked)?;
    let done = on_disk(supervisor, Part::Store, work).await?;
    done.map_err(|why| StartFailed::Head(Box::new(why)))
}

/// Waits for the answer to a question, unless the node is to stop. Nobody needs the answer then, and it can take long. The
/// service manager is asked for the [limit of a question](LONGEST_QUESTION) before anybody begins to answer it.
pub(in crate::node) async fn or_stop<T>(
    supervisor: &Supervisor,
    asked: &watch::Receiver<bool>,
    answer: impl Future<Output = T>,
) -> Result<T, StartFailed> {
    supervisor.begins_a_step(LONGEST_QUESTION);
    let mut asked = asked.clone();
    select! {
        biased;
        // Without its sender nobody could ask for it any more.
        _ = asked.wait_for(|asked| *asked) => Err(StartFailed::Asked),
        answer = answer => Ok(answer),
    }
}
