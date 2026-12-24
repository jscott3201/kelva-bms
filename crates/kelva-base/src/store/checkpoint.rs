//! The checkpoint: what moves the write-ahead log into the database while the store is open.
//!
//! The store runs it itself, on a thread and a connection of its own. SQLite would run one inside a commit, and drops
//! its error: nobody would learn that the disk fails there, and the log would grow in silence.
//!
//! It is passive. So it takes no [turn](super::queue) and no change waits for it, and it copies what it can without
//! waiting for a reader or a writer. Nothing interrupts it, because SQLite forgets all the work of one that was.
//!
//! A commit after which the log has [`MOST_PAGES`] pages asks for one, unless one runs. When the log still has as many
//! at the next commit after it has ended, that asks for another. So a log that never has a moment without a commit goes
//! on growing until there is one.
//!
//! When one fails nothing is lost: every change is in the log, and the next one copies the same pages again. An I/O error
//! ends its own connection and no other. [`Checkpoints`] is what the store tells of all this.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::wal::CheckpointMode;
use rusqlite::{Connection, MAIN_DB};

use super::bytes::{Bytes, Moved};
use super::files::Files;
use super::said::is_io_error;
use super::wait::{Retry, Wait, now};
use super::{BUSY_TIMEOUT, PAUSE, StoreError, another};
use crate::meter::Written;

/// How many pages the log has when it is moved into the database. SQLite takes as many for its own.
const MOST_PAGES: i32 = 1000;

/// How long a checkpoint may take before it [counts as a long one](Checkpoints::is_long).
const LONG: Duration = Duration::from_secs(60);

/// How the checkpoints of a store went since it was opened.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checkpoints {
    /// How long the last one that has ended took, whether it failed or not. `None` before the first.
    pub last: Option<Duration>,
    /// How long the longest one took that has ended.
    pub longest: Duration,
    /// For how long the one has been running that runs now.
    pub running: Option<Duration>,
    /// Why the last one failed, until one succeeds. Every change is stored all the same, and the log grows meanwhile.
    pub failed: Option<StoreError>,
}

impl Checkpoints {
    /// Whether the one that runs, or else the last one, takes or took longer than a minute. A disk that is so slow may be
    /// about to fail.
    #[must_use]
    pub fn is_long(&self) -> bool {
        self.running.or(self.last).is_some_and(|took| took > LONG)
    }
}

/// What the thread of the checkpoint shares with the writers and with whoever closes the store.
#[derive(Debug)]
pub(super) struct Checkpointer {
    state: Mutex<State>,
    changed: Condvar,
    pub(super) bytes: Bytes,
    #[cfg(test)]
    pub(super) seams: super::tests::checkpoint::Seams,
}

#[derive(Debug, Default)]
struct State {
    is_due: bool,
    is_to_end: bool,
    has_ended: bool,
    /// Since when one runs.
    since: Option<Instant>,
    last: Option<Duration>,
    longest: Duration,
    failed: Option<StoreError>,
}

impl Checkpointer {
    /// That of a store which has written `bytes` so far.
    pub(super) fn new(bytes: Bytes) -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            bytes,
            #[cfg(test)]
            seams: super::tests::checkpoint::Seams::default(),
        }
    }

    /// Counts a commit of `writer` that left `pages` in the log, and asks for a checkpoint after it. It never waits for one.
    pub(super) fn committed(&self, pages: i32, writer: Option<&Written>) {
        #[cfg(test)]
        self.seams.commit();
        self.bytes.committed(pages.unsigned_abs().into(), writer);
        if pages < MOST_PAGES {
            return;
        }
        let mut state = self.lock();
        if state.since.is_none() {
            state.is_due = true;
            self.changed.notify_all();
        }
    }

    pub(super) fn told(&self) -> Checkpoints {
        let state = self.lock();
        let since = |began| now().saturating_duration_since(began);
        Checkpoints {
            last: state.last,
            longest: state.longest,
            running: state.since.map(since),
            failed: state.failed.clone(),
        }
    }

    /// Tells the thread to end, and waits until it has, for `limit` at most. It ends after the checkpoint that runs.
    ///
    /// False when that takes longer. The thread goes on then, and it takes its connection with it when it ends.
    pub(super) fn end(&self, limit: Duration) -> bool {
        let mut state = self.lock();
        state.is_to_end = true;
        self.changed.notify_all();
        let goes_on = |state: &mut State| !state.has_ended;
        let waited = self.changed.wait_timeout_while(state, limit, goes_on);
        waited.unwrap_or_else(PoisonError::into_inner).0.has_ended
    }

    /// Runs one checkpoint after another on the database of `files`, each when it is asked for, until it is to end.
    pub(super) fn run(&self, files: &Files) {
        // It goes last, after the connection.
        let _end = End(self);
        let mut connection = None;
        let mut reopening = Retry::default();
        let mut last = None;
        while self.is_next() {
            let ended = self.once(files, &mut connection, &mut reopening, &mut last);
            let mut state = self.lock();
            let took = state
                .since
                .take()
                .map(|since| now().saturating_duration_since(since));
            state.last = took;
            state.longest = state.longest.max(took.unwrap_or_default());
            state.failed = ended.err();
        }
    }

    /// Waits until a checkpoint is due, and notes that it runs. False when there is to be none any more.
    fn is_next(&self) -> bool {
        let is_idle = |state: &mut State| !state.is_due && !state.is_to_end;
        let waited = self.changed.wait_while(self.lock(), is_idle);
        let mut state = waited.unwrap_or_else(PoisonError::into_inner);
        state.is_due = false;
        state.since = Some(now());
        !state.is_to_end
    }

    /// Runs one, on `connection` or on the next one if that has ended.
    fn once(
        &self,
        files: &Files,
        connection: &mut Option<Connection>,
        reopening: &mut Retry,
        last: &mut Option<Moved>,
    ) -> Result<(), StoreError> {
        let open = || another(files, &[], &Wait::of(BUSY_TIMEOUT)).map(|(opened, _)| opened);
        let open = connection
            .take()
            .map_or_else(|| reopening.open(now, open), Ok)?;
        let before = self.bytes.salts();
        let moved = self.move_log(&open);
        match &moved {
            Ok(pages) => self.bytes.moved(&open, before, *pages, last),
            // It has not begun.
            Err(error) if is_busy(error) => {}
            Err(_) => self.bytes.has_failed_to_move(&open, before),
        }
        if !moved.as_ref().is_err_and(is_io_error) {
            *connection = Some(open);
        }
        Ok(moved.map(drop)?)
    }

    /// Moves what it can of the log into the database. Gives how many pages the log had, and how many of them are there now.
    ///
    /// SQLite is "busy" when another connection does the same, and also when a commit changes the index of the log at
    /// this very moment. The second is over at once, so it is tried again for as long as a change waits for the lock.
    fn move_log(&self, connection: &Connection) -> rusqlite::Result<(u64, u64)> {
        #[cfg(test)]
        self.seams.checkpoint(connection)?;
        let wait = Wait::of(BUSY_TIMEOUT);
        loop {
            let moved = connection.wal_checkpoint_v2(Some(MAIN_DB), CheckpointMode::PASSIVE);
            if !moved.as_ref().is_err_and(is_busy) || wait.left().is_zero() || self.is_to_end() {
                // Both are there after one that has succeeded.
                let count = |pages: i32| pages.unsigned_abs().into();
                return moved.map(|(pages, done)| (count(pages), count(done)));
            }
            thread::sleep(PAUSE);
        }
    }

    pub(super) fn is_to_end(&self) -> bool {
        self.lock().is_to_end
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Each of its fields says something of its own, so it is whole after a panic.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn is_busy(error: &rusqlite::Error) -> bool {
    error.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
}

/// Says that the thread is over, however it came to that.
struct End<'thread>(&'thread Checkpointer);

impl Drop for End<'_> {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.has_ended = true;
        state.since = None;
        if thread::panicking() {
            let failed = "the thread of the checkpoint failed".to_owned();
            state.failed = Some(StoreError::Sqlite(failed));
        }
        self.0.changed.notify_all();
    }
}
