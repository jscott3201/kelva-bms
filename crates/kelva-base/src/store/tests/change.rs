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
    let full = writer.change(|transaction| {
        let pages: i64 = transaction.pragma_query_value(None, "page_count", |row| row.get(0))?;
        transaction.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
        insert(transaction, &"long ".repeat(10_000))
    });
    assert_eq!(full, Err(ChangeError::NotStored(StoreError::Full)));
    assert_eq!(notes(&folder), [""; 0]);
}

/// The same error of the last step, and once the change is there and once it is not.
#[test]
fn when_the_last_step_fails_nobody_knows_whether_the_change_is_stored() {
    for is_there in [true, false] {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        let changed = writer.change(|transaction| {
            insert(transaction, "one")?;
            let ends = if is_there { "COMMIT" } else { "ROLLBACK" };
            Ok::<_, StoreError>(transaction.execute_batch(ends)?)
        });
        assert!(
            matches!(changed, Err(ChangeError::NotKnown(StoreError::Sqlite(_)))),
            "{changed:?}"
        );
        assert_eq!(notes(&folder).len(), usize::from(is_there));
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
    write(&mut writer, "two").unwrap();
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
