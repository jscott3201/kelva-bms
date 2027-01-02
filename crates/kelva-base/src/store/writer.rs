//! The connection of one crate, and what it may believe of a change.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::{
    Connection, DEFAULT_NAME, DropBehavior, Transaction, TransactionBehavior, TransactionState,
};

use super::checkpoint::Checkpointer;
#[cfg(feature = "fault-injection")]
use super::faults::At;
use super::files::Files;
use super::guard::Guard;
use super::holding::crate_of;
use super::queue::Lane;
use super::said::Said;
use super::wait::{Retry, Wait, now};
use super::{Shape, Shared, Store, StoreError, another, make_tables};
use crate::meter::Written;

/// The connection of one crate to the [`Store`], with which it reads and changes its own tables.
///
/// The store stays open for as long as there is one.
///
/// # When the disk fails
///
/// An I/O error ends the connection, wherever it comes: nobody can say what SQLite still has in memory then. This opens
/// the next one by itself, at the next change or reading, with every setting and with the tables compared again. When
/// that fails it is tried again after a second, and each pause after that is twice the one before, up to a minute.
/// Until then changes and readings are refused with [`StoreError::NotOpen`], but for
/// [the last act of a writer](Self::pass_over_the_pause). A full disk does not end the connection, because SQLite has taken
/// the change back and all is well otherwise.
///
/// A closure that panics ends the connection too.
#[derive(Debug)]
pub struct Writer {
    /// `None` after what ended it, until the next one is opened. It is also out while it is in use, so that a panic
    /// leaves none.
    open: Option<Open>,
    reopening: Retry,
    shapes: Vec<Shape>,
    /// Whether they are there, as far as this knows. The next change makes them while they are not.
    has_tables: bool,
    lane: Lane,
    limit: Duration,
    /// The guard of a service's changes. A core part has none, and SQLite asks nobody then.
    guard: Option<Arc<Guard>>,
    /// The bytes of a service's changes. Those of a core part have no number of their own.
    written: Option<Written>,
    /// Below the connection, so that it closes after it.
    store: Store,
}

/// A connection that stores nothing but changes.
#[derive(Debug)]
struct Open {
    connection: Connection,
    ends: Arc<Ends>,
}

/// How the transaction of a closure ends: not before the closure does, and stored only by [`Writer`].
///
/// SQLite ends it by itself when the disk is full or cannot be read, and tells only the statement that met
/// the error. Every later statement of the closure would be a change of its own then, and stored at once.
#[derive(Debug, Default)]
struct Ends {
    /// Whether SQLite may store anything. Only the last step of a change opens this.
    may_store: AtomicBool,
    /// Whether a transaction was rolled back since the closure began.
    rolled_back: AtomicBool,
}

impl Ends {
    /// Makes SQLite ask before everything that `connection` stores, and say what it rolls back.
    fn of(connection: &mut Connection) -> rusqlite::Result<Arc<Self>> {
        let ends = Arc::new(Self::default());
        let asked = Arc::clone(&ends);
        // True refuses, and SQLite rolls the transaction back.
        connection.commit_hook(Some(move || !asked.may_store.load(Ordering::Relaxed)))?;
        let told = Arc::clone(&ends);
        connection.rollback_hook(Some(move || {
            told.rolled_back.store(true, Ordering::Relaxed);
        }))?;
        Ok(ends)
    }

    /// Runs `closure` with a transaction that has just begun. True beside its answer when the connection is as it was
    /// before.
    ///
    /// # Errors
    ///
    /// That of the closure. When the closure says that all is well and the transaction is not the one that
    /// it was given any more, or the disk failed meanwhile, an error that says so.
    fn run<T, E: From<StoreError>>(
        &self,
        transaction: &mut Transaction<'_>,
        closure: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> (Result<T, E>, bool) {
        self.rolled_back.store(false, Ordering::Relaxed);
        let said = Said::so_far();
        let done = closure(transaction);
        // The end of one that has written nothing is not told.
        let has_ended = self.rolled_back.load(Ordering::Relaxed) || transaction.is_autocommit();
        // Which error has ended it is not told either. Unless the closure has met a full disk or the guard, it may be one
        // of the disk that it passed over.
        let is_sound =
            !said.had_io_error() && (!has_ended || said.was_full() || said.was_interrupted());
        if !is_sound {
            // Nothing more is done with this connection, and SQLite rolls back what is left when it closes.
            transaction.set_drop_behavior(DropBehavior::Ignore);
        }
        let failed = |why: &str| Err(StoreError::Sqlite(why.to_owned()).into());
        let done = match done {
            Ok(_) if has_ended => failed("the transaction ended before everything in it was done"),
            Ok(_) if !is_sound => failed("the disk failed before everything was done"),
            done => done,
        };
        (done, is_sound)
    }

    /// The last step of a change.
    fn store(&self, transaction: Transaction<'_>) -> rusqlite::Result<()> {
        self.may_store.store(true, Ordering::Relaxed);
        let stored = transaction.commit();
        self.may_store.store(false, Ordering::Relaxed);
        stored
    }
}

impl Drop for Open {
    /// Takes the hook of a rollback away before the connection closes.
    ///
    /// A connection that has ended can still have its transaction, which SQLite rolls back while it closes. `rusqlite`
    /// 0.44 has freed the hook by then, and SQLite would call it all the same (`rusqlite` issue 2043).
    fn drop(&mut self) {
        // It needs no memory, so it does not fail.
        let _ = self.connection.rollback_hook(None::<fn()>);
    }
}

impl Open {
    /// `connection` has its settings and its tables. From here on it stores nothing but changes, and each of them is
    /// counted, in `written` too, and may ask for a checkpoint. The `guard` is asked during every statement, and is on when
    /// it is told to be.
    fn new(
        mut connection: Connection,
        checkpointer: &Arc<Checkpointer>,
        guard: Option<&Arc<Guard>>,
        written: Option<Written>,
    ) -> Result<Self, StoreError> {
        let ends = Ends::of(&mut connection)?;
        if let Some(guard) = guard {
            guard.watch(&mut connection)?;
        }
        let checkpointer = Arc::clone(checkpointer);
        // It takes the place of the checkpoint that SQLite would run here. An error of it would be one of the commit.
        connection.wal_hook(Some(move |_: &mut _, pages| {
            checkpointer.committed(pages, written.as_ref());
            Ok(())
        }))?;
        Ok(Self { connection, ends })
    }

    /// Whether its last transaction is over. With one that SQLite could not roll back no other would ever begin.
    fn is_idle(&self) -> bool {
        self.connection.is_autocommit()
    }

    /// Makes one change. True beside what came of it when the connection can be used again.
    fn change<T, E: From<StoreError>>(
        &mut self,
        files: &Files,
        wait: &Wait,
        has_begun: impl FnOnce(Option<&StoreError>),
        change: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> (Result<T, ChangeError<E>>, bool) {
        let said = Said::so_far();
        // Not the usual kind, which begins to write with its first change: when somebody else has written
        // since its first reading, SQLite answers "busy" at once.
        let begun = self.connection.busy_timeout(wait.left_for_sqlite());
        let begun = begun.and_then(|()| {
            self.connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
        });
        let begun = begun.map_err(StoreError::from);
        has_begun(begun.as_ref().err());
        let mut transaction = match begun {
            Ok(transaction) => transaction,
            Err(error) => {
                return (
                    Err(ChangeError::NotStored(error.into())),
                    !said.had_io_error(),
                );
            }
        };
        let (changed, is_sound) = self.ends.run(&mut transaction, change);
        let changed = match changed {
            Ok(changed) => changed,
            Err(error) => return (Err(ChangeError::NotStored(error)), is_sound),
        };
        let stored = self.ends.store(transaction).map_err(StoreError::from);
        // It went into the files that the connection has open, wherever they are now.
        let is_at_the_path = stored.and_then(|()| files.check());
        let done = is_at_the_path.map(|()| changed);
        (done.map_err(ChangeError::NotKnown), !said.had_io_error())
    }

    /// Reads at one moment. True beside what came of it when the connection can be used again.
    fn read<T, E: From<StoreError>>(
        &mut self,
        limit: Duration,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> (Result<T, E>, bool) {
        let said = Said::so_far();
        let begun = self.connection.busy_timeout(limit);
        let begun = begun.and_then(|()| self.connection.transaction());
        let mut moment = match begun.map_err(StoreError::from) {
            Ok(moment) => moment,
            Err(error) => return (Err(error.into()), !said.had_io_error()),
        };
        let (found, is_sound) = self.ends.run(&mut moment, read);
        let found = found.and_then(|found| {
            let state = moment.transaction_state(DEFAULT_NAME);
            if state.map_err(StoreError::from)? == TransactionState::Write {
                return Err(StoreError::ReadOnly.into());
            }
            Ok(found)
        });
        (found, is_sound)
    }
}

impl Writer {
    /// One that has no connection yet.
    pub(super) fn new(
        store: &Store,
        shapes: &[Shape],
        lane: Lane,
        limit: Duration,
        service: Option<(Arc<Guard>, Written)>,
    ) -> Self {
        let (guard, written) = service.unzip();
        Self {
            open: None,
            reopening: Retry::default(),
            shapes: shapes.to_vec(),
            has_tables: false,
            lane,
            limit,
            guard,
            written,
            store: store.clone(),
        }
    }

    /// Opens its first connection. A table that is not there is no error.
    pub(super) fn open(&mut self, wait: &Wait) -> Result<(), StoreError> {
        self.open = Some(self.another(wait)?);
        Ok(())
    }

    /// Makes the tables, unless all of them are there.
    pub(super) fn make_tables(&mut self, wait: &Wait) -> Result<(), StoreError> {
        if self.has_tables {
            return Ok(());
        }
        let made = self.change_within(wait, |_| Ok(()));
        made.map_err(ChangeError::into_error)
    }

    /// The wait of a change that is asked for now.
    pub(super) fn wait(&self) -> Wait {
        Wait::of(self.limit)
    }

    pub(super) const fn store(&self) -> &Store {
        &self.store
    }

    /// Makes the next change or reading ask the disk in any case, for the last act of a writer that has no later try. Without
    /// this it is refused with the last error while a pause runs [after the disk has failed](Self#when-the-disk-fails),
    /// although the disk may work again. Without a pause this does nothing.
    ///
    /// It lets one try at the next connection through. A writer that calls this while it goes on takes the pauses away, which
    /// keep it from asking a disk that has just failed.
    pub fn pass_over_the_pause(&mut self) {
        self.reopening.pass_over_the_pause();
    }

    /// Makes every change from now on wait for `limit` at most, for its turn and for the lock together. It is never
    /// more than what the lane of this writer has.
    ///
    /// For a writer that would rather be refused at once than wait.
    pub fn wait_at_most(&mut self, limit: Duration) {
        self.limit = self.limit.min(limit);
    }

    /// Makes everything that `change` does with the transaction one change, which is stored as a whole or
    /// not at all. Nobody else writes meanwhile, so what it reads stays so until the end.
    ///
    /// `Ok` is the only answer after which the change is stored. It is on the disk then, in the file at the
    /// path, and the next start finds it.
    ///
    /// The change takes its [turn](Store#turns) among the writers of this store and then the lock of SQLite, for which
    /// it waits when another process writes. One limit holds for both together: five seconds, or
    /// [less](super::COMMAND_LIMIT) in the command lane. Do not make a change of another writer inside `change`: it
    /// would wait for this one to end.
    ///
    /// SQLite can end the transaction while `change` runs, as it does when the disk is full. Nothing of the
    /// change is stored then, whatever `change` does after that and also when it gives `Ok`.
    ///
    /// A savepoint that is taken back, a failed statement that `change` passes over and an index over a table with rows can
    /// write bytes that [nobody counts](super::INTO_THE_LOG#what-it-misses).
    ///
    /// # Errors
    ///
    /// [`ChangeError`], which says whether the change can turn up all the same. After too long a wait it is
    /// [`StoreError::Busy`], and nothing of the change was done.
    pub fn change<T, E: From<StoreError>>(
        &mut self,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, ChangeError<E>> {
        self.change_within(&self.wait(), change)
    }

    /// The same as a part of something that has waited since `wait` began.
    pub(super) fn change_within<T, E: From<StoreError>>(
        &mut self,
        wait: &Wait,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, ChangeError<E>> {
        let not_begun = |error: StoreError| ChangeError::NotStored(error.into());
        self.store.0.files.check().map_err(not_begun)?;
        // Opening one takes no lock, so it needs no turn.
        let open = self.connection(wait).map_err(not_begun)?;
        let queue = &self.store.0.queue;
        let has_waited = || queue.has_waited(self.lane, wait.passed());
        let turn = match queue.turn(self.lane, crate_of(&self.shapes), wait) {
            Ok(turn) => turn,
            Err(busy) => {
                has_waited();
                self.open = Some(open);
                return Err(not_begun(busy));
            }
        };
        // Below the turn, so that a panic closes the connection before the next one has its turn.
        let mut open = open;
        let bytes = &self.store.0.checkpointer.bytes;
        let mut attempt = bytes.attempt(self.written.as_ref());
        let (said, rows) = (Said::so_far(), open.connection.total_changes());
        let has_begun = |error: Option<&StoreError>| {
            has_waited();
            queue.holding().has_asked(error);
        };
        let shapes = (!self.has_tables).then_some(&self.shapes);
        let change = |transaction: &Transaction<'_>| {
            shapes.map_or(Ok(()), |missing| make_tables(transaction, missing))?;
            change(transaction)
        };
        let (changed, is_sound) = open.change(&self.store.0.files, wait, has_begun, change);
        let guard = self.guard.as_ref();
        let is_ended_by_the_guard = guard.is_some_and(|guard| guard.has_ended_it().is_some());
        if is_ended_by_the_guard {
            queue.holding().is_ended_by_the_guard();
        }
        // A connection that is not sound may have met an error of the disk that the closure keeps to itself.
        let has_failed = is_ended_by_the_guard || !is_sound || said.was_full();
        // A rollback does not take the count of the rows back.
        let has_changed = open.connection.total_changes() != rows;
        attempt.is_counted = changed.is_ok() || !(has_failed || has_changed);
        drop(attempt);
        let open = is_sound.then_some(open).filter(Open::is_idle);
        drop(turn);
        self.open = open;
        self.has_tables |= changed.is_ok();
        changed
    }

    /// Gives `read` a transaction that sees the tables as they are at one moment, with everything that was
    /// stored with this writer. It keeps nobody from writing, and takes no turn. Its time [counts](Store::read_times) for the
    /// crate whose tables this writer has.
    ///
    /// It also works when the files are gone, and finds what this connection still has.
    ///
    /// # Errors
    ///
    /// The error of `read`, and [`StoreError::ReadOnly`] when it wrote something. Nothing of that is kept.
    pub fn read<T, E: From<StoreError>>(
        &mut self,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        #[cfg(feature = "fault-injection")]
        self.store.faults().strike(At::TheReading);
        let open = self.connection(&self.wait())?;
        let _listed = self.store.0.reads.begins(crate_of(&self.shapes), true);
        // Below the entry in the list, so that a panic closes the connection before the entry goes.
        let mut open = open;
        let (found, is_sound) = open.read(self.limit, read);
        self.open = is_sound.then_some(open).filter(Open::is_idle);
        found
    }

    /// Whether the files of the store are still at their paths. While they are not, every
    /// [change](Self::change) is refused.
    ///
    /// It takes microseconds.
    #[must_use]
    pub fn has_its_files(&self) -> bool {
        self.store.0.files.are_there()
    }

    /// Takes the connection out, or opens the next one when it has ended.
    fn connection(&mut self, wait: &Wait) -> Result<Open, StoreError> {
        if let Some(open) = self.open.take() {
            return Ok(open);
        }
        let mut reopening = std::mem::take(&mut self.reopening);
        let open = reopening.open(now, || self.another(wait));
        self.reopening = reopening;
        open
    }

    fn another(&mut self, wait: &Wait) -> Result<Open, StoreError> {
        let Shared {
            files,
            checkpointer,
            ..
        } = &*self.store.0;
        let (connection, has_all) = another(files, &self.shapes, wait)?;
        // A table that is gone is not made again. Everything in it is lost, and that is not to pass unseen.
        if self.has_tables && !has_all {
            return Err(StoreError::NoTable);
        }
        self.has_tables = has_all;
        let written = self.written.clone();
        Open::new(connection, checkpointer, self.guard.as_ref(), written)
    }
}

/// Why a [change](Writer::change) does not count as stored, and whether it can turn up all the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeError<E> {
    /// Nothing of it is stored, and nothing of it ever turns up. This is an error of the closure, or of the
    /// store before the closure ran.
    NotStored(E),
    /// Nobody can know. The last step failed, or a file was gone after it. After a restart the change may be
    /// there as a whole, or not at all.
    ///
    /// So do nothing that only a stored change allows. To try it again is safe when the new change looks
    /// first whether the old one is there. Look only there, inside the closure of a new
    /// [change](Writer::change), and not with [`Writer::read`], which can still find it in files that nobody
    /// opens again.
    ///
    /// A full disk often shows itself only here, because SQLite writes a small change in the last step.
    NotKnown(StoreError),
}

impl ChangeError<StoreError> {
    /// Why, for somebody to whom it is the same whether the change can turn up.
    pub(super) fn into_error(self) -> StoreError {
        match self {
            Self::NotStored(error) | Self::NotKnown(error) => error,
        }
    }
}

impl<E: fmt::Display> fmt::Display for ChangeError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStored(error) => write!(f, "not stored: {error}"),
            Self::NotKnown(error) => write!(f, "nobody knows whether it is stored: {error}"),
        }
    }
}

impl<E: Error> Error for ChangeError<E> {}

#[cfg(test)]
impl Writer {
    pub(super) const fn is_guarded(&self) -> bool {
        self.guard.is_some()
    }

    /// Does this at each row that a statement of the open connection changes, in the middle of the statement.
    pub(super) fn at_each_row(&mut self, mut does: impl FnMut() + Send + 'static) {
        let open = self.open.as_mut().unwrap();
        let hook = move |_: rusqlite::hooks::Action, _: &str, _: &str, _: i64| does();
        open.connection.update_hook(Some(hook)).unwrap();
    }
}
