//! One file for several connections, and what somebody may have done to it.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fs;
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
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("kelva-base-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // One that a killed test of an earlier process with this number left behind.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("node.db")
    }

    fn log(&self) -> PathBuf {
        self.0.join("node.db-wal")
    }

    /// Every file of the database, by name.
    fn files(&self) -> Vec<(String, Vec<u8>)> {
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
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(folder: &Folder) -> (Connection, Place) {
    open_to_write(&folder.file(), &[NOTES]).unwrap()
}

fn write(connection: &Connection, words: &str) -> Result<(), StoreError> {
    connection.execute("INSERT INTO base_note (words) VALUES (?)", [words])?;
    Ok(())
}

fn notes(folder: &Folder) -> Vec<String> {
    let connection = open_to_read(&folder.file(), &[NOTES]).unwrap();
    let mut statement = connection
        .prepare("SELECT words FROM base_note ORDER BY number")
        .unwrap();
    let rows = statement.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn what_one_connection_commits_is_there_for_the_next() {
    let folder = Folder::new();
    let missing = open_to_read(&folder.file(), &[NOTES]).map(drop);
    assert!(matches!(missing, Err(StoreError::Sqlite(_))));
    assert!(!folder.file().exists());
    write(&open(&folder).0, "one").unwrap();
    write(&open(&folder).0, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
    // A table that is added later is made beside the others, and a reader says that it is missing.
    let both = [NOTES, LETTERS];
    let missing = open_to_read(&folder.file(), &both).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    drop(open_to_write(&folder.file(), &both).unwrap());
    assert_eq!(open_to_read(&folder.file(), &both).map(drop), Ok(()));
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn both_kinds_of_connection_have_the_settings_that_keep_what_was_stored() {
    let folder = Folder::new();
    let (writer, _place) = open(&folder);
    let reader = open_to_read(&folder.file(), &[NOTES]).unwrap();
    for connection in [&writer, &reader] {
        let mode: String = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        for (name, value) in [
            ("synchronous", 2),
            ("foreign_keys", 1),
            ("busy_timeout", 5000),
        ] {
            assert_eq!(check(connection, name, value), Ok(()));
            assert_eq!(
                check(connection, name, value + 7),
                Err(StoreError::Setting(name))
            );
        }
    }
    assert_eq!(write(&reader, "no"), Err(StoreError::ReadOnly));
}

/// A database in memory has no write-ahead log, and what is stored in it is nowhere.
#[test]
fn a_database_that_cannot_have_a_write_ahead_log_is_refused() {
    let connection = Connection::open_in_memory().unwrap();
    assert_eq!(
        settle(&connection),
        Err(StoreError::Setting("journal_mode"))
    );
}

fn assert_refused_and_unchanged(folder: &Folder, what: &str) {
    let before = folder.files();
    // Also when the table that is not as it should be is not the first.
    let shapes = [LETTERS, NOTES];
    let refused = open_to_write(&folder.file(), &shapes).map(drop);
    assert_eq!(refused, Err(StoreError::OtherShape), "{what}");
    let refused = open_to_read(&folder.file(), &shapes).map(drop);
    assert_eq!(refused, Err(StoreError::OtherShape), "{what}");
    assert!(folder.files() == before, "the file changed: {what}");
}

#[test]
fn a_table_of_another_shape_is_refused_and_the_file_is_left_as_it_is() {
    let shapes = [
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
    ];
    for (what, shape) in shapes {
        for mode in ["", "PRAGMA journal_mode = WAL;"] {
            let folder = Folder::new();
            let other = Connection::open(folder.file()).unwrap();
            other.execute_batch(&format!("{mode}{shape}")).unwrap();
            drop(other);
            assert_refused_and_unchanged(&folder, what);
        }
    }
}

/// The log of a node that lost its power still holds what is not in the file yet.
#[test]
fn a_refused_file_keeps_its_write_ahead_log() {
    let (folder, left) = (Folder::new(), Folder::new());
    let other = Connection::open(folder.file()).unwrap();
    other
        .execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE base_note (number INTEGER)")
        .unwrap();
    for (name, bytes) in folder.files() {
        fs::write(left.0.join(name), bytes).unwrap();
    }
    assert_eq!(left.files().len(), 2);
    assert_refused_and_unchanged(&left, "with a log");
}

/// The first start of a node: every crate that stores something opens the same new file.
#[test]
fn connections_that_open_a_new_file_together_all_get_it() {
    for _ in 0..12 {
        let folder = Folder::new();
        let together = Barrier::new(16);
        let opened: Vec<_> = thread::scope(|scope| {
            let openers: Vec<_> = (0..16)
                .map(|_| {
                    scope.spawn(|| {
                        together.wait();
                        open_to_write(&folder.file(), &[NOTES]).map(drop)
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
fn a_new_file_that_another_crate_is_writing_to_is_waited_for() {
    let folder = Folder::new();
    let other = Connection::open(folder.file()).unwrap();
    // Not yet with a write-ahead log, so that this one has to switch to it.
    other
        .execute_batch("BEGIN IMMEDIATE; CREATE TABLE points_claim (x)")
        .unwrap();
    thread::scope(|scope| {
        let opener = scope.spawn(|| open_to_write(&folder.file(), &[NOTES]).map(drop));
        // Without the waiting it is over long before this.
        thread::sleep(PAUSE * 5);
        assert!(!opener.is_finished());
        other.execute_batch("COMMIT").unwrap();
        assert_eq!(opener.join().unwrap(), Ok(()));
    });
}

#[test]
fn a_table_that_another_connection_made_in_the_meantime_is_taken() {
    let folder = Folder::new();
    let mut late = connect(&folder.file(), OpenFlags::SQLITE_OPEN_CREATE).unwrap();
    assert_eq!(has_table(&late, &NOTES), Ok(false));
    let (first, _place) = open(&folder);
    write(&first, "one").unwrap();
    assert_eq!(make_tables(&mut late, &[NOTES]), Ok(()));
    write(&late, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn a_file_that_is_no_database_is_an_error_and_stays_as_it_is() {
    let folder = Folder::new();
    let text = "not a database, but a letter that somebody wrote ".repeat(100);
    fs::write(folder.file(), &text).unwrap();
    for refused in [
        open_to_write(&folder.file(), &[NOTES]).map(drop),
        open_to_read(&folder.file(), &[NOTES]).map(drop),
        open_to_write(&folder.0, &[NOTES]).map(drop),
        open_to_write(&folder.0.join("missing/node.db"), &[NOTES]).map(drop),
    ] {
        assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
    }
    assert_eq!(fs::read_to_string(folder.file()).unwrap(), text);
}

#[test]
fn a_name_that_looks_like_a_url_is_the_name_of_a_file() {
    // As a URL this would be a database in memory, and everything would be gone with the process.
    let path = Path::new("file:kelva-base-no-such-folder/node.db?mode=memory");
    let refused = open_to_write(path, &[NOTES]).map(drop);
    assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
}

// Whether the files are still there.

/// What SQLite itself says of none of these: the change counts as committed, and the next connection does
/// not find it.
#[test]
fn a_database_or_a_log_that_is_gone_or_replaced_is_noticed() {
    type Does = fn(&Folder);
    let cases: [(&str, Does); 6] = [
        ("database deleted", |folder| {
            fs::remove_file(folder.file()).unwrap();
        }),
        ("log deleted", |folder| {
            fs::remove_file(folder.log()).unwrap();
        }),
        ("both deleted", |folder| {
            fs::remove_file(folder.file()).unwrap();
            fs::remove_file(folder.log()).unwrap();
        }),
        ("database replaced", |folder| replace(&folder.file())),
        ("log replaced", |folder| replace(&folder.log())),
        ("folder moved", |folder| {
            let away = folder.0.with_extension("away");
            fs::rename(&folder.0, &away).unwrap();
            fs::create_dir(&folder.0).unwrap();
            fs::remove_dir_all(away).unwrap();
        }),
    ];
    for (what, happens) in cases {
        let folder = Folder::new();
        let (connection, place) = open(&folder);
        write(&connection, "before").unwrap();
        assert!(place.has_its_files(), "{what}");
        happens(&folder);
        assert_eq!(write(&connection, "after"), Ok(()), "{what}");
        assert!(!place.has_its_files(), "{what}");
        drop(connection);
    }
}

/// Puts a file with the same bytes in the place of the one at `path`.
fn replace(path: &Path) {
    let copy = path.with_extension("copy");
    fs::copy(path, &copy).unwrap();
    fs::rename(copy, path).unwrap();
}

#[test]
fn files_that_come_back_are_the_same_files() {
    let folder = Folder::new();
    let (connection, place) = open(&folder);
    write(&connection, "before").unwrap();
    for path in [folder.file(), folder.log()] {
        let away = path.with_extension("away");
        fs::rename(&path, &away).unwrap();
        assert!(!place.has_its_files());
        fs::rename(&away, &path).unwrap();
        assert!(place.has_its_files());
    }
    write(&connection, "after").unwrap();
    assert_eq!(notes(&folder), ["before", "after"]);
}

/// The log of a connection stays the same file whatever the others do, so that a whole day of other
/// crates' work does not look like a loss.
#[test]
fn the_log_stays_while_other_connections_come_write_and_go() {
    let folder = Folder::new();
    // The first one ever, and one that finds a file that was closed in order.
    for _ in 0..2 {
        let (connection, place) = open(&folder);
        assert!(place.has_its_files());
        for _ in 0..3 {
            let (other, its_place) = open(&folder);
            write(&other, "other").unwrap();
            other
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
            assert!(its_place.has_its_files());
            drop(other);
            write(&connection, "own").unwrap();
            assert!(place.has_its_files());
        }
    }
    assert_eq!(notes(&folder).len(), 12);
}

/// The limit of it: a file is known by its number, and not by what is in it.
#[test]
fn a_file_that_is_written_over_is_not_noticed() {
    let folder = Folder::new();
    let (connection, place) = open(&folder);
    fs::write(folder.file(), "something else").unwrap();
    assert!(place.has_its_files());
    drop(connection);
}

#[test]
fn an_error_says_what_is_wrong_in_words_of_its_own_on_one_short_line() {
    let errors = [
        StoreError::Busy,
        StoreError::Full,
        StoreError::ReadOnly,
        StoreError::Gone,
        StoreError::OtherShape,
        StoreError::NoTable,
        StoreError::Setting("synchronous"),
        StoreError::Sqlite("disk I/O error".to_owned()),
    ];
    let words: std::collections::BTreeSet<_> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(words.len(), errors.len());
    let long = StoreError::from(io::Error::other("a\n\u{1b}b".repeat(200)));
    let StoreError::Sqlite(text) = long else {
        panic!("{long:?}");
    };
    assert!(text.chars().count() <= LONGEST_TEXT);
    assert!(text.starts_with("a\u{FFFD}\u{FFFD}b"), "{text}");
}
