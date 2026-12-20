//! What a change may be believed.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

/// Every statement of `writer` gives up at once when another connection writes.
fn never_wait(writer: &mut Writer) {
    let waits = writer.read(|moment| Ok::<_, StoreError>(moment.busy_timeout(Duration::ZERO)?));
    waits.unwrap();
}

#[test]
fn a_change_that_counts_as_stored_is_there_after_a_kill() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let number = writer.change(|transaction| {
        insert(transaction, "one")?;
        insert(transaction, "two")?;
        Ok::<_, StoreError>(transaction.last_insert_rowid())
    });
    assert_eq!(number, Ok(2));
    let left = folder.as_after_a_kill();
    assert_eq!(notes(&left), ["one", "two"]);
    let (_store, mut writer) = open(&left);
    write(&mut writer, "three").unwrap();
    assert_eq!(notes(&left), ["one", "two", "three"]);
}

#[test]
fn a_change_that_its_closure_gives_up_is_not_stored_in_part() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let changed = writer.change(|transaction| {
        insert(transaction, "half")?;
        // A word that is refused by the table.
        insert(transaction, "")
    });
    assert!(
        matches!(&changed, Err(ChangeError::NotStored(StoreError::Sqlite(text))) if text.contains("CHECK")),
        "{changed:?}"
    );
    let died = catch_unwind(AssertUnwindSafe(|| {
        writer.change(|transaction| -> Result<(), StoreError> {
            insert(transaction, "half")?;
            panic!("a defect");
        })
    }));
    assert!(died.is_err());
    write(&mut writer, "whole").unwrap();
    assert_eq!(notes(&folder), ["whole"]);
}

#[test]
fn a_change_that_another_connection_keeps_out_is_not_stored() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    never_wait(&mut writer);
    let lock = other(&folder, "BEGIN IMMEDIATE");
    let changed = write(&mut writer, "one");
    assert_eq!(changed, Err(ChangeError::NotStored(StoreError::Busy)));
    lock.execute_batch("ROLLBACK").unwrap();
    write(&mut writer, "two").unwrap();
    assert_eq!(notes(&folder), ["two"]);
}

/// With the kind of transaction that SQLite begins by itself the other one gets in between, and this one is
/// "busy" at once, however long it may wait.
#[test]
fn what_a_change_reads_stays_so_until_it_has_written() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let other = other(&folder, "");
    other.busy_timeout(Duration::ZERO).unwrap();
    let changed = writer.change(|transaction| {
        assert_eq!(notes_of(transaction)?, [""; 0]);
        assert_eq!(insert(&other, "between"), Err(StoreError::Busy));
        insert(transaction, "one")
    });
    assert_eq!(changed, Ok(()));
    assert_eq!(notes(&folder), ["one"]);
}

#[test]
fn a_change_that_the_disk_has_no_room_for_is_not_stored() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let full = writer.change(fill_the_disk);
    assert_eq!(full, Err(ChangeError::NotStored(StoreError::Full)));
    assert_eq!(notes(&folder), [""; 0]);
}

/// What a closure can do that ends its transaction, with `one` written before that and `two` after it, and
/// the error of the change or the reading. Without one the closure has swallowed it.
type Ends = (
    &'static str,
    fn(&Transaction<'_>) -> Result<(), StoreError>,
    Option<StoreError>,
);

const ENDS: [Ends; 7] = [
    (
        "the disk is full",
        |transaction| {
            let full = fill_the_disk(transaction);
            assert!(insert(transaction, "two").is_err());
            full
        },
        Some(StoreError::Full),
    ),
    (
        "the disk is full and nobody says so",
        |transaction| {
            assert_eq!(fill_the_disk(transaction), Err(StoreError::Full));
            assert!(insert(transaction, "two").is_err());
            Ok(())
        },
        None,
    ),
    (
        "a row that is there already",
        |transaction| {
            let again = "INSERT OR ROLLBACK INTO base_note VALUES (1, 'again')";
            assert!(transaction.execute_batch(again).is_err());
            assert!(insert(transaction, "two").is_err());
            Err(StoreError::NoTable)
        },
        Some(StoreError::NoTable),
    ),
    (
        "a commit",
        |transaction| {
            assert!(transaction.execute_batch("COMMIT").is_err());
            assert!(insert(transaction, "two").is_err());
            Err(StoreError::NoTable)
        },
        Some(StoreError::NoTable),
    ),
    (
        "a commit and nobody says so",
        |transaction| {
            assert!(transaction.execute_batch("COMMIT").is_err());
            Ok(())
        },
        None,
    ),
    (
        "another transaction",
        |transaction| {
            transaction.execute_batch("ROLLBACK; BEGIN")?;
            insert(transaction, "two")
        },
        None,
    ),
    (
        "another transaction that is committed",
        |transaction| {
            transaction.execute_batch("ROLLBACK; BEGIN")?;
            insert(transaction, "two")?;
            assert!(transaction.execute_batch("COMMIT").is_err());
            Ok(())
        },
        None,
    ),
];

fn fill_the_disk(transaction: &Transaction<'_>) -> Result<(), StoreError> {
    let pages: i64 = transaction.pragma_query_value(None, "page_count", |row| row.get(0))?;
    transaction.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
    insert(transaction, &"long ".repeat(10_000))
}

fn ended() -> StoreError {
    StoreError::Sqlite("the transaction ended before everything in it was done".to_owned())
}

/// What a reading commits is not stored, and the next change is.
fn assert_stores_only_changes(writer: &mut Writer, next: &str) {
    let read = writer.read(|moment| {
        insert(moment, "by a reading")?;
        assert!(moment.execute_batch("COMMIT").is_err());
        assert!(insert(moment, "after a reading").is_err());
        Ok(())
    });
    assert_eq!(read, Err(ended()));
    assert_eq!(write(writer, next), Ok(()));
}

#[test]
fn when_the_transaction_ends_inside_a_change_nothing_of_the_change_is_stored() {
    for (what, ends, error) in ENDS {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        write(&mut writer, "before").unwrap();
        let changed = writer.change(|transaction| {
            insert(transaction, "one")?;
            ends(transaction)
        });
        let error = error.unwrap_or_else(ended);
        assert_eq!(changed, Err(ChangeError::NotStored(error)), "{what}");
        assert_eq!(notes(&folder.as_after_a_kill()), ["before"], "{what}");
        assert_stores_only_changes(&mut writer, "next");
        assert_eq!(notes(&folder), ["before", "next"], "{what}");
    }
}

#[test]
fn when_the_transaction_ends_inside_a_reading_nothing_that_it_wrote_is_stored() {
    for (what, ends, error) in ENDS {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        write(&mut writer, "before").unwrap();
        let read = writer.read(|moment| {
            insert(moment, "one")?;
            ends(moment)
        });
        assert_eq!(read, Err(error.unwrap_or_else(ended)), "{what}");
        assert_eq!(notes(&folder.as_after_a_kill()), ["before"], "{what}");
        assert_stores_only_changes(&mut writer, "next");
        assert_eq!(notes(&folder), ["before", "next"], "{what}");
    }
}

#[test]
fn a_defect_after_the_transaction_has_ended_stores_nothing_either() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    for ends in ["SELECT 1", "COMMIT", "ROLLBACK", "ROLLBACK; BEGIN"] {
        let died = catch_unwind(AssertUnwindSafe(|| {
            writer.change(|transaction| -> Result<(), StoreError> {
                insert(transaction, "one")?;
                let _ = transaction.execute_batch(ends);
                let _ = insert(transaction, "two");
                panic!("a defect");
            })
        }));
        assert!(died.is_err());
        assert_eq!(notes(&folder), [""; 0], "{ends}");
    }
    assert_stores_only_changes(&mut writer, "next");
    assert_eq!(notes(&folder), ["next"]);
}

/// SQLite takes back a single statement or a savepoint and goes on with the transaction.
#[test]
fn an_error_that_a_change_gets_over_does_not_end_it() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let changed = writer.change(|transaction| {
        insert(transaction, "one")?;
        assert!(insert(transaction, "").is_err());
        transaction.execute_batch("SAVEPOINT half")?;
        insert(transaction, "half")?;
        transaction.execute_batch("ROLLBACK TO half; RELEASE half")?;
        insert(transaction, "two")
    });
    assert_eq!(changed, Ok(()));
    assert_eq!(notes(&folder), ["one", "two"]);
}

/// The same answer, and once the change is there after a kill and once it is not.
#[test]
fn a_change_of_which_nobody_knows_can_be_there_and_can_be_lost() {
    for is_there in [true, false] {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        // So that the table is there without the log.
        drop(other(&folder, "PRAGMA wal_checkpoint(PASSIVE)"));
        let away = folder.0.join("away");
        let changed = writer.change(|transaction| {
            insert(transaction, "one")?;
            Ok::<_, StoreError>(fs::rename(folder.log(), &away)?)
        });
        assert_eq!(changed, Err(ChangeError::NotKnown(StoreError::Gone)));
        // A reading finds it in both cases.
        assert_eq!(writer.read(|moment| notes_of(moment)).unwrap(), ["one"]);
        if is_there {
            fs::rename(away, folder.log()).unwrap();
        }
        let left = notes(&folder.as_after_a_kill());
        assert_eq!(left.len(), usize::from(is_there));
    }
}

#[test]
fn a_change_whose_last_step_fails_does_not_stand_in_the_way_of_the_next() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let points_nowhere = "\
        CREATE TEMP TABLE one (x INTEGER PRIMARY KEY); \
        CREATE TEMP TABLE two (x REFERENCES one (x) DEFERRABLE INITIALLY DEFERRED); \
        INSERT INTO two VALUES (7)";
    // SQLite leaves the transaction open then.
    let changed = writer.change(|transaction| {
        insert(transaction, "one")?;
        Ok::<_, StoreError>(transaction.execute_batch(points_nowhere)?)
    });
    assert!(matches!(changed, Err(ChangeError::NotKnown(_))));
    assert_stores_only_changes(&mut writer, "two");
    assert_eq!(notes(&folder), ["two"]);
}

#[test]
fn a_reading_is_of_one_moment_and_keeps_nothing_that_it_writes() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    write(&mut writer, "one").unwrap();
    let other = other(&folder, "");
    let found = writer.read(|moment| {
        let before = notes_of(moment)?;
        insert(&other, "two")?;
        assert_eq!(notes_of(moment)?, before);
        Ok::<_, StoreError>(before)
    });
    assert_eq!(found.unwrap(), ["one"]);
    let wrote = writer.read(|moment| insert(moment, "three"));
    assert_eq!(wrote, Err(StoreError::ReadOnly));
    let own = writer.read(|_| Err::<(), _>(StoreError::NoTable));
    assert_eq!(own, Err(StoreError::NoTable));
    // After this every statement would see another moment.
    let ends = writer.read(|moment| Ok::<_, StoreError>(moment.execute_batch("COMMIT")?));
    assert_eq!(ends, Err(ended()));
    write(&mut writer, "four").unwrap();
    assert_eq!(notes(&folder), ["one", "two", "four"]);
}

#[test]
fn the_two_errors_of_a_change_do_not_sound_the_same() {
    let not_stored = ChangeError::NotStored(StoreError::Busy).to_string();
    let not_known = ChangeError::<StoreError>::NotKnown(StoreError::Busy).to_string();
    assert_ne!(not_stored, not_known);
    for words in [not_stored, not_known] {
        assert!(words.ends_with(&StoreError::Busy.to_string()), "{words}");
    }
}
