//! The connection of one crate, and what it may believe of a change.

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, DEFAULT_NAME, Transaction, TransactionBehavior, TransactionState};

use super::{Store, StoreError};

/// The connection of one crate to the [`Store`], with which it reads and changes its own tables.
///
/// The store stays open for as long as there is one.
#[derive(Debug)]
pub struct Writer {
    connection: Connection,
    ends: Arc<Ends>,
    /// Below the connection, so that it closes after it.
    store: Store,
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

    /// Runs `closure` with a transaction that has just begun.
    ///
    /// # Errors
    ///
    /// That of the closure. When the closure says that all is well and the transaction is not the one that
    /// it was given any more, an error that says so.
    fn run<T, E: From<StoreError>>(
        &self,
        transaction: &Transaction<'_>,
        closure: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        self.rolled_back.store(false, Ordering::Relaxed);
        let done = closure(transaction)?;
        // The end of one that has written nothing is not told.
        if self.rolled_back.load(Ordering::Relaxed) || transaction.is_autocommit() {
            let ended = "the transaction ended before everything in it was done";
            return Err(StoreError::Sqlite(ended.to_owned()).into());
        }
        Ok(done)
    }

    /// The last step of a change.
    fn store(&self, transaction: Transaction<'_>) -> rusqlite::Result<()> {
        self.may_store.store(true, Ordering::Relaxed);
        let stored = transaction.commit();
        self.may_store.store(false, Ordering::Relaxed);
        stored
    }
}

impl Writer {
    /// `connection` has its settings and its tables: from here on it stores nothing but changes.
    pub(super) fn new(mut connection: Connection, store: Store) -> Result<Self, StoreError> {
        let ends = Ends::of(&mut connection)?;
        Ok(Self {
            connection,
            ends,
            store,
        })
    }

    /// Makes everything that `change` does with the transaction one change, which is stored as a whole or
    /// not at all. Nobody else writes meanwhile, so what it reads stays so until the end.
    ///
    /// `Ok` is the only answer after which the change is stored. It is on the disk then, in the file at the
    /// path, and the next start finds it. Waits up to five seconds for another connection that is writing.
    ///
    /// SQLite can end the transaction while `change` runs, as it does when the disk is full. Nothing of the
    /// change is stored then, whatever `change` does after that and also when it gives `Ok`.
    ///
    /// # Errors
    ///
    /// [`ChangeError`], which says whether the change can turn up all the same.
    pub fn change<T, E: From<StoreError>>(
        &mut self,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, ChangeError<E>> {
        let not_begun = |error: StoreError| ChangeError::NotStored(error.into());
        self.store.0.files.check().map_err(not_begun)?;
        // Not the usual kind, which begins to write with its first change: when somebody else has written
        // since its first reading, SQLite answers "busy" at once.
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| not_begun(error.into()))?;
        let changed = self.ends.run(&transaction, change);
        let changed = changed.map_err(ChangeError::NotStored)?;
        let stored = self.ends.store(transaction).map_err(StoreError::from);
        // It went into the files that the connection has open, wherever they are now.
        let is_at_the_path = stored.and_then(|()| self.store.0.files.check());
        is_at_the_path.map_err(ChangeError::NotKnown)?;
        Ok(changed)
    }

    /// Gives `read` a transaction that sees the tables as they are at one moment, with everything that was
    /// stored with this writer. It keeps nobody from writing.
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
        let moment = self.connection.transaction().map_err(StoreError::from)?;
        let found = self.ends.run(&moment, read)?;
        let state = moment.transaction_state(DEFAULT_NAME);
        if state.map_err(StoreError::from)? == TransactionState::Write {
            return Err(StoreError::ReadOnly.into());
        }
        Ok(found)
    }

    /// Whether the files of the store are still at their paths. While they are not, every
    /// [change](Self::change) is refused.
    ///
    /// It takes microseconds.
    #[must_use]
    pub fn has_its_files(&self) -> bool {
        self.store.0.files.are_there()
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

impl<E: fmt::Display> fmt::Display for ChangeError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStored(error) => write!(f, "not stored: {error}"),
            Self::NotKnown(error) => write!(f, "nobody knows whether it is stored: {error}"),
        }
    }
}

impl<E: Error> Error for ChangeError<E> {}
