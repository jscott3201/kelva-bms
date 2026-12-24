//! The thread that stores the states of the fault rules at an orderly stop, so that no scan thread waits for the disk.
//!
//! Each scan thread [captures](crate::instance::Instance::capture) its instances after their last frame, and puts the
//! [snapshots](crate::snapshot) into the [`Captures`] of this start. The [`StateWriter`] works out their digests and stores
//! them. Until the stop it only shows that it goes on, and sees to it that the store has its
//! [generation](ServiceWriter#its-generation).
//!
//! # The stop
//!
//! The changes of a stop come one after the other:
//!
//! 1. The snapshots, in as many changes as they need. Each change has as many whole ones as fit.
//! 2. The rows that earlier starts have left, in pieces, also when nothing was captured. No start can use them any more.
//!
//! All of them have [`STOP_LIMIT`] together. Each has one try, and the first that fails is the last. None begins that could
//! end after the limit: it may wait for a busy store as long as there is time for that, hold the lock for as long as
//! [any service](SERVICE_LIMIT), and has a second to spare in which the disk takes it.
//!
//! What is not stored then is lost, and [`Captures::lost`] says how much that is, and whether nobody knows it. Its rules
//! start fresh. A part of the set is safe, because each row is whole and names the start that wrote it. Rows that stay behind
//! harm nobody, and the next stop deletes them. The log says it when the store did not take that.
//!
//! # A writer that ends or is given up
//!
//! The captures outlive it, and the supervisor of the node starts another one. That one has a generation of its own, so the
//! store refuses whatever the one before it still tries.

mod captures;

use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use kelva_base::clock::{Clock, MonotonicTime};
use kelva_base::store::{
    ChangeError, Done, Prepared, SERVICE_LIMIT, ServiceWriter, Step, Store, StoreError,
};
use kelva_base::supervision::{Died, Heartbeat, Place, Thread};
use tracing::warn;

use crate::snapshot;

use captures::Failure;
pub use captures::{Captures, Lost};

/// The name of this service in the [store](Store::service_writer), and its one spelling in the journal.
pub const PART: &str = "state_writer";

/// How long all changes of a stop may take together.
pub const STOP_LIMIT: Duration = Duration::from_secs(8);

/// How long the disk has to take a change, after which nobody waits for it any more.
const SPARE: Duration = Duration::from_secs(1);

/// How long after the stop was asked for a change may still wait for the store.
const LATEST: Duration = STOP_LIMIT
    .saturating_sub(SERVICE_LIMIT)
    .saturating_sub(SPARE);

/// The longest wait for a word, after which the thread marks its heartbeat again.
const LONGEST_WAIT: Duration = Duration::from_secs(1);

/// What stores the [`Captures`] of a start. It has no thread yet.
#[derive(Debug)]
pub struct StateWriter {
    store: ServiceWriter,
    captures: Captures,
    clock: Clock,
}

/// What the thread is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    Begin,
    /// To store everything and end. This is when somebody asked for it.
    Stop(MonotonicTime),
}

impl StateWriter {
    /// Opens it, which takes the place of the one before it in the store. That can wait for a busy store. When the store
    /// does not give it a generation now, the thread asks again. `clock` tells how much of the stop is over.
    ///
    /// # Errors
    ///
    /// Those of [`Store::service_writer`].
    pub fn open(store: &Store, captures: &Captures, clock: &Clock) -> Result<Self, StoreError> {
        Ok(Self {
            store: store.service_writer(PART, &[snapshot::SHAPE], SERVICE_LIMIT)?,
            captures: captures.clone(),
            clock: clock.clone(),
        })
    }

    /// Starts its thread, which does nothing before it is told to [begin](Writing::begin). Nobody else marks `heartbeat`.
    ///
    /// # Errors
    ///
    /// When the operating system cannot start the thread.
    pub fn start(self, heartbeat: Heartbeat) -> io::Result<Writing> {
        let (clock, place) = (self.clock.clone(), self.store.whereabouts());
        let (tells, told) = channel();
        let work = move || self.work(&told, &heartbeat);
        Ok(Writing {
            running: Thread::spawn("kelva-state", work)?,
            tells: Some(tells),
            clock,
            place,
        })
    }

    /// Works until it is told to stop. When nobody can tell it any more, it was given up and stores nothing.
    fn work(mut self, told: &Receiver<Word>, heartbeat: &Heartbeat) {
        if told.recv() != Ok(Word::Begin) {
            return;
        }
        loop {
            heartbeat.mark();
            if self.store.has_no_generation().is_some() {
                // Each reading asks for one, after a pause. Why there is none is told at the stop, if it matters then.
                let _ = self.store.read(|_| Ok::<_, StoreError>(()));
            }
            match told.recv_timeout(LONGEST_WAIT) {
                Ok(Word::Begin) | Err(RecvTimeoutError::Timeout) => {}
                Ok(Word::Stop(asked)) => return self.finish(asked),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Does everything that the [stop](self#the-stop) needs, of which somebody `asked` for the stop then. It stores the
    /// snapshots, and then deletes what earlier starts have left. It looks for snapshots before each change: a scan thread
    /// that was given up may still capture.
    fn finish(mut self, asked: MonotonicTime) {
        // The store may be free again, and there is no later try.
        self.store.pass_over_the_pause();
        loop {
            let snapshots = self.captures.take();
            let count = snapshots.len();
            let change = if count == 0 {
                Prepared::of(Some(snapshot::delete_some(self.captures.start())), vec![])
            } else {
                let steps = { snapshots.into_iter() }.map(|it| Step::Run(it.into_statement()));
                Prepared::of(None, steps.collect())
            };
            let change = change.map_err(|error| ChangeError::NotStored(error.into()).into());
            match change.and_then(|change| self.change(&change, asked)) {
                // Only a delete can find that there is nothing to do.
                Ok(Done::AlreadyThere) => return,
                Ok(Done::Stored(_)) => self.captures.stored(count),
                Err(cause) if count == 0 => {
                    warn!(%cause, "the states of the fault rules from earlier starts were not all deleted");
                    return;
                }
                Err(why) => return self.captures.failed(why),
            }
        }
    }

    /// Tries one change, when there is time for it.
    fn change(&mut self, change: &Prepared, asked: MonotonicTime) -> Result<Done, Failure> {
        let passed = self.clock.now().monotonic();
        let passed = passed.checked_duration_since(asked).unwrap_or_default();
        let left = LATEST.saturating_sub(passed);
        if left.is_zero() {
            return Err(Failure::NoTime);
        }
        self.store.wait_at_most(left);
        Ok(self.store.change(change)?)
    }
}

/// The thread of a [`StateWriter`].
///
/// Dropping this tells the thread to end without storing anything, and does not wait for it. It may have died, or die later:
/// it is a [`Thread`].
#[derive(Debug)]
pub struct Writing {
    running: Thread,
    /// When this is gone, the thread ends.
    tells: Option<Sender<Word>>,
    clock: Clock,
    place: Place,
}

impl Writing {
    /// Lets the thread begin. It waits for nothing.
    pub fn begin(&self) {
        self.tell(Word::Begin);
    }

    /// Whether the thread has ended. Before [`stop`](Self::stop) or [`give_up`](Self::give_up) was called, that means that
    /// it died.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.running.has_ended()
    }

    /// Whether the thread is in a call to the store now. When it is silent there, the disk holds it up. This waits for
    /// nothing.
    #[must_use]
    pub fn is_at_the_store(&self) -> bool {
        self.place.is_the_store()
    }

    /// Tells the thread to end as soon as it can, and to store nothing.
    pub fn give_up(&mut self) {
        self.tells = None;
    }

    /// Has the thread do everything that the [stop](self#the-stop) needs, and waits for its end. A disk that never answers
    /// keeps it, so whoever has to go on waits for [`STOP_LIMIT`] and no longer.
    ///
    /// Call it when the scan threads have stopped. [`Captures::lost`] says afterwards what is not stored.
    ///
    /// # Errors
    ///
    /// [`StateWriterDied`] when it had died of a panic.
    pub fn stop(self) -> Result<(), StateWriterDied> {
        self.tell(Word::Stop(self.clock.now().monotonic()));
        self.running.join().map_err(|Died| StateWriterDied)
    }

    fn tell(&self, word: Word) {
        // One that is gone is seen as one that has ended.
        let _ = self.tells.iter().try_for_each(|tells| tells.send(word));
    }
}

/// The state writer died of a panic. What it had not stored is lost, unless another one takes its place before the stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateWriterDied;

impl std::fmt::Display for StateWriterDied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the state writer died of a panic")
    }
}

impl std::error::Error for StateWriterDied {}

#[cfg(test)]
mod tests;
