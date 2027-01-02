//! The node store: the one SQLite file that the crates of the node share, and how each uses it.
//!
//! Whoever starts the node opens the [`Store`] once and hands it to each crate. A crate asks it for a
//! [`Writer`] with the tables of its own, and knows no others. What they have in common is here: the
//! settings that keep what was stored, how a table of another shape is refused, and what a change may be
//! believed.
//!
//! # What was stored
//!
//! A change that [counts as stored](Writer::change) is in the file at the path, also when the node is
//! killed right after it. SQLite has written it to the disk, and not only to the operating system, before
//! it answers. On macOS it uses a plain `fsync` for that, with which a disk may still keep the change in a
//! memory of its own for a moment: the node of a site runs on Linux.
//!
//! A connection goes on writing when its files were deleted or replaced, and SQLite says that all is well.
//! So the store watches the database, the write-ahead log and its index, before every change and after it.
//! It notices another file at a path, and not one that somebody writes over. When the database was emptied, the connections
//! that are open go on, and the last of them writes back what the log has. No other one is opened: SQLite deletes a log
//! beside an empty database as soon as it reads that.
//!
//! The log is moved into the database from time to time, on a [thread of its own](Checkpoints), and when the last
//! connection closes. Only the store itself does either, and the latter not when a file is gone: the log that it has
//! open does not belong to what is at the path then.
//!
//! # Whose turn it is
//!
//! One connection writes at a time, and the writers of a store [take turns](Store#turns). So what a person's command
//! has to store waits for the change under way and not for a whole job of another crate. A service, which the node can do
//! without, has a [`ServiceWriter`]: its change is ended when it holds the lock for too long.
//!
//! # The file
//!
//! It has [a number of its own](APPLICATION_ID) that says whose it is, and a database of another program
//! is refused. The shape of a table changes in place until 1.0: a table of another shape is refused as
//! well, by its name. Nothing is converted and nothing is deleted.
//!
//! # Which start it was
//!
//! The store counts the [starts](start) of the node. What happens in one is in the
//! [journal](crate::journal).
//!
//! The feature `store` brings this module, so that a program that opens no store builds no SQLite.

mod bytes;
mod checkpoint;
#[cfg(feature = "fault-injection")]
pub mod faults;
mod files;
pub mod follow;
mod guard;
mod holding;
mod locks;
mod look;
mod prepared;
mod queue;
mod reader;
mod reads;
mod said;
mod service;
pub mod start;
mod wait;
mod writer;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::{
    Connection, ErrorCode, MAIN_DB, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
    ffi,
};

use self::bytes::Bytes;
use self::checkpoint::Checkpointer;
pub use self::checkpoint::Checkpoints;
use self::files::{FileNumber, Files, found_at, is_empty, number_at, number_of};
pub use self::guard::Trips;
pub use self::holding::{Holder, LockTimes, LongHold};
pub use self::look::{InTheWay, Look, ReadTables};
pub use self::prepared::{Done, MOST_BYTES, MOST_STEPS, Prepared, Statement, Step};
pub use self::queue::LongestWaits;
use self::queue::{Lane, Queue};
pub use self::reader::Reader;
pub(crate) use self::reader::{BoundReader, Ready};
use self::reads::Reads;
pub use self::reads::{ReadTime, ReadTimes};
use self::said::Said;
use self::service::Service;
pub use self::service::{SHAPE as WRITER_SHAPE, ServiceWriter};
use self::wait::Wait;
pub use self::writer::{ChangeError, Writer};
use crate::meter::{Answer, Found, Meter, Source};

/// How long a change waits for the others that write, and a statement for another process that does.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The same for a change in the [command lane](Store::command_writer). Whoever has asked for the command is told within a
/// second.
pub const COMMAND_LIMIT: Duration = Duration::from_millis(800);

/// How long a change of a service may [hold the lock](ServiceWriter#the-guard) with its own work.
pub const SERVICE_LIMIT: Duration = Duration::from_secs(2);

/// How long the store waits at its end for a checkpoint that runs. The node gives the end of the store five seconds.
const CHECKPOINT_AT_THE_END: Duration = Duration::from_secs(3);

/// The writer that [adds itself](Store::add_to) to a meter with the bytes that all changes have put into the write-ahead
/// log.
///
/// # What it misses
///
/// The number turns from [counted](Found::Counted) to [estimated](Found::Estimated) with the first change that is large, or
/// that can have written something and is taken back. Five things can write without being seen. The number is too low then
/// and still says that it is counted, but no part of the node does any of them:
///
/// - a statement of several rows that is refused at one of them, in a change that is taken back
/// - the same in a change that passes over the error and is stored
/// - an index over a table that has rows, in a change that is taken back
/// - a savepoint that is taken back in a change that is stored
/// - a closure of [`Writer::read`] that writes
pub const INTO_THE_LOG: &str = "node_store_log";

/// The same for the bytes that the checkpoints have moved into the database.
const INTO_THE_DATABASE: &str = "node_store_checkpoint";

/// The name of what the lock and the queue of the store say.
const LOCK: &str = "node_store_lock";
const QUEUE: &str = "node_store_queue";

/// What SQLite keeps in the header of the file as the number of the program that it belongs to: `Klva`.
pub const APPLICATION_ID: i32 = i32::from_be_bytes(*b"Klva");

/// How long to wait before a statement is tried again for which SQLite itself does not wait.
const PAUSE: Duration = Duration::from_millis(10);

/// The most bytes of an error's own text that are kept.
const LONGEST_TEXT: usize = 256;

/// A table of one crate and its indexes, as the statements that make them.
///
/// When a file is opened they are compared with the text that SQLite keeps, letter by letter. So every
/// column and every check counts. Nothing may make an index of its own: instead of `UNIQUE` on a column,
/// give an index.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// The name of the table. It begins with the crate's, as `points_claim` does.
    pub name: &'static str,
    /// `CREATE TABLE ...`, without a semicolon.
    pub table: &'static str,
    /// The name of each index and its `CREATE INDEX ...`, in the order of the names.
    pub indexes: &'static [(&'static str, &'static str)],
}

impl Shape {
    /// Why a statement on this table failed with `error`, asked of the connection on which it did.
    ///
    /// Tables are compared when a file is opened. When somebody alters one after that, SQLite only says what a
    /// statement did not find, or which rule of the table a row broke. This looks at the table again, and is
    /// [`StoreError::OtherShape`] then. An error of the disk, of the file or of another connection stays what it
    /// is, whatever shape the table has: the table is not why.
    #[must_use]
    pub fn why(&self, connection: &Connection, error: rusqlite::Error) -> StoreError {
        if is_of_the_statement(&error) && self.is_altered(connection) {
            return StoreError::OtherShape(self.name);
        }
        error.into()
    }

    /// Whether the table is there and is not as this says.
    ///
    /// Ask it when a row cannot be read, for which there may be no error of SQLite: a query for every column also
    /// finds a row in which one has another name. It is false when the file does not let anybody look.
    #[must_use]
    pub fn is_altered(&self, connection: &Connection) -> bool {
        matches!(has_table(connection, self), Err(StoreError::OtherShape(_)))
    }
}

/// Whether an error is about a statement or a row, so that the shape of a table can be the cause.
fn is_of_the_statement(error: &rusqlite::Error) -> bool {
    let Some(error) = error.sqlite_error() else {
        // Without a code of SQLite it is about a place in the statement, a column or a value.
        return true;
    };
    matches!(
        plain_code(error.extended_code.get()),
        ffi::SQLITE_ERROR
            | ffi::SQLITE_SCHEMA
            | ffi::SQLITE_CONSTRAINT
            | ffi::SQLITE_MISMATCH
            | ffi::SQLITE_RANGE
    )
}

/// The codes with more detail have the plain one in their last byte.
const fn plain_code(extended: i32) -> i32 {
    extended & 0xFF
}

/// The stores that this process has open, each with the list of those who read it. A reader can keep the list after the store.
static OPEN: Mutex<Vec<(Weak<Shared>, Weak<Reads>)>> = Mutex::new(Vec::new());

/// The node store, open. A clone is the same one, and it stays open until the last clone and the last
/// [`Writer`] are gone.
///
/// There is one for each file in a process. A second one could get another log than the first when somebody
/// deletes files, and then each would write over what the other has stored.
///
/// # Turns
///
/// Each [change](Writer::change) has a turn of its own, from before its transaction begins until that is over. They come
/// in the order in which they were asked for, in two lanes. The command lane is for what a person's command waits for, and
/// goes first. After eight of its changes in a row, one that waits in the other lane has its turn.
///
/// Reading takes no turn, and nobody waits for it. Another process that writes takes none either: a change waits for that
/// one with the lock of SQLite, as before.
#[derive(Clone, Debug)]
pub struct Store(Arc<Shared>);

#[derive(Debug)]
struct Shared {
    files: Arc<Files>,
    /// It keeps the log and the index in their places while no writer is open, and is the last to close.
    /// Nobody changes anything with it after the start, so it stays the same one after an error of the disk.
    connection: Mutex<Connection>,
    queue: Arc<Queue>,
    reads: Arc<Reads>,
    services: Mutex<BTreeMap<&'static str, Service>>,
    checkpointer: Arc<Checkpointer>,
    /// The thread of the checkpoint, until the store ends.
    thread: Option<JoinHandle<()>>,
    #[cfg(feature = "fault-injection")]
    faults: Arc<faults::Faults>,
    /// The thread of the checkpoint has it as well. It is the last field: when nobody has it any more, the connection above
    /// and the one of that thread have closed.
    #[cfg(feature = "fault-injection")]
    is_open: Arc<()>,
}

impl Store {
    /// Opens the store at `path`, and makes the file when it is not there.
    ///
    /// When this process has it open already, this is the same one. It waits for the disk, and up to five
    /// seconds at a time for another process.
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherProgram`] when the file is a database of another program, and
    /// [`StoreError::ReadOnly`] when it or its log may not be written to. Nothing was changed then.
    /// [`StoreError::Gone`] when a file was replaced meanwhile, or since this process opened it, and when
    /// another process still has a log open that is no longer at its path.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        // Held until the end, so that of two that come together the second finds the first.
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        // SQLite reads a name that begins with `file:` as a URL with settings in it. An absolute path never
        // does.
        let path = std::path::absolute(path)?;
        let number = number_of(&path)?;
        let mut others = open.iter().filter_map(|(store, _)| store.upgrade());
        if let Some(store) = others.find(|store| store.files.are_those_of(&path, number)) {
            store.files.check()?;
            return Ok(Self(store));
        }
        let store = Arc::new(Shared::open(&path)?);
        open.retain(|(store, _)| store.strong_count() > 0);
        open.push((Arc::downgrade(&store), Arc::downgrade(&store.reads)));
        Ok(Self(store))
    }

    /// Compares those tables of `shapes` that are there with what they should be. It changes nothing. One that is
    /// not there is no error, and neither is a table of the file that `shapes` does not have: nobody looks at it.
    ///
    /// [`writer`](Self::writer) does so for the tables of one crate. Whoever starts the node does it for every
    /// table that the node uses before the first is written to, so that a store which is refused is left as it was.
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherShape`] with the first table that is not as it should be.
    pub fn check(&self, shapes: &[Shape]) -> Result<(), StoreError> {
        let connection = &self.0.connection;
        let connection = connection.lock().unwrap_or_else(PoisonError::into_inner);
        has_tables(&connection, shapes).map(drop)
    }

    /// Refuses a file that still has a table with one of these names, which no crate has any more. It changes nothing.
    ///
    /// Nobody else tells of such a table: [`check`](Self::check) passes over those that it is not asked for, and what is
    /// in it would be missing without a word.
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherShape`] with the first of the names that the file has.
    pub fn refuse_tables(&self, names: &[&'static str]) -> Result<(), StoreError> {
        let connection = &self.0.connection;
        let connection = connection.lock().unwrap_or_else(PoisonError::into_inner);
        refuse_tables(&connection, names)
    }

    /// A connection of its own for a crate that writes to the tables of `shapes`. They are made when they
    /// are not there.
    ///
    /// Each of its changes waits for [`BUSY_TIMEOUT`] at most.
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherShape`] when a table is not as it should be. Nothing was changed then.
    /// [`StoreError::Gone`] when a file of the store is no longer at its path.
    pub fn writer(&self, shapes: &[Shape]) -> Result<Writer, StoreError> {
        self.writer_in(Lane::Other, BUSY_TIMEOUT, shapes)
    }

    /// The same for the crate that stores what a person's command waits for, which is `kelva-points` and no other. Its
    /// changes go ahead of those of every other writer, and each waits for [`COMMAND_LIMIT`] at most.
    ///
    /// # Errors
    ///
    /// As for [`writer`](Self::writer).
    pub fn command_writer(&self, shapes: &[Shape]) -> Result<Writer, StoreError> {
        self.writer_in(Lane::Command, COMMAND_LIMIT, shapes)
    }

    fn writer_in(
        &self,
        lane: Lane,
        limit: Duration,
        shapes: &[Shape],
    ) -> Result<Writer, StoreError> {
        let wait = Wait::of(BUSY_TIMEOUT);
        let mut writer = Writer::new(self, shapes, lane, limit, None);
        writer.open(&wait)?;
        writer.make_tables(&wait)?;
        self.0.files.check()?;
        Ok(writer)
    }

    /// The writer of a service, which is a part of the node that the rest can do without: `part` is its name, and no other
    /// service has the same. Its crate can have others, and [writers](Self::writer) of core parts beside them. A change
    /// of it may hold the lock for `limit`, which is [`SERVICE_LIMIT`] unless the site has another.
    ///
    /// It takes the place of the writer that the service had before, whose changes are
    /// [refused](StoreError::Replaced) from then on. For that it raises the
    /// [generation](ServiceWriter#its-generation) of the service. When the store does not take that change now, the
    /// writer is there all the same and says why with [`has_no_generation`](ServiceWriter::has_no_generation).
    ///
    /// # Errors
    ///
    /// [`StoreError::OtherShape`] and [`StoreError::Gone`], as for [`writer`](Self::writer). With any other the writer is
    /// there.
    pub fn service_writer(
        &self,
        part: &'static str,
        shapes: &[Shape],
        limit: Duration,
    ) -> Result<ServiceWriter, StoreError> {
        ServiceWriter::open(self, part, shapes, limit, &Wait::of(BUSY_TIMEOUT))
    }

    /// Adds what the store writes, how long each crate holds its lock and how long changes wait for it to `meter`. The meter
    /// does not keep the store open, and still has all of it when the store has closed.
    pub fn add_to(&self, meter: &Meter) {
        let bytes = &self.0.checkpointer.bytes;
        let into_the_log = Source::written(bytes.into_the_log.clone());
        meter.add(INTO_THE_LOG, into_the_log);
        let into_the_database = Source::written(bytes.into_the_database.clone());
        meter.add(INTO_THE_DATABASE, into_the_database);
        let queue = Arc::clone(&self.0.queue);
        let held = move || Answer::Held(queue.holding().times(), Found::Counted);
        meter.add(LOCK, Source::asked(held));
        let queue = Arc::clone(&self.0.queue);
        let waited = move || Answer::Waited(queue.longest(), Found::Counted);
        meter.add(QUEUE, Source::asked(waited));
    }

    /// The longest that a change has waited in each lane since the store was opened. Anybody may ask, and it changes
    /// nothing.
    #[must_use]
    pub fn longest_waits(&self) -> LongestWaits {
        self.0.queue.longest()
    }

    /// Who keeps the other writers out now, and for how long. `None` while nobody changes anything. It takes no turn, so
    /// it also answers while a change hangs.
    #[must_use]
    pub fn holder(&self) -> Option<Holder> {
        self.0.queue.holding().holder()
    }

    /// How long the changes of each crate held the lock since the store was opened, those that are over. Anybody may ask, and
    /// it changes nothing.
    #[must_use]
    pub fn lock_times(&self) -> Vec<LockTimes> {
        self.0.queue.holding().times()
    }

    /// Who has held the lock for long since the store was opened. Anybody may ask, and it changes nothing: whoever
    /// [tells](LongHold::told) of it compares two answers.
    #[must_use]
    pub fn long_holds(&self) -> Vec<LongHold> {
        self.0.queue.holding().long_ones()
    }

    /// Who reads the store now and who has read it for long, as far as they are of this process. Anybody may ask, and it
    /// changes nothing: whoever [tells](ReadTimes::long) of it compares two answers.
    #[must_use]
    pub fn read_times(&self) -> ReadTimes {
        self.0.reads.times()
    }

    /// How the checkpoints went since the store was opened. Anybody may ask, and it changes nothing.
    #[must_use]
    pub fn checkpoints(&self) -> Checkpoints {
        self.0.checkpointer.told()
    }
}

/// Opens one more connection to the database of `files`, with every setting. True beside it when every table of `shapes`
/// is there.
///
/// It is the only way to one that writes to a store which is open. It takes no lock for that, and waits for the lock of
/// another process as long as `wait` has left.
///
/// # Errors
///
/// As for [`Store::writer`].
fn another(files: &Files, shapes: &[Shape], wait: &Wait) -> Result<(Connection, bool), StoreError> {
    let connection = connect(files.path(), OpenFlags::SQLITE_OPEN_READ_WRITE);
    // It has the same database open as the store if that is still there, and has asked for no log yet.
    files.check()?;
    let connection = connection?;
    // Right before the first read. Whoever empties the file after this can still lose the log.
    if found_at(files.path())?.as_ref().is_some_and(is_empty) {
        return Err(StoreError::Gone);
    }
    settle(&connection, wait)?;
    let has_all = has_tables(&connection, shapes)?;
    files.check()?;
    Ok((connection, has_all))
}

impl Shared {
    fn open(path: &Path) -> Result<Self, StoreError> {
        if number_of(path)?.is_none() {
            // An empty file. It is there when it is opened below, so that its number is known before.
            let create = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
            drop(connect(path, create)?);
        }
        let database = number_at(path)?;
        let connection = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        Self::bind(connection, path, database)
    }

    /// Sets the file up that `connection` has just opened at `path`, where the one with the number
    /// `database` was before that.
    fn bind(
        mut connection: Connection,
        path: &Path,
        database: FileNumber,
    ) -> Result<Self, StoreError> {
        // SQLite opens a file that it may not write to as well, and says so at the first change.
        if connection.is_readonly(MAIN_DB)? {
            return Err(StoreError::ReadOnly);
        }
        let is_new = is_new(&connection.unchecked_transaction()?)?;
        settle(&connection, &Wait::of(BUSY_TIMEOUT))?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        let files = Arc::new(Files::of(&connection, path, database)?);
        let (pages, page_size) = files.check_log(&connection)?;
        let bytes = Bytes::of(&files, pages, page_size);
        if is_new {
            make_it_the_nodes(&mut connection)?;
        }
        // Each of these may have waited for another connection, long enough for somebody to replace a file.
        files.check()?;
        let checkpointer = Arc::new(Checkpointer::new(bytes));
        let (runs, its_files) = (Arc::clone(&checkpointer), Arc::clone(&files));
        #[cfg(feature = "fault-injection")]
        let is_open = Arc::new(());
        #[cfg(feature = "fault-injection")]
        let has_it_open = Arc::clone(&is_open);
        let run = move || {
            // Given back after the connection, which closes before `run` is over, also when that panics.
            #[cfg(feature = "fault-injection")]
            let _has_it_open = has_it_open;
            runs.run(&its_files);
        };
        let thread = thread::Builder::new().name("store checkpoint".to_owned());
        Ok(Self {
            reads: Reads::of(&files),
            files,
            connection: Mutex::new(connection),
            queue: Arc::default(),
            services: Mutex::default(),
            checkpointer,
            thread: Some(thread.spawn(run)?),
            #[cfg(feature = "fault-injection")]
            faults: Arc::default(),
            #[cfg(feature = "fault-injection")]
            is_open,
        })
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // One that takes longer is let go. Every change is in the log, which its connection leaves alone when it closes.
        if self.checkpointer.end(CHECKPOINT_AT_THE_END)
            && let Some(thread) = self.thread.take()
        {
            // A panic of it was told, and the log has every change.
            let _ = thread.join();
        }
        if self.files.are_there() {
            let connection = self.connection.get_mut();
            let connection = connection.unwrap_or_else(PoisonError::into_inner);
            // Without it the log stays, and the next start finds everything in it.
            if checkpoint_on_close(connection, true).is_ok() {
                self.checkpointer.bytes.closes(connection);
            }
        }
    }
}

/// Opens the store at `path` to read the tables of `shapes`, also while another thread or process writes to
/// them. `by` is the crate that does, without `kelva-`, such as `faults`.
///
/// The file is opened for reading only. So this makes no file and no table and changes nothing that is
/// stored, also when it is the last to close. Beside the file it makes the log and its index when they are
/// not there.
///
/// End each reading soon: for as long as one goes on, the log is not emptied, and it grows with every change. One that lasts
/// longer than five seconds is [told](ReadTimes::long) with the name `by`, which nobody looks at or changes.
///
/// It does not keep the store open. The store lists its readings when this process has it open now. Otherwise nobody does, and
/// the reader works all the same: when no store is open there, or only one that has begun to close, or one of another process.
/// A store that closes while it is open leaves its log beside the file, with all that was stored, and the next one moves it.
///
/// It waits while this process opens a store, also one of another file, which can take seconds when another process has that
/// one. A node has one store, and opens it before anybody reads.
///
/// # Errors
///
/// [`StoreError::NoTable`] when one of the tables is not there yet, [`StoreError::Gone`] when there is no
/// file or an emptied one beside a log that has something, and [`StoreError::Setting`] when the file has no write-ahead log,
/// which a store always has once it was opened to write. Else as for [`Store::open`] and [`Store::writer`].
pub fn open_to_read(path: &Path, by: &'static str, shapes: &[Shape]) -> Result<Reader, StoreError> {
    Reader::open(path, by, true, shapes)
}

/// The same for whoever has to read for long in one transaction, and sees to it that the log does not grow meanwhile. Its
/// readings are in the list, the one of this call too, and none of them is ever told as a long one.
///
/// # Errors
///
/// As for [`open_to_read`].
pub fn open_to_read_for_long(
    path: &Path,
    by: &'static str,
    shapes: &[Shape],
) -> Result<Reader, StoreError> {
    Reader::open(path, by, false, shapes)
}

/// Opens the file at `path`, which is absolute.
///
/// The file can have been made by anybody, so nothing in its schema may do more than its own SQL does, and no statement
/// may write to what SQLite keeps for itself.
fn connect(path: &Path, flags: OpenFlags) -> Result<Connection, StoreError> {
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    if connection.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)? {
        return Err(StoreError::Setting("trusted_schema"));
    }
    if !connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)? {
        return Err(StoreError::Setting("defensive"));
    }
    checkpoint_on_close(&connection, false)?;
    Ok(connection)
}

/// Whether the log is moved into the database and deleted when `connection` is the last to close. SQLite
/// deletes whatever is at the path of the log then.
fn checkpoint_on_close(connection: &Connection, is_to: bool) -> Result<(), StoreError> {
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, !is_to)?;
    Ok(())
}

/// Whether nobody has written anything into the file yet. One of another program is refused.
///
/// In a transaction, because the two answers have to be of one moment: another process may be making the
/// file its store.
fn is_new(moment: &Transaction<'_>) -> Result<bool, StoreError> {
    let program: i32 = moment.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if program == APPLICATION_ID {
        return Ok(false);
    }
    let count = "SELECT count(*) FROM sqlite_schema";
    let tables: i64 = moment.query_row(count, [], |row| row.get(0))?;
    if program == 0 && tables == 0 {
        Ok(true)
    } else {
        Err(StoreError::OtherProgram)
    }
}

/// Writes into the file that it is the node's, unless another process has done so since this one looked.
fn make_it_the_nodes(connection: &mut Connection) -> Result<(), StoreError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if is_new(&transaction)? {
        set(&transaction, "application_id", APPLICATION_ID.into())?;
    }
    transaction.commit()?;
    Ok(())
}

/// Makes the tables that are not there.
fn make_tables(transaction: &Transaction<'_>, shapes: &[Shape]) -> Result<(), StoreError> {
    for shape in shapes {
        if !has_table(transaction, shape)? {
            transaction.execute_batch(shape.table)?;
            for (_, index) in shape.indexes {
                transaction.execute_batch(index)?;
            }
        }
    }
    Ok(())
}

/// Refuses a file that has a table with one of these names.
fn refuse_tables(connection: &Connection, names: &[&'static str]) -> Result<(), StoreError> {
    // A name in another case is the same name to SQLite.
    const FIND: &str =
        "SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ? COLLATE NOCASE";
    for name in names {
        let found = connection.query_row(FIND, [name], |_| Ok(())).optional()?;
        if found.is_some() {
            return Err(StoreError::OtherShape(name));
        }
    }
    Ok(())
}

/// Whether every table is there. One of another shape is refused, before anything is written.
fn has_tables(connection: &Connection, shapes: &[Shape]) -> Result<bool, StoreError> {
    let mut has_all = true;
    for shape in shapes {
        has_all &= has_table(connection, shape)?;
    }
    Ok(has_all)
}

fn has_table(connection: &Connection, shape: &Shape) -> Result<bool, StoreError> {
    // A name in another case is the same name to SQLite.
    let is_table = |name: &str| name.eq_ignore_ascii_case(shape.name);
    let is_ours = |name: &str| {
        let mut indexes = shape.indexes.iter();
        is_table(name) || indexes.any(|(index, _)| name.eq_ignore_ascii_case(index))
    };
    let mut statement = connection
        .prepare("SELECT name, tbl_name, sql FROM sqlite_schema ORDER BY type DESC, name")?;
    let mut rows = statement.query([])?;
    let mut found: Vec<Option<String>> = Vec::new();
    while let Some(row) = rows.next()? {
        let (name, table): (String, String) = (row.get(0)?, row.get(1)?);
        if is_ours(&name) || is_table(&table) {
            found.push(row.get(2)?);
        }
    }
    if found.is_empty() {
        return Ok(false);
    }
    let indexes = shape.indexes.iter().map(|(_, index)| *index);
    let expected = std::iter::once(shape.table).chain(indexes).map(Some);
    if found.iter().map(Option::as_deref).eq(expected) {
        return Ok(true);
    }
    Err(StoreError::OtherShape(shape.name))
}

/// Makes the settings that every connection of the node to this file has, and checks that they took
/// effect: SQLite does not say so when it cannot follow one.
fn settle(connection: &Connection, wait: &Wait) -> Result<(), StoreError> {
    if use_write_ahead_log(connection, wait)? != "wal" {
        return Err(StoreError::Setting("journal_mode"));
    }
    // FULL and ON.
    set(connection, "synchronous", 2)?;
    set(connection, "foreign_keys", 1)?;
    // The store does it itself, because SQLite drops the error of its own.
    set(connection, "wal_autocheckpoint", 0)?;
    let left = wait.left_for_sqlite();
    connection.busy_timeout(left)?;
    let left = i64::try_from(left.as_millis()).unwrap_or(i64::MAX);
    check(connection, "busy_timeout", left)
}

/// Switches the file to the write-ahead log, and gives the mode that it has then.
///
/// For this one statement SQLite does not wait for another connection that is writing: it answers "busy"
/// at once. On the first start several crates open the same new file together, so the waiting is done
/// here.
fn use_write_ahead_log(connection: &Connection, wait: &Wait) -> Result<String, StoreError> {
    let switch = || connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0));
    connection.busy_timeout(Duration::ZERO)?;
    while_busy(wait, || Ok(switch()?))
}

/// Does `what` again and again while it is "busy", for as long as `wait` has something left.
fn while_busy<T>(
    wait: &Wait,
    mut what: impl FnMut() -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    loop {
        match what() {
            Err(StoreError::Busy) if !wait.left().is_zero() => thread::sleep(PAUSE),
            done => return done,
        }
    }
}

fn set(connection: &Connection, name: &'static str, value: i64) -> Result<(), StoreError> {
    connection.pragma_update(None, name, value)?;
    check(connection, name, value)
}

fn check(connection: &Connection, name: &'static str, expected: i64) -> Result<(), StoreError> {
    let found: Option<i64> = connection
        .pragma_query_value(None, name, |row| row.get(0))
        .optional()?;
    if found == Some(expected) {
        Ok(())
    } else {
        Err(StoreError::Setting(name))
    }
}

/// Why the store could not be opened, read or written to. A crate has an error of its own that this goes
/// into, with what can be wrong with its rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The turn did not come, or another process was writing, for longer than the writer waits: [`BUSY_TIMEOUT`], or
    /// [`COMMAND_LIMIT`] in the command lane. The disk did not fail, and it may pass at once.
    Busy,
    /// The disk is full. It passes when there is room again.
    Full,
    /// The database, its write-ahead log or the index of the log may not be written to.
    ReadOnly,
    /// The database, its write-ahead log or the index of the log is not at its path: it was deleted, moved
    /// or replaced while it was open, or there never was one. Or somebody has emptied the database, and its log has what is
    /// left.
    ///
    /// Not only the next changes are lost. What was stored before is in the log until it is moved into the
    /// database, so everything since that was last done may be missing too. When the very same files come
    /// back, all of it is there again. Otherwise start the node again: it takes what is at the path then, once
    /// no other process has the old files open.
    Gone,
    /// The file is a database of another program, or of a node before it gave the file
    /// [its number](APPLICATION_ID). Nothing was changed.
    OtherProgram,
    /// The table with this [name](Shape::name), which begins with that of its crate, or one of its indexes has
    /// another shape in the file. Or the file has a table with this name that [no part has](Store::refuse_tables). Nothing was
    /// changed. The file is from another version of the node, or it is not the node's.
    OtherShape(&'static str),
    /// The table is not there yet: nobody has opened this file to write to it.
    NoTable,
    /// The file or this SQLite does not take the setting, without which something could be lost with the power or the file
    /// could do more than it may.
    Setting(&'static str),
    /// The connection has ended after an error of the disk, and none could be opened in its place, for this reason.
    /// Nothing was changed. The [writer](Writer#when-the-disk-fails) tries again by itself, after a while.
    NotOpen(Box<StoreError>),
    /// A change of a service held the lock for longer than this, which is what it may, and was ended. Nothing of it is
    /// stored. The changes after one that the disk held up have this error too, for as long as their writer
    /// [leaves the store alone](ServiceWriter#whose-doing-it-was).
    HeldTooLong(Duration),
    /// The change of a service has more in it than [`MOST_STEPS`] or [`MOST_BYTES`].
    TooMuch,
    /// The writer of a service has no [generation](ServiceWriter#its-generation) yet, for this reason. Nothing was read or
    /// changed. It tries again by itself, after a while.
    NoGeneration(Box<StoreError>),
    /// The service has a newer writer than this one, which changes nothing any more.
    Replaced,
    /// Any other error, in the words of SQLite or the operating system: on one line, and cut after 256
    /// bytes.
    Sqlite(String),
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self::Sqlite(bounded(&error.to_string()))
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        Said::note(&error);
        match error.sqlite_error_code() {
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Self::Busy,
            Some(ErrorCode::DiskFull) => Self::Full,
            Some(ErrorCode::ReadOnly) => Self::ReadOnly,
            _ => Self::Sqlite(bounded(&error.to_string())),
        }
    }
}

/// An error can hold what is in the file, and anybody may have written that.
fn bounded(text: &str) -> String {
    let end = text.floor_char_boundary(LONGEST_TEXT);
    let is_control = |ch: char| ch.is_control();
    text[..end].replace(is_control, "\u{FFFD}")
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("another connection keeps the node store busy"),
            Self::Full => f.write_str("the disk with the node store is full"),
            Self::ReadOnly => f.write_str("the node store may not be written to"),
            Self::Gone => f.write_str(
                "the node store or its log is not at its path, or the store was emptied, and what was stored last may be missing",
            ),
            Self::OtherProgram => {
                f.write_str("the file of the node store is a database of another program")
            }
            Self::OtherShape(table) => write!(
                f,
                "the table {table} of the node store has another shape than this node's"
            ),
            Self::NoTable => f.write_str("the node store does not have the table yet"),
            Self::Setting(name) => write!(f, "the node store does not take the setting {name}"),
            Self::NotOpen(why) => write!(
                f,
                "the node store had an error of the disk and could not be opened again: {why}"
            ),
            Self::HeldTooLong(limit) => write!(
                f,
                "the change held the lock of the node store for longer than {} s and was ended",
                limit.as_secs_f64()
            ),
            Self::TooMuch => {
                f.write_str("the change has more in it than the node store takes at once")
            }
            Self::NoGeneration(why) => write!(
                f,
                "the node store has not taken the generation of this service's writer yet: {why}"
            ),
            Self::Replaced => {
                f.write_str("another writer of the node store has taken the place of this one")
            }
            Self::Sqlite(error) => write!(f, "the node store: {error}"),
        }
    }
}

impl Error for StoreError {}

#[cfg(test)]
pub(crate) mod tests;
