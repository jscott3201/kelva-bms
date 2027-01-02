//! How the file is opened, by one process and by several. A connection that does not come from the [`Store`]
//! stands for another process.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod bytes;
mod change;
pub(super) mod checkpoint;
#[cfg(feature = "fault-injection")]
mod closing;
mod disk_errors;
#[cfg(feature = "fault-injection")]
mod faults;
mod files;
mod follow;
mod generations;
mod guard;
mod holding;
mod look;
mod measures;
mod prepared;
mod queue;
mod reads;
mod start;
mod thread_orders;
mod trips;
mod turns;

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Barrier;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

const TABLE: &str = "\
CREATE TABLE base_note (
    number INTEGER PRIMARY KEY,
    words TEXT NOT NULL CHECK (words <> '')
) STRICT";

const INDEX: &str = "CREATE INDEX base_note_by_words ON base_note (words)";

const NOTES: Shape = Shape {
    name: "base_note",
    table: TABLE,
    indexes: &[("base_note_by_words", INDEX)],
};

/// Another table of the same crate.
const LETTERS: Shape = Shape {
    name: "base_letter",
    table: "CREATE TABLE base_letter (number INTEGER PRIMARY KEY) STRICT",
    indexes: &[],
};

/// An empty folder that is gone when the test ends.
pub(crate) struct Folder(PathBuf);

impl Folder {
    pub(crate) fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-base-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub(crate) fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    pub(crate) fn log(&self) -> PathBuf {
        self.0.join("node.db-wal")
    }

    fn index(&self) -> PathBuf {
        self.0.join("node.db-shm")
    }

    /// Every file of the database, by name.
    pub(crate) fn files(&self) -> Vec<(String, Vec<u8>)> {
        let entries = fs::read_dir(&self.0).unwrap().map(Result::unwrap);
        let mut files: Vec<_> = entries
            .map(|entry| {
                let name = entry.file_name().into_string().unwrap();
                (name, fs::read(entry.path()).unwrap())
            })
            // What the connections share in memory. It holds nothing that is stored.
            .filter(|(name, _)| !name.ends_with("-shm"))
            // A log without anything in it.
            .filter(|(name, bytes)| !(name.ends_with("-wal") && bytes.is_empty()))
            .collect();
        files.sort();
        files
    }

    /// What the disk holds when the node is killed now.
    pub(crate) fn as_after_a_kill(&self) -> Self {
        let left = Self::new();
        for (name, bytes) in self.files() {
            fs::write(left.0.join(name), bytes).unwrap();
        }
        left
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(folder: &Folder) -> (Store, Writer) {
    let store = Store::open(&folder.file()).unwrap();
    let writer = store.writer(&[NOTES]).unwrap();
    (store, writer)
}

/// A connection of a process that is not the node, or not any more.
pub(crate) fn other(folder: &Folder, does: &str) -> Connection {
    let other = Connection::open(folder.file()).unwrap();
    other.busy_timeout(BUSY_TIMEOUT).unwrap();
    other.execute_batch(does).unwrap();
    other
}

/// Makes the file that `other` writes to the node's.
fn the_nodes() -> String {
    format!("PRAGMA journal_mode = WAL; PRAGMA application_id = {APPLICATION_ID};")
}

fn write(writer: &mut Writer, words: &str) -> Result<(), ChangeError<StoreError>> {
    writer.change(|transaction| insert(transaction, words))
}

fn insert(connection: &Connection, words: &str) -> Result<(), StoreError> {
    connection.execute("INSERT INTO base_note (words) VALUES (?)", [words])?;
    Ok(())
}

/// A plain connection that only reads, for a test that looks at the tables itself.
pub(crate) fn plain(folder: &Folder, shapes: &[Shape]) -> Connection {
    let reader = open_to_read(&folder.file(), "base", shapes).unwrap();
    reader.into_connection()
}

fn notes(folder: &Folder) -> Vec<String> {
    let connection = plain(folder, &[NOTES]);
    notes_of(&connection).unwrap()
}

fn notes_of(connection: &Connection) -> Result<Vec<String>, StoreError> {
    let mut statement = connection.prepare("SELECT words FROM base_note ORDER BY number")?;
    let rows = statement.query_map([], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Marks the connection of `writer`. The mark is gone with the connection.
fn mark(writer: &mut Writer) {
    let marks = |moment: &Transaction<'_>| Ok(moment.pragma_update(None, "cache_size", MARK)?);
    writer
        .read(marks)
        .unwrap_or_else(|error: StoreError| panic!("{error}"));
}

fn is_marked(writer: &mut Writer) -> bool {
    writer
        .read(|moment| Ok::<_, StoreError>(has_mark(moment)))
        .unwrap()
}

/// A size of the cache that no connection has by itself.
const MARK: i64 = 777;

fn has_mark(connection: &Connection) -> bool {
    check(connection, "cache_size", MARK).is_ok()
}

/// How long a test waits for what is to come within milliseconds. A build machine can stand still for seconds.
const PATIENCE: Duration = Duration::from_secs(30);

/// Waits until `is_so`, and fails when that never comes.
fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let wait = Wait::of(PATIENCE);
    while !is_so() {
        assert!(!wait.left().is_zero(), "it never came to this: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn what_one_writer_stores_is_there_for_the_next() {
    let folder = Folder::new();
    let missing = open_to_read(&folder.file(), "base", &[NOTES]).map(drop);
    assert_eq!(missing, Err(StoreError::Gone));
    assert!(!folder.file().exists());
    for words in ["one", "two"] {
        let (_store, mut writer) = open(&folder);
        write(&mut writer, words).unwrap();
    }
    assert_eq!(notes(&folder), ["one", "two"]);
    // A table that is added later is made beside the others, and a reader says that it is missing.
    let both = [NOTES, LETTERS];
    let missing = open_to_read(&folder.file(), "base", &both).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    let store = Store::open(&folder.file()).unwrap();
    drop(store.writer(&both).unwrap());
    assert_eq!(
        open_to_read(&folder.file(), "base", &both).map(drop),
        Ok(())
    );
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn one_file_has_one_store_in_a_process_whatever_it_is_called() {
    fn is_for_every_thread<T: Send + Sync>(_: &T) {}
    let folder = Folder::new();
    let link = folder.0.join("link.db");
    std::os::unix::fs::symlink(folder.file(), &link).unwrap();
    let store = Store::open(&folder.file()).unwrap();
    is_for_every_thread(&store);
    for path in [folder.file(), link, folder.0.join("./node.db")] {
        let again = Store::open(&path).unwrap();
        assert!(Arc::ptr_eq(&again.0, &store.0), "{path:?}");
    }
    let another = Folder::new();
    let its = Store::open(&another.file()).unwrap();
    assert!(!Arc::ptr_eq(&its.0, &store.0));
    // A writer alone keeps it open.
    let writer = store.writer(&[NOTES]).unwrap();
    let kept = Arc::downgrade(&store.0);
    drop(store);
    let again = Store::open(&folder.file()).unwrap();
    assert!(Arc::ptr_eq(&again.0, &kept.upgrade().unwrap()));
    drop((again, writer));
    assert!(kept.upgrade().is_none());
}

#[test]
fn every_connection_has_the_settings_that_keep_what_was_stored() {
    fn assert_set(connection: &Connection) -> Result<(), StoreError> {
        let mode: String = connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        assert_eq!(mode, "wal");
        for (name, value) in [
            ("synchronous", 2),
            ("foreign_keys", 1),
            ("busy_timeout", 5000),
            ("wal_autocheckpoint", 0),
        ] {
            assert_eq!(check(connection, name, value), Ok(()));
            let another = check(connection, name, value + 7);
            assert_eq!(another, Err(StoreError::Setting(name)));
        }
        assert_guarded(connection);
        Ok(())
    }
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    writer.read(|moment| assert_set(moment)).unwrap();
    // With this one the store moves the log into the database at the end.
    assert_set(&store.0.connection.lock().unwrap()).unwrap();
    assert_guarded(&plain(&folder, &[NOTES]));
}

/// Holds that a schema which somebody else has written can do no harm on `connection`, and neither can a statement to
/// what SQLite keeps for itself.
fn assert_guarded(connection: &Connection) {
    assert_eq!(check(connection, "trusted_schema", 0), Ok(()));
    let is_defensive = connection.db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE);
    assert_eq!(is_defensive, Ok(true));
}

/// Until 3.51.3 two connections that write and move the log at the same moment can damage the database.
#[test]
fn this_sqlite_is_new_enough_to_move_the_log_beside_a_writer() {
    let found = rusqlite::version();
    assert!(rusqlite::version_number() >= 3_051_003, "it is {found}");
}

/// A database in memory has no write-ahead log, and what is stored in it is nowhere.
#[test]
fn a_database_that_cannot_have_a_write_ahead_log_is_refused() {
    let connection = Connection::open_in_memory().unwrap();
    assert_eq!(
        settle(&connection, &Wait::of(BUSY_TIMEOUT)),
        Err(StoreError::Setting("journal_mode"))
    );
}

#[test]
fn the_file_says_whose_it_is() {
    let folder = Folder::new();
    drop(Store::open(&folder.file()).unwrap());
    // The place that the format of SQLite gives to the number of the program.
    assert_eq!(fs::read(folder.file()).unwrap()[68..72], *b"Klva");
}

#[test]
fn a_database_of_another_program_is_refused_and_left_as_it_is() {
    for (what, has) in [
        ("a table", "CREATE TABLE customers (x)".to_owned()),
        ("a number", "PRAGMA application_id = 252006".to_owned()),
        (
            "a number and a table of this name",
            format!("PRAGMA application_id = 252006; {TABLE}; {INDEX}"),
        ),
        (
            "a table of this name and no number",
            format!("{TABLE}; {INDEX}"),
        ),
    ] {
        for mode in ["", "PRAGMA journal_mode = WAL;"] {
            let folder = Folder::new();
            let other = other(&folder, &format!("{mode}{has}"));
            // Once as the other program has closed it, and once as a power cut has left it: the log then
            // holds what is not in the database yet.
            let left = folder.as_after_a_kill();
            assert_eq!(left.files().len(), if mode.is_empty() { 1 } else { 2 });
            drop(other);
            for folder in [folder, left] {
                let before = folder.files();
                let refused = Store::open(&folder.file()).map(drop);
                assert_eq!(refused, Err(StoreError::OtherProgram), "{what}");
                let refused = open_to_read(&folder.file(), "base", &[NOTES]).map(drop);
                assert_eq!(refused, Err(StoreError::OtherProgram), "{what}");
                assert!(folder.files() == before, "the file changed: {what}");
            }
        }
    }
}

#[test]
fn a_table_of_another_shape_is_refused_and_the_file_is_left_as_it_is() {
    for (what, shape) in [
        (
            "another table",
            "CREATE TABLE base_note (number INTEGER)".to_owned(),
        ),
        (
            "a column more",
            TABLE.replace("    words TEXT", "    extra TEXT,\n    words TEXT") + ";" + INDEX,
        ),
        (
            "a check less",
            TABLE.replace(" CHECK (words <> '')", "") + ";" + INDEX,
        ),
        ("not strict", TABLE.replace(" STRICT", "") + ";" + INDEX),
        ("no index", TABLE.to_owned()),
        (
            "another index",
            format!("{TABLE};{}", INDEX.replace("(words)", "(number)")),
        ),
        (
            "an index more",
            format!("{TABLE};{INDEX};CREATE UNIQUE INDEX one ON base_note (words)"),
        ),
        (
            "a trigger",
            format!(
                "{TABLE};{INDEX};CREATE TRIGGER t AFTER INSERT ON base_note BEGIN DELETE FROM base_note; END"
            ),
        ),
        (
            "a view",
            "CREATE VIEW base_note AS SELECT 1 AS number".to_owned(),
        ),
        (
            "another case",
            TABLE.replace("TABLE base_note", "TABLE Base_Note"),
        ),
        (
            "the name on an index",
            "CREATE TABLE other (x); CREATE INDEX base_note ON other (x)".to_owned(),
        ),
        (
            "the name of an index on another table",
            "CREATE TABLE other (x); CREATE INDEX Base_Note_By_Words ON other (x)".to_owned(),
        ),
    ] {
        let folder = Folder::new();
        drop(other(&folder, &(the_nodes() + &shape)));
        let before = folder.files();
        // Also when the table that is not as it should be is not the first.
        let shapes = [LETTERS, NOTES];
        let store = Store::open(&folder.file()).unwrap();
        let expected = Err(StoreError::OtherShape("base_note"));
        assert_eq!(store.check(&shapes), expected, "{what}");
        assert_eq!(store.writer(&shapes).map(drop), expected, "{what}");
        let refused = open_to_read(&folder.file(), "base", &shapes).map(drop);
        assert_eq!(refused, expected, "{what}");
        drop(store);
        assert!(folder.files() == before, "the file changed: {what}");
    }
}

#[test]
fn a_check_of_the_tables_misses_none_and_makes_none() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let before = folder.files();
    assert_eq!(store.check(&[LETTERS, NOTES]), Ok(()));
    assert!(folder.files() == before);
    drop(store.writer(&[NOTES]).unwrap());
    assert_eq!(store.check(&[LETTERS, NOTES]), Ok(()));
    let missing = open_to_read(&folder.file(), "base", &[LETTERS]).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
}

#[test]
fn a_store_with_a_table_that_no_crate_has_any_more_is_refused_by_its_name_and_left_as_it_was() {
    let folder = Folder::new();
    drop(other(
        &folder,
        &(the_nodes()
            + "CREATE TABLE Base_Old (x); CREATE INDEX base_older ON Base_Old (x);
               CREATE VIEW base_seen AS SELECT x FROM Base_Old"),
    ));
    let before = folder.files();
    let store = Store::open(&folder.file()).unwrap();
    // Nobody who looks at the tables of today sees it.
    assert_eq!(store.check(&[LETTERS, NOTES]), Ok(()));
    let refused = store.refuse_tables(&["base_note", "base_old"]);
    assert_eq!(refused, Err(StoreError::OtherShape("base_old")));
    // Neither an index nor a view has anything of its own that would be missing.
    let others = store.refuse_tables(&["base_note", "base_older", "base_seen"]);
    assert_eq!(others, Ok(()));
    drop(store);
    assert!(folder.files() == before);
}

/// SQLite says which column or table it did not find, and that is all it knows.
#[test]
fn a_statement_that_fails_on_a_table_that_was_altered_since_names_the_table() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let reader = plain(&folder, &[NOTES]);
    let words = "SELECT words FROM base_note";
    let why = |connection: &Connection| {
        // SQLite finds out only when the statement runs.
        let failed = connection.query_row(words, [], |_| Ok(())).unwrap_err();
        NOTES.why(connection, failed)
    };
    // Nobody has altered it, and the statement is wrong.
    let failed = reader.prepare("SELECT colour FROM base_note").map(drop);
    let own = NOTES.why(&reader, failed.unwrap_err());
    assert!(matches!(&own, StoreError::Sqlite(text) if text.contains("colour")));

    for (does, undoes) in [
        (
            "ALTER TABLE base_note RENAME COLUMN words TO phrases",
            "ALTER TABLE base_note RENAME COLUMN phrases TO words",
        ),
        (
            "ALTER TABLE base_note RENAME TO away",
            "ALTER TABLE away RENAME TO base_note",
        ),
    ] {
        drop(other(&folder, does));
        assert_eq!(why(&reader), StoreError::OtherShape("base_note"), "{does}");
        let changed = writer.change(|change| {
            let failed = change.execute("INSERT INTO base_note (words) VALUES ('one')", []);
            failed.map_err(|error| NOTES.why(change, error))
        });
        let altered = ChangeError::NotStored(StoreError::OtherShape("base_note"));
        assert_eq!(changed, Err(altered), "{does}");
        drop(other(&folder, undoes));
    }
    // One that is gone has no shape, and what SQLite says stays.
    drop(other(&folder, "DROP TABLE base_note"));
    assert!(matches!(why(&reader), StoreError::Sqlite(_)));
}

/// Somebody has added a column, which keeps no statement of the node from running. So only an error that a column
/// can cause is put down to it.
#[test]
fn only_an_error_of_a_statement_or_a_row_is_put_down_to_an_altered_table() {
    let folder = Folder::new();
    let (_store, _writer) = open(&folder);
    let reader = plain(&folder, &[NOTES]);
    let error = |code| rusqlite::Error::SqliteFailure(ffi::Error::new(code), None);
    let own = |code| StoreError::from(error(code));
    let of_the_statement = [
        ffi::SQLITE_ERROR,
        ffi::SQLITE_SCHEMA,
        ffi::SQLITE_CONSTRAINT,
        ffi::SQLITE_MISMATCH,
        ffi::SQLITE_RANGE,
        ffi::SQLITE_CONSTRAINT_NOTNULL,
        ffi::SQLITE_CONSTRAINT_CHECK,
    ];
    let of_the_disk = [
        ffi::SQLITE_IOERR_READ,
        ffi::SQLITE_IOERR_SHORT_READ,
        ffi::SQLITE_CORRUPT_INDEX,
        ffi::SQLITE_CANTOPEN_FULLPATH,
    ];
    // SQLite has no other plain codes for errors than those from 1 to 28.
    let others = (1..=28).filter(|code| !of_the_statement.contains(code));
    let others: Vec<_> = others.chain(of_the_disk).collect();
    for code in of_the_statement.iter().chain(&others) {
        assert_eq!(NOTES.why(&reader, error(*code)), own(*code), "{code}");
    }

    drop(other(
        &folder,
        "ALTER TABLE base_note ADD COLUMN colour TEXT",
    ));
    let altered = StoreError::OtherShape("base_note");
    for code in of_the_statement {
        assert_eq!(NOTES.why(&reader, error(code)), altered, "{code}");
    }
    for code in others {
        assert_eq!(NOTES.why(&reader, error(code)), own(code), "{code}");
    }
}

/// The node knows nothing of the new column, and so gives it no value.
#[test]
fn a_column_that_must_have_a_value_is_an_altered_table_when_a_row_breaks_it() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    drop(other(
        &folder,
        "ALTER TABLE base_note ADD COLUMN colour TEXT NOT NULL",
    ));
    let changed = writer.change(|change| {
        let failed = change.execute("INSERT INTO base_note (words) VALUES ('one')", []);
        let failed = failed.unwrap_err();
        assert_eq!(
            failed.sqlite_error_code(),
            Some(ErrorCode::ConstraintViolation)
        );
        Err::<(), _>(NOTES.why(change, failed))
    });
    let altered = StoreError::OtherShape("base_note");
    assert_eq!(changed, Err(ChangeError::NotStored(altered)));
}

/// A person who is told of the table would put that right, and the disk would go on failing.
#[test]
fn a_damaged_file_is_told_as_that_although_somebody_has_altered_the_table_too() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let long = "long ".repeat(10_000);
    writer.change(|change| insert(change, &long)).unwrap();
    drop((store, writer));
    drop(other(
        &folder,
        "ALTER TABLE base_note ADD COLUMN colour TEXT",
    ));

    // The first page has the shapes of the tables, and stays as it is.
    let mut bytes = fs::read(folder.file()).unwrap();
    let page = usize::from(u16::from_be_bytes([bytes[16], bytes[17]]));
    bytes[page..].fill(0xFF);
    fs::write(folder.file(), bytes).unwrap();
    let damaged = Connection::open(folder.file()).unwrap();
    assert_eq!(
        has_table(&damaged, &NOTES),
        Err(StoreError::OtherShape("base_note"))
    );
    let failed = damaged.query_row("SELECT words FROM base_note", [], |_| Ok(()));
    let why = NOTES.why(&damaged, failed.unwrap_err());
    assert!(
        matches!(&why, StoreError::Sqlite(words) if words.contains("malformed")),
        "{why:?}"
    );
}

/// The first start of a node beside another process that opens the same new file.
#[test]
fn processes_that_open_a_new_file_together_all_get_it() {
    for _ in 0..12 {
        let folder = Folder::new();
        let together = Barrier::new(16);
        let opened: Vec<_> = thread::scope(|scope| {
            let openers: Vec<_> = (0..16)
                .map(|_| {
                    scope.spawn(|| {
                        together.wait();
                        // Not through the list of the stores of this process.
                        let store = Store(Arc::new(Shared::open(&folder.file())?));
                        store.writer(&[NOTES]).map(drop)
                    })
                })
                .collect();
            let opened = openers.into_iter().map(|opener| opener.join().unwrap());
            opened.collect()
        });
        assert!(opened.iter().all(|opened| *opened == Ok(())), "{opened:?}");
        assert!(notes(&folder).is_empty());
    }
}

#[test]
fn a_new_file_that_another_process_is_writing_to_is_waited_for() {
    let folder = Folder::new();
    // Not yet with a write-ahead log, so that this one has to switch to it.
    let begins = format!("BEGIN IMMEDIATE; PRAGMA application_id = {APPLICATION_ID}");
    let other = other(&folder, &begins);
    thread::scope(|scope| {
        let opener = scope.spawn(|| Store::open(&folder.file()).map(drop));
        // Without the waiting it is over long before this.
        thread::sleep(PAUSE * 5);
        assert!(!opener.is_finished());
        other.execute_batch("COMMIT").unwrap();
        assert_eq!(opener.join().unwrap(), Ok(()));
    });
}

#[test]
fn what_another_connection_made_in_the_meantime_is_taken() {
    let folder = Folder::new();
    let mut late = other(&folder, "");
    assert_eq!(
        is_new(&late.unchecked_transaction().unwrap()),
        Ok(true),
        "nobody was there yet"
    );
    assert_eq!(has_table(&late, &NOTES), Ok(false));
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    assert_eq!(make_it_the_nodes(&mut late), Ok(()));
    let made = late.transaction().unwrap();
    assert_eq!(make_tables(&made, &[NOTES]), Ok(()));
    made.commit().unwrap();
    insert(&late, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn a_file_that_is_no_database_is_an_error_and_stays_as_it_is() {
    let folder = Folder::new();
    let text = "not a database, but a letter that somebody wrote ".repeat(100);
    fs::write(folder.file(), &text).unwrap();
    for refused in [
        Store::open(&folder.file()).map(drop),
        open_to_read(&folder.file(), "base", &[NOTES]).map(drop),
        Store::open(&folder.0).map(drop),
        Store::open(&folder.0.join("missing/node.db")).map(drop),
    ] {
        assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
    }
    assert_eq!(fs::read_to_string(folder.file()).unwrap(), text);
}

#[test]
fn a_name_that_looks_like_a_url_is_the_name_of_a_file() {
    // As a URL this would be a database in memory, and everything would be gone with the process.
    let path = Path::new("file:kelva-base-no-such-folder/node.db?mode=memory");
    let refused = Store::open(path).map(drop);
    assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
}

/// SQLite does not say then which log it has open. Not every system has such names.
#[test]
fn a_name_that_is_no_text_is_refused() {
    let folder = Folder::new();
    let name = std::ffi::OsStr::from_bytes(b"node\xff.db");
    let refused = Store::open(&folder.0.join(name)).map(drop);
    assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
}

// Readers.

#[test]
fn a_reader_changes_nothing_also_when_it_is_the_last_to_close() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    let left = folder.as_after_a_kill();
    drop((store, writer));
    for folder in [folder, left] {
        let before = folder.files();
        let reader = plain(&folder, &[NOTES]);
        assert_eq!(notes_of(&reader).unwrap(), ["one"]);
        for refused in ["INSERT INTO base_note VALUES (7, 'no')", "VACUUM"] {
            let refused = reader.execute(refused, []).unwrap_err();
            assert_eq!(StoreError::from(refused), StoreError::ReadOnly);
        }
        drop(reader);
        assert!(folder.files() == before);
    }
}

/// A copy that `VACUUM INTO` makes is such a file.
#[test]
fn a_reader_refuses_a_file_without_a_write_ahead_log_and_the_store_gives_it_one() {
    let folder = Folder::new();
    let copy = format!("PRAGMA application_id = {APPLICATION_ID}; {TABLE}; {INDEX}");
    drop(other(&folder, &copy));
    let before = folder.files();
    let refused = open_to_read(&folder.file(), "base", &[NOTES]).map(drop);
    assert_eq!(refused, Err(StoreError::Setting("journal_mode")));
    assert!(folder.files() == before);
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    assert_eq!(notes(&folder), ["one"]);
}

#[test]
fn an_error_says_what_is_wrong_in_words_of_its_own_on_one_short_line() {
    let errors = [
        StoreError::Busy,
        StoreError::Full,
        StoreError::ReadOnly,
        StoreError::Gone,
        StoreError::OtherProgram,
        StoreError::OtherShape("base_note"),
        StoreError::NoTable,
        StoreError::Setting("synchronous"),
        StoreError::NotOpen(Box::new(StoreError::NoTable)),
        StoreError::HeldTooLong(Duration::from_millis(1_500)),
        StoreError::TooMuch,
        StoreError::NoGeneration(Box::new(StoreError::NoTable)),
        StoreError::Replaced,
        StoreError::Sqlite("disk I/O error".to_owned()),
    ];
    let words: std::collections::BTreeSet<_> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(words.len(), errors.len());
    let other_shape = StoreError::OtherShape("base_note").to_string();
    assert!(other_shape.contains(" base_note "), "{other_shape}");
    for why in [StoreError::NotOpen, StoreError::NoGeneration] {
        let words = why(Box::new(StoreError::NoTable)).to_string();
        assert!(words.ends_with(&StoreError::NoTable.to_string()), "{words}");
    }
    let too_long = StoreError::HeldTooLong(Duration::from_millis(1_500)).to_string();
    assert!(too_long.contains(" longer than 1.5 s "), "{too_long}");
    let long = StoreError::from(io::Error::other("a\n\u{1b}b".repeat(200)));
    let StoreError::Sqlite(text) = long else {
        panic!("{long:?}");
    };
    assert!(text.chars().count() <= LONGEST_TEXT);
    assert!(text.starts_with("a\u{FFFD}\u{FFFD}b"), "{text}");
}
