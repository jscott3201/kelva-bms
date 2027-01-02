//! What becomes of a change and of its connection when the disk fails.
//!
//! The errors are real ones of SQLite. A log that somebody has cut short cannot be read, and a file that may not grow any
//! more cannot be written to.

use std::cell::Cell;
use std::env;
use std::process::Command;
use std::time::Instant;

use super::super::wait::Retry;
use super::*;

/// The log, cut short so that nothing can be read from it, until this is dropped.
pub(super) struct Cut(PathBuf, Vec<u8>);

impl Cut {
    pub(super) fn of(folder: &Folder) -> Self {
        let whole = fs::read(folder.log()).unwrap();
        let log = fs::OpenOptions::new().write(true).open(folder.log());
        log.unwrap().set_len(32).unwrap();
        Self(folder.log(), whole)
    }
}

impl Drop for Cut {
    fn drop(&mut self) {
        // Into the same file: another one would be noticed.
        fs::write(&self.0, &self.1).unwrap();
    }
}

pub(super) fn is_io_error(error: &StoreError) -> bool {
    matches!(error, StoreError::Sqlite(why) if why.contains("disk I/O error"))
}

/// Two writers of one store. What the first has stored, the second has not read yet, so it has to ask the disk.
fn two_writers() -> (Folder, Store, Writer, Writer) {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut second = store.writer(&[NOTES]).unwrap();
    mark(&mut second);
    write(&mut writer, "one").unwrap();
    (folder, store, writer, second)
}

#[test]
fn a_change_that_cannot_begin_for_the_disk_is_not_stored_and_the_next_has_a_new_connection() {
    let (folder, _store, _writer, mut second) = two_writers();
    let cut = Cut::of(&folder);
    let changed = second.change(|_| -> Result<(), StoreError> { panic!("it has begun") });
    assert!(
        matches!(&changed, Err(ChangeError::NotStored(error)) if is_io_error(error)),
        "{changed:?}"
    );
    drop(cut);
    write(&mut second, "two").unwrap();
    assert!(!is_marked(&mut second));
    assert_eq!(notes(&folder), ["one", "two"]);
    assert_stores_only_changes(&mut second);
}

/// The new connection has the hooks of the first one: what a reading or a closure commits is not stored.
fn assert_stores_only_changes(writer: &mut Writer) {
    let count = |writer: &mut Writer| writer.read(|moment| notes_of(moment)).unwrap().len();
    let before = count(writer);
    let changed = writer.change(|transaction| {
        insert(transaction, "by the closure")?;
        assert!(transaction.execute_batch("COMMIT").is_err());
        Ok::<_, StoreError>(())
    });
    assert!(matches!(changed, Err(ChangeError::NotStored(_))));
    assert_eq!(count(writer), before);
}

/// Reads from a log that is cut while the transaction goes on.
pub(super) fn read_a_cut_log(
    folder: &Folder,
    transaction: &Transaction<'_>,
) -> Result<(), StoreError> {
    let _cut = Cut::of(folder);
    // Else the pages are still in memory.
    transaction.execute_batch("PRAGMA shrink_memory")?;
    notes_of(transaction).map(drop)
}

#[test]
fn an_error_of_the_disk_in_a_statement_ends_the_connection_also_when_nobody_says_so() {
    for is_told in [true, false] {
        let (folder, _store, _writer, mut second) = two_writers();
        let changed = second.change(|transaction| {
            let failed = read_a_cut_log(&folder, transaction);
            assert!(failed.as_ref().is_err_and(is_io_error), "{failed:?}");
            if is_told { failed } else { Ok(()) }
        });
        assert!(
            matches!(changed, Err(ChangeError::NotStored(_))),
            "{changed:?}"
        );
        write(&mut second, "two").unwrap();
        assert!(!is_marked(&mut second), "told: {is_told}");
        assert_eq!(notes(&folder), ["one", "two"]);
    }
}

/// It is put in here, because SQLite ends the transaction itself after most of the real ones.
#[test]
fn an_error_of_the_disk_that_leaves_the_transaction_open_ends_the_connection_as_well() {
    let (folder, _store, _writer, mut second) = two_writers();
    let changed = second.change(|transaction| {
        insert(transaction, "beside an error of the disk")?;
        let failed = ffi::Error::new(ffi::SQLITE_IOERR_READ);
        // The closure passes over it.
        drop(StoreError::from(rusqlite::Error::SqliteFailure(
            failed, None,
        )));
        assert!(!transaction.is_autocommit());
        Ok::<_, StoreError>(())
    });
    assert!(
        matches!(changed, Err(ChangeError::NotStored(_))),
        "{changed:?}"
    );
    assert_eq!(notes(&folder), ["one"]);
    assert!(!is_marked(&mut second));
    write(&mut second, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn an_error_of_the_disk_in_a_reading_ends_the_connection_also_when_nobody_says_so() {
    for is_told in [true, false] {
        let (folder, _store, _writer, mut second) = two_writers();
        let read = second.read(|moment| {
            let failed = read_a_cut_log(&folder, moment);
            assert!(failed.as_ref().is_err_and(is_io_error), "{failed:?}");
            if is_told { failed } else { Ok(()) }
        });
        assert!(read.is_err());
        assert!(!is_marked(&mut second), "told: {is_told}");
        assert_eq!(second.read(|moment| notes_of(moment)).unwrap(), ["one"]);
    }
}

/// Lets the store become no larger, and then needs more. The error is that of SQLite, of which the store has not heard yet.
pub(super) fn insert_with_no_room(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    let pages: i64 = transaction.pragma_query_value(None, "page_count", |row| row.get(0))?;
    transaction.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
    transaction.execute_batch("INSERT INTO base_note (words) VALUES (hex(zeroblob(30000)))")
}

#[test]
fn a_full_disk_keeps_its_connection() {
    let (folder, _store, _writer, mut second) = two_writers();
    let full = second.change(|change| Ok(insert_with_no_room(change)?));
    assert_eq!(full, Err(ChangeError::NotStored(StoreError::Full)));
    assert!(is_marked(&mut second));
    write(&mut second, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

// The connection after that.

/// A change that ends the connection of `writer`.
fn end(folder: &Folder, writer: &mut Writer) {
    let changed = writer.change(|transaction| read_a_cut_log(folder, transaction));
    assert!(matches!(changed, Err(ChangeError::NotStored(_))));
}

#[test]
fn a_connection_that_cannot_be_opened_again_is_refused_and_tried_after_a_second() {
    let (folder, _store, _writer, mut second) = two_writers();
    end(&folder, &mut second);
    let process = other(&folder, "ALTER TABLE base_note ADD COLUMN more TEXT");
    let since = Wait::of(PATIENCE);
    let is_other = StoreError::NotOpen(Box::new(StoreError::OtherShape("base_note")));
    let refused = second.change(|_| -> Result<(), StoreError> { panic!("it was let in") });
    assert_eq!(refused, Err(ChangeError::NotStored(is_other.clone())));
    assert_eq!(second.read(|moment| notes_of(moment)), Err(is_other));
    process
        .execute_batch("ALTER TABLE base_note DROP COLUMN more")
        .unwrap();
    // SQLite writes the statement of the table anew, so the shape has to be put back by its letters.
    let written = "PRAGMA writable_schema = ON; UPDATE sqlite_schema SET sql = ";
    process
        .execute_batch(&format!(
            "{written}'{}' WHERE name = 'base_note'; PRAGMA writable_schema = RESET",
            TABLE.replace('\'', "''")
        ))
        .unwrap();
    wait_until("it is open again", || write(&mut second, "two").is_ok());
    assert!(
        since.passed() >= Duration::from_secs(1),
        "{:?}",
        since.passed()
    );
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn a_table_that_is_gone_is_not_made_again_by_the_next_connection() {
    let (folder, _store, _writer, mut second) = two_writers();
    end(&folder, &mut second);
    drop(other(&folder, "DROP TABLE base_note"));
    let refused = write(&mut second, "two");
    let is_gone = StoreError::NotOpen(Box::new(StoreError::NoTable));
    assert_eq!(refused, Err(ChangeError::NotStored(is_gone)));
}

/// The settings of the one that a change makes after its first has ended, and that its commits ask for a checkpoint.
#[test]
fn the_next_connection_has_every_setting_of_the_first() {
    let (folder, store, _writer, mut second) = two_writers();
    end(&folder, &mut second);
    let is_set = second.read(|moment| {
        for (name, value) in [
            ("synchronous", 2),
            ("foreign_keys", 1),
            ("busy_timeout", 5000),
            ("wal_autocheckpoint", 0),
        ] {
            check(moment, name, value)?;
        }
        assert_guarded(moment);
        Ok::<_, StoreError>(())
    });
    assert_eq!(is_set, Ok(()));
    let (told, commits) = std::sync::mpsc::channel();
    store.0.checkpointer.seams.at_a_commit(move || {
        let _ = told.send(());
    });
    write(&mut second, "two").unwrap();
    assert_eq!(commits.try_recv(), Ok(()));
}

#[test]
fn each_try_to_open_a_connection_is_twice_as_far_from_the_one_before_up_to_a_minute() {
    let begin = super::super::wait::now();
    let time = Cell::new(begin);
    let now = || time.get();
    let mut reopening = Retry::default();
    let is_gone = Err(StoreError::NotOpen(Box::new(StoreError::Gone)));
    let mut tries: Vec<Instant> = Vec::new();
    // It is asked four times in a second.
    while time.get() < begin + Duration::from_secs(300) {
        let opened = reopening.open(now, || {
            tries.push(time.get());
            Err::<(), _>(StoreError::Gone)
        });
        assert_eq!(opened, is_gone);
        time.set(time.get() + PAUSE * 25);
    }
    let distances: Vec<_> = tries
        .windows(2)
        .map(|of| (of[1] - of[0]).as_secs())
        .collect();
    assert_eq!(distances, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    time.set(time.get() + LONG_AGO);
    assert_eq!(reopening.open(now, || Ok(7)), Ok(7));
    // After one that succeeded it begins again: at once, and then after a second.
    assert_eq!(
        reopening.open(now, || Err::<(), _>(StoreError::Gone)),
        is_gone
    );
    time.set(time.get() + Duration::from_secs(1));
    assert_eq!(reopening.open(now, || Ok(8)), Ok(8));
}

#[test]
fn a_pause_that_is_passed_over_lets_one_try_through_and_the_next_one_is_as_long_as_ever() {
    let begin = super::super::wait::now();
    let time = Cell::new(begin);
    let now = || time.get();
    let mut tries = 0;
    let mut reopening = Retry::default();
    // There is no pause yet, and nothing to pass over.
    reopening.pass_over_the_pause();
    let mut fails = |reopening: &mut Retry| {
        let opened = reopening.open(now, || {
            tries += 1;
            Err::<(), _>(StoreError::Gone)
        });
        assert_eq!(opened, Err(StoreError::NotOpen(Box::new(StoreError::Gone))));
        tries
    };
    assert_eq!([1, 2].map(|_| fails(&mut reopening)), [1, 1]);
    for expected in [2, 3] {
        reopening.pass_over_the_pause();
        assert_eq!(reopening.why(), Some(&StoreError::Gone));
        assert_eq!([1, 2].map(|_| fails(&mut reopening)), [expected; 2]);
    }
    // It was the third that failed, and the pause after that is four seconds.
    for (seconds, expected) in [(3, 3), (4, 4)] {
        time.set(begin + Duration::from_secs(seconds));
        assert_eq!(fails(&mut reopening), expected);
    }
}

/// The file is away for seven tries, so the pause after the last of them is a minute.
#[test]
fn a_writer_that_passes_over_the_pause_asks_the_disk_once_although_the_last_tries_have_failed() {
    let (folder, _store, _writer, mut second) = two_writers();
    end(&folder, &mut second);
    let is_gone = StoreError::NotOpen(Box::new(StoreError::Gone));
    let (here, away) = (folder.file(), folder.file().with_file_name("away"));
    fs::rename(&here, &away).unwrap();
    for _ in 0..7 {
        second.pass_over_the_pause();
        let read = second.read(|moment| notes_of(moment));
        assert_eq!(read, Err(is_gone.clone()));
    }
    fs::rename(&away, &here).unwrap();
    let refused = Err(ChangeError::NotStored(is_gone));
    assert_eq!(write(&mut second, "in the pause"), refused);
    second.pass_over_the_pause();
    write(&mut second, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

const LONG_AGO: Duration = Duration::from_secs(60);

// The last step.

/// Set for the run in which no file may grow beyond a limit.
const INSIDE: &str = "KELVA_FILES_MAY_NOT_GROW";

/// The log cannot take the last pages of a change. The system refuses to make a file longer than a limit, which only
/// holds for a process, so the test starts itself again in one with a low limit.
#[test]
fn a_change_whose_last_step_the_disk_fails_is_not_known_and_the_next_has_a_new_connection() {
    if env::var_os(INSIDE).is_some() {
        println!("inside");
        return the_log_may_not_grow();
    }
    // Without the first the system would stop the process. The unit is 512 bytes, or 1,024 in some shells.
    let limited = "trap '' XFSZ; ulimit -f 1000; exec \"$@\"";
    let output = Command::new("sh")
        .args(["-c", limited, "sh"])
        .arg(env::current_exe().unwrap())
        .args(["--exact", "--nocapture", "--test-threads=1"])
        .arg("store::tests::disk_errors::a_change_whose_last_step_the_disk_fails_is_not_known_and_the_next_has_a_new_connection")
        .env(INSIDE, "1")
        // What a run that measures coverage writes is longer than the limit. Without the variable it would write
        // that into the crate's folder.
        .env("LLVM_PROFILE_FILE", "/dev/null")
        .output()
        .unwrap();
    let said = [output.stdout, output.stderr].concat();
    let said = String::from_utf8_lossy(&said);
    assert!(output.status.success() && said.contains("inside"), "{said}");
}

fn the_log_may_not_grow() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut stored = 0;
    let says = || store.0.checkpointer.bytes.into_the_log.total().to_string();
    let failed = loop {
        mark(&mut writer);
        assert!(says().ends_with(" counted"), "{}", says());
        match write(&mut writer, "small") {
            Ok(()) => stored += 1,
            Err(error) => break error,
        }
        assert!(stored < 1_000, "the log grows without a limit");
    };
    // The change is one page of the table and one of the index, and none is written before the last step.
    assert!(
        matches!(&failed, ChangeError::NotKnown(error) if is_io_error(error)),
        "{failed:?}"
    );
    assert!(stored > 10, "{stored}");
    // Some of its pages can be in the log all the same.
    assert!(says().ends_with(" estimated"), "{}", says());
    assert!(!is_marked(&mut writer));
    // The same in the middle of a change, which writes what does not fit into the memory of the connection.
    mark(&mut writer);
    let large = writer.change(|transaction| insert(transaction, &"long ".repeat(4_000_000)));
    assert!(
        matches!(&large, Err(ChangeError::NotStored(error)) if is_io_error(error)),
        "{large:?}"
    );
    assert!(!is_marked(&mut writer));
    // Room again: the next change begins the log anew.
    drop(other(&folder, "PRAGMA wal_checkpoint(PASSIVE)"));
    write(&mut writer, "after it").unwrap();
    assert_eq!(notes(&folder).len(), stored + 1);
}
