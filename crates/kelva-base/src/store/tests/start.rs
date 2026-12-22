//! That no start has the number of another one, whatever happened to the start before it or to the file.

use super::super::start::{NotRaised, SHAPE, raise};
use super::*;

/// The writer of a node that starts, and its store.
fn starting(folder: &Folder) -> (Store, Writer) {
    let store = Store::open(&folder.file()).unwrap();
    let writer = store.writer(&[SHAPE, NOTES]).unwrap();
    (store, writer)
}

/// Starts a node and stops it. Gives the number of the start.
fn start(folder: &Folder) -> Result<u64, ChangeError<NotRaised>> {
    let (_store, mut writer) = starting(folder);
    writer.change(raise)
}

/// The numbers that are in the table.
fn numbers(folder: &Folder) -> Vec<i64> {
    let reader = open_to_read(&folder.file(), &[SHAPE]).unwrap();
    let mut numbers = reader
        .prepare("SELECT start FROM base_start ORDER BY start")
        .unwrap();
    let numbers = numbers.query_map([], |row| row.get(0)).unwrap();
    numbers.map(Result::unwrap).collect()
}

/// A store whose last start had the number 3, after somebody did this to it.
fn after(does: &str) -> Folder {
    let folder = Folder::new();
    for expected in 1..=3 {
        assert_eq!(start(&folder), Ok(expected));
    }
    drop(other(&folder, does));
    folder
}

#[test]
fn each_start_has_the_next_number_and_the_first_has_1() {
    let folder = Folder::new();
    for expected in 1..=5 {
        assert_eq!(start(&folder), Ok(expected));
    }
    assert_eq!(numbers(&folder), [1, 2, 3, 4, 5]);
}

#[test]
fn a_start_after_a_kill_has_a_higher_number_than_the_one_that_was_killed() {
    let folder = Folder::new();
    // Killed when the table was there and no start was counted.
    let (store, writer) = starting(&folder);
    let mut left = folder.as_after_a_kill();
    drop((store, writer));
    for expected in 1..=3 {
        let (_store, mut writer) = starting(&left);
        assert_eq!(writer.change(raise), Ok(expected));
        // Killed when it was counted and had written nothing with its number.
        let next = left.as_after_a_kill();
        drop(writer);
        left = next;
    }
    assert_eq!(numbers(&left), [1, 2, 3]);
}

/// Each of these gives the start up after the counter was raised.
#[test]
fn a_number_of_a_change_that_is_not_stored_is_free_for_the_next_start() {
    let full = |transaction: &Transaction<'_>| -> Result<(), StoreError> {
        let pages: i64 = transaction.pragma_query_value(None, "page_count", |row| row.get(0))?;
        transaction.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
        insert(transaction, &"long ".repeat(10_000))
    };
    type GivesUp = fn(&Transaction<'_>) -> Result<(), StoreError>;
    let cases: [(GivesUp, StoreError); 2] = [
        (full, StoreError::Full),
        (|_| Err(StoreError::NoTable), StoreError::NoTable),
    ];
    for (gives_up, error) in cases {
        let folder = after("");
        let (store, mut writer) = starting(&folder);
        let changed = writer.change(|change| {
            assert_eq!(raise(change), Ok(4));
            Ok::<_, NotRaised>(gives_up(change)?)
        });
        assert_eq!(
            changed,
            Err(ChangeError::NotStored(NotRaised::Store(error)))
        );
        assert_eq!(numbers(&folder.as_after_a_kill()), [1, 2, 3]);
        drop((store, writer));
        assert_eq!(start(&folder), Ok(4));
    }
}

/// The same answer, and the number is on the disk once and once it is not. So whoever ran with it could share it
/// with the next start.
#[test]
fn a_number_of_which_nobody_knows_can_be_given_again() {
    for is_there in [true, false] {
        let folder = Folder::new();
        assert_eq!(start(&folder), Ok(1));
        let (_store, mut writer) = starting(&folder);
        let away = folder.0.join("away");
        let changed = writer.change(|change| {
            let number = raise(change)?;
            fs::rename(folder.log(), &away).map_err(StoreError::from)?;
            Ok::<_, NotRaised>(number)
        });
        assert_eq!(changed, Err(ChangeError::NotKnown(StoreError::Gone)));
        if is_there {
            fs::rename(away, folder.log()).unwrap();
        }
        let next = start(&folder.as_after_a_kill());
        assert_eq!(next, Ok(if is_there { 3 } else { 2 }));
    }
}

/// What a start is to be known by goes into the change that counts it.
#[test]
fn what_is_written_with_a_number_is_stored_with_it_or_not_at_all() {
    let folder = Folder::new();
    for fails in [true, false] {
        let (_store, mut writer) = starting(&folder);
        let changed = writer.change(|change| {
            let number = raise(change)?;
            insert(change, &format!("start {number}"))?;
            if fails {
                return Err(NotRaised::NoNumberLeft);
            }
            Ok(number)
        });
        assert_eq!(changed.is_err(), fails);
    }
    assert_eq!(numbers(&folder), [1]);
    assert_eq!(notes(&folder), ["start 1"]);
}

#[test]
fn a_number_never_comes_again_when_somebody_has_changed_the_rows() {
    for (what, does, next) in [
        (
            "the last row is gone",
            "DELETE FROM base_start WHERE start = 3",
            4,
        ),
        ("no row is left", "DELETE FROM base_start", 4),
        (
            "another number",
            "UPDATE base_start SET start = 2000 WHERE start = 3",
            2001,
        ),
        ("SQLite's own row is gone", "DELETE FROM sqlite_sequence", 4),
        (
            "SQLite's own number is lower",
            "UPDATE sqlite_sequence SET seq = 1",
            4,
        ),
        (
            "SQLite's own number is below 0",
            "UPDATE sqlite_sequence SET seq = -9",
            4,
        ),
        (
            "SQLite's own number is empty",
            "UPDATE sqlite_sequence SET seq = NULL",
            4,
        ),
        (
            "SQLite's own number is higher",
            "UPDATE sqlite_sequence SET seq = 70",
            71,
        ),
        (
            "two of SQLite's own rows",
            "INSERT INTO sqlite_sequence VALUES ('base_start', 90)",
            91,
        ),
        (
            "a row below 0",
            "PRAGMA ignore_check_constraints = ON; UPDATE base_start SET start = start - 9; \
             DELETE FROM sqlite_sequence; INSERT INTO base_start VALUES (6)",
            7,
        ),
    ] {
        let folder = after(does);
        assert_eq!(start(&folder), Ok(next), "{what}");
        assert_eq!(start(&folder), Ok(next + 1), "{what}");
    }
}

/// The two limits of the counter: the store is all that remembers the numbers.
#[test]
fn a_number_comes_again_from_a_copy_of_the_store_and_when_all_the_numbers_are_deleted() {
    let folder = after("");
    let copy = folder.as_after_a_kill();
    assert_eq!((start(&folder), start(&copy)), (Ok(4), Ok(4)));

    let folder = after("DELETE FROM base_start; DELETE FROM sqlite_sequence");
    assert_eq!(start(&folder), Ok(1));
}

#[test]
fn a_last_number_that_is_no_number_or_the_highest_one_refuses_the_start_and_changes_nothing() {
    let highest = i64::MAX;
    for does in [
        format!("UPDATE base_start SET start = {highest} WHERE start = 3"),
        format!("UPDATE sqlite_sequence SET seq = {highest}"),
        "UPDATE sqlite_sequence SET seq = 'three'".to_owned(),
        "UPDATE sqlite_sequence SET seq = 3.5".to_owned(),
        "UPDATE sqlite_sequence SET seq = x'03'".to_owned(),
    ] {
        let folder = after(&does);
        let before = folder.files();
        for _ in 0..2 {
            let refused = start(&folder);
            let is_right = match &refused {
                Err(ChangeError::NotStored(NotRaised::NoNumberLeft)) => {
                    does.contains(&highest.to_string())
                }
                Err(ChangeError::NotStored(NotRaised::Store(StoreError::Sqlite(_)))) => {
                    !does.contains(&highest.to_string())
                }
                _ => false,
            };
            assert!(is_right, "{does}: {refused:?}");
            // They go into the log, and are for a person.
            let words = refused.unwrap_err().to_string();
            for of_the_statement in ["SELECT", "sqlite_sequence", "\n"] {
                assert!(!words.contains(of_the_statement), "{does}: {words}");
            }
            assert!(folder.files() == before, "the file changed: {does}");
        }
    }
}

#[test]
fn the_last_number_that_the_store_can_hold_is_given_once() {
    let highest = i64::MAX;
    let folder = after(&format!("UPDATE sqlite_sequence SET seq = {highest} - 1"));
    assert_eq!(start(&folder), Ok(highest.unsigned_abs()));
    let refused = Err(ChangeError::NotStored(NotRaised::NoNumberLeft));
    assert_eq!(start(&folder), refused);
}

#[test]
fn whoever_only_reads_makes_no_counter_and_raises_none() {
    let folder = Folder::new();
    drop(open(&folder));
    let missing = open_to_read(&folder.file(), &[SHAPE]).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    assert_eq!(start(&folder), Ok(1));
    let before = folder.files();
    let mut reader = open_to_read(&folder.file(), &[SHAPE]).unwrap();
    let refused = raise(&reader.transaction().unwrap());
    assert_eq!(refused, Err(NotRaised::Store(StoreError::ReadOnly)));
    drop(reader);
    assert!(folder.files() == before);
    assert_eq!(start(&folder), Ok(2));
}

#[test]
fn a_counter_of_another_shape_is_refused_by_its_name_and_not_raised() {
    let folder = after("ALTER TABLE base_start ADD COLUMN note TEXT");
    let before = folder.files();
    let store = Store::open(&folder.file()).unwrap();
    let altered = Err(StoreError::OtherShape("base_start"));
    assert_eq!(store.check(&[SHAPE]), altered);
    assert_eq!(store.writer(&[SHAPE]).map(drop), altered);
    drop(store);
    assert!(folder.files() == before);
}

#[test]
fn the_two_reasons_do_not_sound_the_same() {
    let store = NotRaised::from(StoreError::Full);
    assert_eq!(store.to_string(), StoreError::Full.to_string());
    let highest = NotRaised::NoNumberLeft.to_string();
    assert!(highest.contains("start counter"), "{highest}");
}
