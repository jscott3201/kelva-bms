//! What somebody does to the files while a store is open. SQLite itself says of none of it that anything is
//! wrong: a change counts as committed, and the next start does not find it.

use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

const GONE: Result<(), ChangeError<StoreError>> = Err(ChangeError::NotStored(StoreError::Gone));

type Does = fn(&Folder);

/// Each way in which a file can be gone.
const WAYS: [(&str, Does); 9] = [
    ("database deleted", |folder| remove(&folder.file())),
    ("log deleted", |folder| remove(&folder.log())),
    ("index deleted", |folder| remove(&folder.index())),
    ("all deleted", |folder| {
        for path in [folder.file(), folder.log(), folder.index()] {
            remove(&path);
        }
    }),
    ("database replaced", |folder| replace(&folder.file())),
    ("log replaced", |folder| replace(&folder.log())),
    ("index replaced", |folder| replace(&folder.index())),
    ("folder moved", |folder| {
        let away = folder.0.with_extension("away");
        fs::rename(&folder.0, &away).unwrap();
        fs::create_dir(&folder.0).unwrap();
        fs::remove_dir_all(away).unwrap();
    }),
    ("folder replaced by a file", |folder| {
        fs::remove_dir_all(&folder.0).unwrap();
        fs::write(&folder.0, "").unwrap();
    }),
];

fn remove(path: &Path) {
    fs::remove_file(path).unwrap();
}

/// Puts a file with the same bytes in the place of the one at `path`.
fn replace(path: &Path) {
    let copy = path.with_extension("copy");
    fs::copy(path, &copy).unwrap();
    fs::rename(copy, path).unwrap();
}

#[test]
fn when_a_file_is_gone_or_replaced_nothing_more_is_changed_and_nobody_gets_in() {
    for (what, happens) in WAYS {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        write(&mut writer, "before").unwrap();
        assert!(writer.has_its_files(), "{what}");
        happens(&folder);
        assert!(!writer.has_its_files(), "{what}");
        let there = || [folder.file(), folder.log(), folder.index()].map(|path| path.exists());
        let before = there();
        let changed = writer.change(|_| -> Result<(), StoreError> { panic!("{what}") });
        assert_eq!(changed, GONE, "{what}");
        for refused in [
            store.writer(&[NOTES]).map(drop),
            store.writer(&[LETTERS]).map(drop),
            Store::open(&folder.file()).map(drop),
        ] {
            assert_eq!(refused, Err(StoreError::Gone), "{what}");
        }
        // Above all no new log, into which the next one would write.
        assert_eq!(there(), before, "{what}");
        // What this connection has it can still say.
        assert_eq!(writer.read(|moment| notes_of(moment)).unwrap(), ["before"]);
        let _ = fs::remove_file(&folder.0);
    }
}

#[test]
fn when_a_file_goes_during_a_change_nobody_knows_whether_it_is_stored() {
    for (what, happens) in WAYS {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        let changed = writer.change(|transaction| {
            insert(transaction, "during")?;
            happens(&folder);
            Ok::<_, StoreError>(())
        });
        let unknown = Err(ChangeError::NotKnown(StoreError::Gone));
        assert_eq!(changed, unknown, "{what}");
        assert_eq!(write(&mut writer, "after"), GONE, "{what}");
        let _ = fs::remove_file(&folder.0);
    }
}

#[test]
fn files_that_come_back_are_the_same_files() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "before").unwrap();
    for path in [folder.file(), folder.log(), folder.index()] {
        let away = path.with_extension("away");
        fs::rename(&path, &away).unwrap();
        assert_eq!(write(&mut writer, "away"), GONE);
        fs::rename(&away, &path).unwrap();
        assert!(writer.has_its_files());
    }
    write(&mut writer, "after").unwrap();
    write(&mut store.writer(&[NOTES]).unwrap(), "also").unwrap();
    assert_eq!(notes(&folder), ["before", "after", "also"]);
}

/// A node that did not end, or a tool that somebody left open, still has the log that was deleted. Its index
/// counts pages that are not in the new one, and what a new node stored would go behind that gap.
#[test]
fn a_start_beside_a_process_that_still_has_the_lost_log_is_refused() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    let other = other(&folder, "PRAGMA wal_checkpoint(PASSIVE)");
    assert_eq!(notes_of(&other).unwrap(), ["one"]);
    drop((store, writer));
    // With its log at the path it is in nobody's way.
    let (store, mut writer) = open(&folder);
    write(&mut writer, "two").unwrap();
    other
        .execute_batch("PRAGMA wal_checkpoint(PASSIVE)")
        .unwrap();
    drop((store, writer));

    let log = fs::read(folder.log()).unwrap();
    remove(&folder.log());
    // None at all, an empty one that the start before left there, and the beginning of one.
    for length in [None, Some(0), Some(32), Some(1000)] {
        if let Some(length) = length {
            fs::write(folder.log(), &log[..length]).unwrap();
        }
        let refused = Store::open(&folder.file()).map(drop);
        assert_eq!(refused, Err(StoreError::Gone), "{length:?}");
    }
    drop(other);
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "three").unwrap();
    let left = folder.as_after_a_kill();
    assert_eq!(notes(&left), ["one", "two", "three"]);
}

/// SQLite makes the log with the rights of the database, also for a reader. So it can be one that nobody may
/// write to when the database itself is in order again, and then every change would fail.
#[test]
fn a_file_whose_log_may_not_be_written_to_is_refused_at_open() {
    let folder = Folder::new();
    drop(open(&folder));
    let allow = |path: &Path, rights| {
        fs::set_permissions(path, Permissions::from_mode(rights)).unwrap();
    };
    allow(&folder.file(), 0o444);
    if fs::File::options().write(true).open(folder.file()).is_ok() {
        // This user may write to anything.
        return;
    }
    let refused = Err(StoreError::ReadOnly);
    assert_eq!(Store::open(&folder.file()).map(drop), refused);
    assert!(notes(&folder).is_empty());
    allow(&folder.file(), 0o644);
    assert_eq!(Store::open(&folder.file()).map(drop), refused);
    for path in [folder.log(), folder.index()] {
        allow(&path, 0o644);
    }
    write(&mut open(&folder).1, "one").unwrap();
    assert_eq!(notes(&folder), ["one"]);
}

/// SQLite writes a log from its beginning again and leaves the rest, or cuts it off. Both are in order.
#[test]
fn a_start_beside_a_process_whose_log_was_emptied_is_not_refused() {
    let folder = Folder::new();
    let process = other(&folder, &the_nodes());
    for empties in ["RESTART", "TRUNCATE"] {
        let (store, mut writer) = open(&folder);
        for _ in 0..5 {
            write(&mut writer, "one").unwrap();
        }
        let empties = format!("PRAGMA wal_checkpoint({empties})");
        process.execute_batch(&empties).unwrap();
        drop((store, writer));
        drop(open(&folder));
        write(&mut open(&folder).1, "two").unwrap();
        drop(open(&folder));
    }
    assert_eq!(notes(&folder).len(), 12);
}

/// The files of a store stay the same whatever the others do, so that a whole day of other crates' work does
/// not look like a loss.
#[test]
fn the_files_stay_while_other_connections_come_write_and_go() {
    let folder = Folder::new();
    // The first one ever, and one that finds a file that was closed in order.
    for _ in 0..2 {
        let (store, mut writer) = open(&folder);
        for _ in 0..3 {
            let mut crates = store.writer(&[NOTES]).unwrap();
            write(&mut crates, "of a crate").unwrap();
            drop(crates);
            let process = other(&folder, "PRAGMA wal_checkpoint(TRUNCATE)");
            insert(&process, "of a process").unwrap();
            drop(process);
            assert_eq!(notes(&folder).len() % 3, 2);
            write(&mut writer, "own").unwrap();
        }
        // Also while no writer is there.
        drop(writer);
        write(&mut store.writer(&[NOTES]).unwrap(), "late").unwrap();
        store
            .writer(&[NOTES])
            .unwrap()
            .change(|transaction| {
                let count = "DELETE FROM base_note WHERE words = 'late'";
                transaction.execute(count, []).map_err(StoreError::from)
            })
            .unwrap();
    }
    assert_eq!(notes(&folder).len(), 18);
}

/// The limit of it: a file is known by its number, and not by what is in it.
#[test]
fn a_file_that_is_written_over_is_not_noticed() {
    let folder = Folder::new();
    let (_store, writer) = open(&folder);
    fs::write(folder.file(), "something else").unwrap();
    assert!(writer.has_its_files());
}

// Links.

#[test]
fn a_link_to_the_file_is_followed_and_one_that_is_turned_is_noticed() {
    let (folder, real) = (Folder::new(), Folder::new());
    // Nothing is there yet. The store makes the file where the link points to.
    symlink(real.file(), folder.file()).unwrap();
    // Left from before the link. It belongs to nobody.
    fs::write(folder.log(), "left over").unwrap();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    drop((store, writer));
    assert_eq!(notes(&real), ["one"]);

    let (store, mut writer) = open(&folder);
    let away = real.log().with_extension("away");
    fs::rename(real.log(), &away).unwrap();
    assert_eq!(write(&mut writer, "without the log"), GONE);
    // By the name of the file itself as well.
    assert_eq!(Store::open(&real.file()).map(drop), Err(StoreError::Gone));
    fs::rename(away, real.log()).unwrap();
    write(&mut writer, "two").unwrap();

    let another = Folder::new();
    drop(open(&another));
    remove(&folder.file());
    symlink(another.file(), folder.file()).unwrap();
    assert_eq!(write(&mut writer, "turned"), GONE);
    assert_eq!(Store::open(&folder.file()).map(drop), Err(StoreError::Gone));
    drop((store, writer));
    assert_eq!(fs::read(folder.log()).unwrap(), b"left over");
    // After a start it is the other one.
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "three").unwrap();
    assert_eq!(notes(&real), ["one", "two"]);
    assert_eq!(notes(&another), ["three"]);
}

// While the store opens.

#[test]
fn a_file_that_is_replaced_right_after_it_was_opened_is_noticed() {
    for has_tables in [false, true] {
        let folder = Folder::new();
        if has_tables {
            drop(open(&folder));
        } else {
            fs::write(folder.file(), "").unwrap();
        }
        let number = number_at(&folder.file()).unwrap();
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
        let connection = connect(&folder.file(), flags).unwrap();
        replace(&folder.file());
        let bound = Shared::bind(connection, &folder.file(), number);
        assert_eq!(bound.map(drop), Err(StoreError::Gone));
    }
}

/// Opening waits for whoever writes, and a person may put a copy in its place meanwhile. Whether that is
/// before this store opens the file or after it depends on the machine, and it must not matter.
#[test]
fn what_a_store_takes_is_at_the_path_also_when_the_file_is_replaced_while_it_opens() {
    let folder = Folder::new();
    let copy = folder.0.join("copy.db");
    drop(Store::open(&copy).unwrap());
    // Without a log, so that the store has to wait to switch to it.
    let first = other(&folder, "BEGIN IMMEDIATE; CREATE TABLE customers (x)");
    thread::scope(|scope| {
        let opener = scope.spawn(|| Store::open(&folder.file()));
        thread::sleep(PAUSE * 5);
        fs::rename(&copy, folder.file()).unwrap();
        let _ = first.execute_batch("ROLLBACK");
        match opener.join().unwrap() {
            Ok(store) => {
                write(&mut store.writer(&[NOTES]).unwrap(), "one").unwrap();
                drop(store);
                assert_eq!(notes(&folder), ["one"]);
            }
            Err(error) => assert_eq!(error, StoreError::Gone),
        }
    });
}

// When it closes.

#[test]
fn an_orderly_stop_leaves_one_file_with_everything_in_it() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    // Whichever goes first.
    drop(store);
    assert!(folder.log().exists());
    drop(writer);
    let left = fs::read_dir(&folder.0).unwrap().count();
    assert_eq!(left, 1);
    assert_eq!(notes(&folder), ["one"]);
}

/// The old log does not belong to the database any more, in which somebody else has written since.
#[test]
fn a_store_without_its_log_does_no_harm_to_those_who_came_after_it() {
    for store_is_last in [false, true] {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        write(&mut writer, "one").unwrap();
        let process = other(&folder, "PRAGMA wal_checkpoint(PASSIVE)");
        drop(process);
        remove(&folder.log());
        let process = other(&folder, "");
        insert(&process, "two").unwrap();
        if store_is_last {
            drop(process);
            drop((store, writer));
        } else {
            drop((store, writer));
            drop(process);
        }
        let reader = open_to_read(&folder.file(), &[NOTES]).unwrap();
        let check = "PRAGMA integrity_check";
        let found: String = reader.query_row(check, [], |row| row.get(0)).unwrap();
        assert_eq!(found, "ok", "the store is last: {store_is_last}");
        assert_eq!(notes_of(&reader).unwrap(), ["one", "two"]);
    }
}

#[test]
fn an_orderly_stop_leaves_a_backup_alone_that_was_put_in_the_place_of_the_files() {
    for is_written_over in [false, true] {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        write(&mut writer, "in the database").unwrap();
        drop(other(&folder, "PRAGMA wal_checkpoint(TRUNCATE)"));
        write(&mut writer, "in the log").unwrap();
        let backup = folder.as_after_a_kill();
        write(&mut writer, "later").unwrap();
        if is_written_over {
            fs::write(folder.file(), fs::read(backup.file()).unwrap()).unwrap();
        } else {
            fs::rename(backup.file(), folder.file()).unwrap();
        }
        fs::rename(backup.log(), folder.log()).unwrap();
        drop((store, writer));
        assert_eq!(notes(&folder), ["in the database", "in the log"]);
    }
}

/// SQLite takes the log beside an empty file for one that belongs to nothing, and deletes it as soon as somebody opens the
/// file and reads. One byte, as `echo > node.db` leaves it, is nothing for it too. Here that log has the whole store.
#[test]
fn nobody_reads_a_file_that_was_emptied_so_its_log_stays_and_the_end_of_the_store_writes_all_of_it_back()
 {
    for nothing in ["", "\n"] {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        write(&mut writer, "before").unwrap();
        fs::write(folder.file(), nothing).unwrap();
        let log = fs::read(folder.log()).unwrap();
        let of_a_service = store.service_writer("notes", &[NOTES], SERVICE_LIMIT);
        for refused in [
            store.writer(&[NOTES]).map(drop),
            of_a_service.map(drop),
            open_to_read(&folder.file(), &[NOTES]).map(drop),
        ] {
            assert_eq!(refused, Err(StoreError::Gone), "{nothing:?}");
        }
        assert!(fs::read(folder.log()).unwrap() == log, "{nothing:?}");
        // The connections that were open go on.
        write(&mut writer, "after").unwrap();
        drop((store, writer));
        assert_eq!(notes(&folder), ["before", "after"], "{nothing:?}");
    }
    // Two bytes count as a page, and SQLite reads the log.
    let folder = Folder::new();
    let (store, _writer) = open(&folder);
    fs::write(folder.file(), "no").unwrap();
    store.writer(&[NOTES]).map(drop).unwrap();
}

/// Its thread opens a connection for the first one.
#[test]
fn a_checkpoint_of_a_file_that_was_emptied_fails_and_leaves_the_log() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    write(&mut writer, "before").unwrap();
    fs::write(folder.file(), "\n").unwrap();
    let log = fs::read(folder.log()).unwrap();
    checkpoint::fill_the_log(&mut writer);
    let failed = Some(StoreError::NotOpen(StoreError::Gone.into()));
    assert_eq!(checkpoint::ended(&store).failed, failed);
    assert!(fs::read(folder.log()).unwrap().starts_with(&log));
    drop((store, writer));
    let notes = notes(&folder);
    assert_eq!((&*notes[0], notes.len()), ("before", 1_101));
}
