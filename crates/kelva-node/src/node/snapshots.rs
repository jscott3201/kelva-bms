//! What the node does with the last states of its fault rules: the [state writer](kelva_runtime::state_writer) stores them
//! at an orderly stop. The next start says how many of them another version of the engine wrote, and hands each rule its own.
//! Whether the rule goes on from that is [decided there](kelva_runtime::restart).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kelva_base::clock::{BootId, Clock};
use kelva_base::id::EquipmentId;
use kelva_base::store::{Store, StoreError};
use kelva_base::supervision::{Heartbeat, Place};
use kelva_runtime::binding::BoundRule;
use kelva_runtime::snapshot::{Found, SHAPE, ThisStart, refused_by_version};
use kelva_runtime::state_writer::{Captures, Lost, StateWriter, Writing};
use tracing::{info, warn};

use super::journal::Journal;
use super::parts::in_a_thread;
use super::start::on_disk;
use super::supervisor::{End, Running, Service, Start, Supervisor};
use super::{Part, StartFailed, specs};

/// The start with this number, for the snapshots.
pub(super) fn this_start(number: u64, boot: &BootId) -> ThisStart {
    ThisStart {
        number,
        boot: boot.clone(),
        build: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Looks at what the stop before `this` start has stored, and says when another version of the engine wrote it. That is one
/// entry of the journal for all of it. The start goes on in any case, because a rule can always start fresh.
pub(super) fn tell_of_the_refused(journal: &mut Journal, this: &ThisStart) {
    let refused = journal
        .writer
        .read(|moment| refused_by_version(moment, this));
    let told = match refused {
        Ok(None) => return,
        Ok(Some(refused)) => {
            let (snapshots, engine_version) = (refused.snapshots, &refused.engine_version);
            info!(
                snapshots,
                engine_version,
                "another version of the engine stored the last states of the fault rules, so nobody can use them"
            );
            journal.write(journal.stamps().now(), false, refused)
        }
        Err(error) => Err(error.to_string()),
    };
    if let Err(cause) = told {
        warn!(
            cause,
            "the journal does not say whether the last states of the fault rules can be used"
        );
    }
}

/// Reads what the stop before `this` start has stored of `rule` on `equipment`. When the store does not give it, the rule
/// starts fresh, and the log says why.
///
/// # Errors
///
/// When the disk does not answer in the time of a step.
pub(super) async fn look_for(
    supervisor: &Supervisor,
    store: &Store,
    rule: &BoundRule,
    equipment: EquipmentId,
    this: ThisStart,
) -> Result<Found, StartFailed> {
    let (store, bound) = (store.clone(), rule.clone());
    let look = move || {
        let writer = store.writer(&[SHAPE]);
        let found = writer.and_then(|mut writer| {
            writer.read(|moment| {
                Ok::<_, StoreError>(Found::look_for(moment, &bound, equipment, &this))
            })
        });
        found.unwrap_or_else(|why| Found::unreadable(why, &this))
    };
    let found = on_disk(supervisor, Part::Scan, look).await?;
    if let Some(cause) = found.store_error() {
        warn!(
            rule = rule.id(),
            %equipment,
            %cause,
            "the last state of a fault rule cannot be read, so the rule starts fresh"
        );
    }
    Ok(found)
}

/// Says how many of the states that this start has captured are not in the store, or that nobody knows it. The next start
/// finds whatever is there. It cannot tell a state that is missing from one that never was.
pub(super) fn tell_of_the_lost(captures: &Captures) {
    let Some(lost) = captures.lost() else {
        return;
    };
    let Lost {
        rules,
        may_be_stored,
        why: cause,
    } = lost;
    if may_be_stored {
        warn!(
            rules,
            cause, "nobody knows whether the store has the last state of every fault rule"
        );
    } else {
        warn!(
            rules,
            cause, "the store does not have the last state of every fault rule"
        );
    }
}

/// Starts the state writer on these captures.
pub(super) async fn start(
    supervisor: &Supervisor,
    store: Store,
    captures: Captures,
    clock: Clock,
) -> Result<(), StartFailed> {
    let part = Part::StateWriter;
    let writers = StateWriters {
        store,
        captures,
        clock,
        is_over: Arc::default(),
    };
    let heartbeat = supervisor.watch(part, specs::STATE_WRITER);
    let first = writers.clone();
    let writer = on_disk(supervisor, part, move || first.open()).await?;
    let writing = writer.map_err(StartFailed::Store)?.start(heartbeat);
    let writing = writing.map_err(|error| StartFailed::Thread(part, error))?;
    supervisor.serves(part, writers, Box::new(writing));
    Ok(())
}

/// The state writer, which is started again on the same captures.
#[derive(Clone)]
struct StateWriters {
    store: Store,
    captures: Captures,
    clock: Clock,
    /// Whether the newest one was given up.
    is_over: Arc<AtomicBool>,
}

impl StateWriters {
    fn open(&self) -> Result<StateWriter, StoreError> {
        StateWriter::open(&self.store, &self.captures, &self.clock)
    }
}

impl Service for StateWriters {
    fn give_up(&mut self) {
        self.is_over.store(true, Ordering::Release);
    }

    fn start(&mut self, heartbeat: Heartbeat) -> Start {
        self.is_over = Arc::default();
        let next = self.clone();
        Box::new(move |place: &Place| {
            let opened = place.at_the_store(|| {
                // In the store it would take the place of the one that was started after it.
                if next.is_over.load(Ordering::Acquire) {
                    return Err("it was given up".to_owned());
                }
                next.open().map_err(|error| error.to_string())
            });
            match opened?.start(heartbeat) {
                Ok(writing) => Ok(Box::new(writing)),
                Err(error) => Err(error.to_string()),
            }
        })
    }
}

impl Running for Writing {
    fn begin(&self) {
        self.begin();
    }

    fn has_ended(&self) -> bool {
        self.has_ended()
    }

    fn is_at_the_store(&self) -> bool {
        self.is_at_the_store()
    }

    fn cancel(&mut self) {
        self.give_up();
    }

    fn stop(self: Box<Self>) -> End {
        let stop = move || (*self).stop().map_err(|died| died.to_string());
        Box::pin(in_a_thread(stop))
    }
}

#[cfg(test)]
pub mod tests;
