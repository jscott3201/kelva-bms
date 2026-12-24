//! The writer of a service, and how a newer one takes its place.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use rusqlite::{OptionalExtension, Transaction};

#[cfg(feature = "fault-injection")]
use super::faults::At;
use super::guard::{DoingOf, Guard, Trips};
use super::prepared::{Done, Prepared};
use super::queue::Lane;
use super::wait::{Retry, Wait, now};
use super::writer::{ChangeError, Writer};
use super::{BUSY_TIMEOUT, Shape, Store, StoreError};
use crate::journal::NotAppended;
use crate::meter::{Found, Written};
use crate::supervision::Place;

/// The table of the service parts of the node that write to the store: runtime state with one row for each. The generation
/// goes up with every writer that the service gets, and never down.
pub const SHAPE: Shape = Shape {
    name: "base_writer",
    table: "\
CREATE TABLE base_writer (
    part TEXT NOT NULL,
    generation INTEGER NOT NULL CHECK (generation > 0),
    PRIMARY KEY (part)
) STRICT, WITHOUT ROWID",
    indexes: &[],
};

const RAISE: &str = "INSERT INTO base_writer (part, generation) VALUES (?, 1) \
    ON CONFLICT (part) DO UPDATE SET generation = generation + 1 RETURNING generation";

const GENERATION: &str = "SELECT generation FROM base_writer WHERE part = ?";

/// The connection of a service to the [`Store`]. A service is a part of the node that the rest can do without, whatever crate
/// it is in, so nothing that it does here may keep the core of the node from the store.
///
/// It has no way to run code of its own inside a change: it hands over a [`Prepared`] one. Otherwise it is like a
/// [`Writer`], also [when the disk fails](Writer#when-the-disk-fails).
///
/// # The guard
///
/// A change may hold the lock for as long as the writer was given when it was [opened](Store::service_writer). That counts
/// from the moment at which it has the lock. The wait for its turn and for a writer outside of the process does not count,
/// because the service can do nothing about either.
///
/// When the time is over before everything is done, the change is ended with [`StoreError::HeldTooLong`], also in the
/// middle of a statement. Nothing of it is stored, and [`trips`](Self::trips) counts it. When the next change may go on
/// depends on [whose doing it was](Self#whose-doing-it-was). The last step, in which the disk takes the change, is never
/// ended, however long it lasts.
///
/// The guard ends a statement between two of its steps, and never within one. A step can wait for the disk, and it can have
/// much to do: a `DELETE` without a condition gives back all pages of the table in one step, so does a statement that takes
/// the table away, and one call of a function reads all of a large value. So a service deletes in pieces, each a change of
/// its own with a condition that names its rows. It empties no table and takes none away, and it hands no large value to a
/// function.
///
/// # Whose doing it was
///
/// A disk that stalls within a statement takes the time of the change, and so does a machine that gives its thread no
/// processor. So [`trips`](Self::trips) has two counts. A change that was ended is the service's own doing when its thread
/// was computing for at least half of the time for which it had the lock. Every other one is the disk's, also when the
/// system does not say for how long the thread was computing.
///
/// One of its own is a fault of the service, and whoever watches the service ends it for that. The writer makes no pause.
///
/// After one of the disk's the writer leaves the store alone, because each try holds it for all of the time. For a second
/// it refuses every change with the error of that one, and asks the store for nothing. The first change after that is a
/// try. When the disk holds that one up as well, the pause is twice as long, up to a minute. A change that is stored, or
/// that was there already, ends this, and no other error changes it. A reading waits for none of it.
///
/// The store has no log. Whoever logs this compares whether the service can store, and not the error: a try after a pause
/// can fail for another reason, and the one after that can be held up again.
///
/// # Its generation
///
/// A service whose writer hangs gets another one, and the thread of the first may wake up at any time after that. So the
/// store has a number for each service, its generation. A new writer raises it before it does anything else, and every
/// change looks inside its transaction whether the store still has the one of its own writer. If not, it is refused with
/// [`StoreError::Replaced`].
///
/// Until the store has taken it, the writer refuses changes and readings with [`StoreError::NoGeneration`]. The first of
/// them that comes a second later tries again, and each pause after that is twice the one before, up to a minute.
///
/// It is raised once for each writer. A connection that is opened again after an error keeps it.
///
/// # Whether it waits for the store
///
/// A thread that hangs in a call here is held up by the disk, and one that hangs anywhere else by itself. So each call that
/// can wait for the disk says that it is [there](Self::whereabouts), and no service can leave that out.
#[derive(Debug)]
pub struct ServiceWriter {
    writer: Writer,
    guard: Arc<Guard>,
    part: &'static str,
    shapes: Vec<Shape>,
    /// Which of the writers of this service in this process it is.
    place: u64,
    /// `None` until the store has it.
    generation: Option<i64>,
    raising: Retry,
    /// Since the disk has held up a change past the guard, until one is stored.
    held_up: Retry,
    whereabouts: Place,
}

impl ServiceWriter {
    /// Opens one within `wait`, the first try to raise the generation included.
    pub(super) fn open(
        store: &Store,
        part: &'static str,
        shapes: &[Shape],
        limit: Duration,
        wait: &Wait,
    ) -> Result<Self, StoreError> {
        // Before it asks the disk for anything. One that hangs there and is given up is then behind whoever comes after it.
        let (place, written) = store.next_place(part);
        let guard = Guard::of(limit);
        let shapes = [shapes, &[SHAPE]].concat();
        let service = Some((Arc::clone(&guard), written));
        let mut writer = Writer::new(store, &shapes, Lane::Other, BUSY_TIMEOUT, service);
        #[cfg(feature = "fault-injection")]
        store.faults().strike(At::TheOpening);
        let opened = writer.open(wait);
        let mut writer = Self {
            writer,
            guard,
            part,
            shapes,
            place,
            generation: None,
            raising: Retry::default(),
            held_up: Retry::default(),
            whereabouts: Place::default(),
        };
        let tried = match opened {
            Ok(()) => writer.raised(wait),
            Err(why) => writer.raising.again(now, || Err(why)),
        };
        drop(tried);
        match writer.has_no_generation() {
            // What was stored is lost or nobody can read it, and that does not pass by itself.
            Some(why @ (StoreError::Gone | StoreError::OtherShape(_))) => Err(why.clone()),
            _ => Ok(writer),
        }
    }

    /// Why the store has not taken the [generation](Self#its-generation) of this writer yet, from the last try. `None` once
    /// it has.
    #[must_use]
    pub fn has_no_generation(&self) -> Option<&StoreError> {
        self.raising.why()
    }

    /// Makes every change from now on wait for `limit` at most, for its turn and for the lock together.
    ///
    /// For a service that would rather be refused at once than wait.
    pub fn wait_at_most(&mut self, limit: Duration) {
        self.writer.wait_at_most(limit);
    }

    /// Makes the next change ask the store in any case, for a service that ends and has no later try. Without this it is
    /// refused with the last error while a pause runs, although the store may be free again. The pause after a try at the
    /// [generation](Self#its-generation), or at a connection in the place of one that has ended, holds up a reading too, so
    /// this lets the next change or reading through, whichever comes first. The one after a change that
    /// [the disk held up](Self#whose-doing-it-was) is for changes alone: a reading neither waits for it nor uses this up.
    ///
    /// Each pause is passed over for one try. A service that calls this again and again takes the pauses away, which keep it
    /// from asking a store that has just refused.
    pub fn pass_over_the_pause(&mut self) {
        self.raising.pass_over_the_pause();
        self.held_up.pass_over_the_pause();
        self.writer.pass_over_the_pause();
    }

    /// Does everything that `change` says as one change, which is stored as a whole or not at all. It waits for its turn
    /// and for the lock like one of a [`Writer`], five seconds at most.
    ///
    /// # Errors
    ///
    /// [`ChangeError`], as for [`Writer::change`]. [`StoreError::HeldTooLong`], [`StoreError::NoGeneration`] and
    /// [`StoreError::Replaced`] are always [`ChangeError::NotStored`]. The first of them is also the answer while the writer
    /// leaves the store alone after a change that [the disk held up](Self#whose-doing-it-was).
    pub fn change(&mut self, change: &Prepared) -> Result<Done, ChangeError<NotAppended>> {
        let whereabouts = self.whereabouts.clone();
        whereabouts.at_the_store(|| self.try_once(change))
    }

    fn try_once(&mut self, change: &Prepared) -> Result<Done, ChangeError<NotAppended>> {
        let not_begun = |error: StoreError| ChangeError::NotStored(error.into());
        let wait = self.writer.wait();
        let own = self.raised(&wait).map_err(not_begun)?;
        self.held_up.may_begin(now()).map_err(not_begun)?;
        let Self {
            writer,
            guard,
            part,
            shapes,
            held_up,
            ..
        } = self;
        #[cfg(feature = "fault-injection")]
        let faults = writer.store().faults();
        let done = writer.change_within(&wait, |transaction| {
            let done = guard.during(|| {
                #[cfg(feature = "fault-injection")]
                faults.strike(At::TheWork);
                guard.look()?;
                let newest = transaction.query_row(GENERATION, [*part], |row| row.get(0));
                let newest = newest.optional();
                if newest.map_err(|error| SHAPE.why(transaction, error))? != Some(own) {
                    return Err(StoreError::Replaced.into());
                }
                change.run(transaction, shapes, &|| guard.look())
            })?;
            #[cfg(feature = "fault-injection")]
            faults.strike(At::TheCommit);
            Ok(done)
        });
        #[cfg(feature = "fault-injection")]
        if done.is_ok() {
            faults.strike(At::TheAnswer);
        }
        match &done {
            Ok(_) => held_up.has_succeeded(),
            // Only the guard gives this error, so it has ended this change and no earlier one.
            Err(ChangeError::NotStored(NotAppended::Store(why @ StoreError::HeldTooLong(_))))
                if guard.has_ended_it() == Some(DoingOf::TheDisk) =>
            {
                held_up.has_failed(now(), why);
            }
            Err(_) => {}
        }
        done
    }

    /// Gives `read` a transaction that sees the tables as they are at one moment, as [`Writer::read`] does. It takes no
    /// lock, and a statement in it that would is refused.
    ///
    /// # Errors
    ///
    /// The error of `read`, [`StoreError::ReadOnly`] for a statement that writes, and [`StoreError::NoGeneration`].
    pub fn read<T, E: From<StoreError>>(
        &mut self,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let whereabouts = self.whereabouts.clone();
        whereabouts.at_the_store(|| {
            self.raised(&self.writer.wait())?;
            self.writer.read(|moment| {
                let only_reads = |is_so: bool| moment.pragma_update(None, "query_only", is_so);
                only_reads(true).map_err(StoreError::from)?;
                let found = read(moment);
                only_reads(false).map_err(StoreError::from)?;
                found
            })
        })
    }

    /// Whether the files of the store are still at their paths, as [`Writer::has_its_files`] says it.
    #[must_use]
    pub fn has_its_files(&self) -> bool {
        self.whereabouts.at_the_store(|| {
            #[cfg(feature = "fault-injection")]
            self.writer.store().faults().strike(At::TheFiles);
            self.writer.has_its_files()
        })
    }

    /// Whether the thread that uses this writer is in one of the calls above that can wait for the disk: a change, a reading,
    /// or the look for the files. Whoever watches the service keeps this.
    #[must_use]
    pub fn whereabouts(&self) -> Place {
        self.whereabouts.clone()
    }

    /// How many changes the [guard](Self#the-guard) has ended, by [whose doing](Self#whose-doing-it-was) it was. Whoever
    /// watches the service keeps this.
    #[must_use]
    pub fn trips(&self) -> Trips {
        self.guard.trips()
    }

    /// The generation of this writer. It is raised when there is none yet, unless the last try was a short while ago.
    fn raised(&mut self, wait: &Wait) -> Result<i64, StoreError> {
        if let Some(own) = self.generation {
            return Ok(own);
        }
        let Self {
            writer,
            part,
            place,
            raising,
            ..
        } = self;
        let store = writer.store().clone();
        let raised = raising.again(now, || {
            // The guard is off: this is not the work of the service. When nobody knows whether it is stored, the next try
            // raises it once more, and nobody misses the one between.
            let raised = writer.change_within(wait, |transaction| {
                // One that was given up before it had any raises none. Whoever has taken its place asks for the lock only
                // after that, so the store has the generation of the newest writer in the end.
                if store.newest_place(part) != Some(*place) {
                    return Err(StoreError::Replaced);
                }
                let raised = transaction.query_row(RAISE, [*part], |row| row.get(0));
                raised.map_err(|error| SHAPE.why(transaction, error))
            });
            raised.map_err(ChangeError::into_error)
        });
        self.generation = raised.as_ref().ok().copied();
        raised.map_err(|why| StoreError::NoGeneration(Box::new(why)))
    }
}

/// What a store knows of a service while it is open.
#[derive(Debug)]
pub(super) struct Service {
    /// Which one its newest writer is, of those that were opened here. All of them are in this process.
    newest: u64,
    written: Written,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            newest: 0,
            written: Written::of(Found::Counted),
        }
    }
}

impl Store {
    /// The place of one more writer of `part`, after which the ones before it raise no generation any more. All of them add to
    /// the one number beside it.
    fn next_place(&self, part: &'static str) -> (u64, Written) {
        let services = self.0.services.lock();
        let mut services = services.unwrap_or_else(PoisonError::into_inner);
        let service = services.entry(part).or_default();
        service.newest += 1;
        (service.newest, service.written.clone())
    }

    /// How much the writers of the service `part` have added to the write-ahead log. It is a part of what
    /// [all](super::INTO_THE_LOG) have, and the service need not have a writer yet.
    #[must_use]
    pub fn written_by(&self, part: &'static str) -> Written {
        let services = self.0.services.lock();
        let mut services = services.unwrap_or_else(PoisonError::into_inner);
        services.entry(part).or_default().written.clone()
    }

    fn newest_place(&self, part: &str) -> Option<u64> {
        let services = self.0.services.lock();
        let services = services.unwrap_or_else(PoisonError::into_inner);
        services.get(part).map(|service| service.newest)
    }
}

#[cfg(test)]
impl ServiceWriter {
    pub(super) fn guard(&self) -> Arc<Guard> {
        Arc::clone(&self.guard)
    }

    /// How long it leaves the store alone after the last change, which the disk held up. `None` when it does not.
    pub(super) fn rests_for(&self) -> Option<Duration> {
        self.held_up.pause()
    }

    /// The writer in it, for what only a test does with the connection of a service.
    pub(super) const fn inner(&mut self) -> &mut Writer {
        &mut self.writer
    }
}
