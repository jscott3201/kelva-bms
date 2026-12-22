//! The number of an entry, its change, and the one before it.

use std::sync::Barrier;
use std::thread;

use super::*;

#[test]
fn an_entry_and_its_change_are_stored_together_or_not_at_all() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    assert_eq!(store_both(&mut writer, "one"), Ok(1));
    let given_up = |after: fn(&Transaction<'_>) -> Result<(), StoreError>| {
        let entry = entry("given up");
        move |change: &Transaction<'_>| -> Result<u64, NotAppended> {
            note(change, "given up")?;
            let number = append(change, &entry)?;
            assert_eq!(number, 2);
            after(change)?;
            Ok(number)
        }
    };
    // The change fails after its entry, by its own error and by one of the disk.
    let changed = writer.change(given_up(|_| Err(StoreError::NoTable)));
    let expected = NotAppended::Store(StoreError::NoTable);
    assert_eq!(changed, Err(ChangeError::NotStored(expected)));
    let changed = writer.change(given_up(|change| {
        let pages: i64 = change.pragma_query_value(None, "page_count", |row| row.get(0))?;
        change.pragma_update_and_check(None, "max_page_count", pages, |_| Ok(()))?;
        note(change, &"long ".repeat(10_000))
    }));
    let expected = NotAppended::Store(StoreError::Full);
    assert_eq!(changed, Err(ChangeError::NotStored(expected)));
    assert_eq!(words(&folder.as_after_a_kill()), numbered(&["one"]));
    assert_eq!(notes(&folder.as_after_a_kill()), ["one"]);

    drop((_store, writer));
    let (_store, mut writer) = open(&folder);
    assert_eq!(store_both(&mut writer, "two"), Ok(2));
    assert_eq!(words(&folder), numbered(&["one", "two"]));
    assert_eq!(notes(&folder), ["one", "two"]);
}

/// Killed at each of three moments: when a change was going on, when it was stored, and after a stop.
#[test]
fn the_numbers_have_no_gap_and_no_repeat_across_kills_and_restarts() {
    let mut folder = Folder::new();
    for round in 0..4 {
        let (store, mut writer) = open(&folder);
        let first = 2 * round + 1;
        assert_eq!(store_both(&mut writer, "stored"), Ok(first));
        let entry = entry("going on");
        let mut left = None;
        let going_on = writer.change(|change| {
            append(change, &entry)?;
            left = Some(folder.as_after_a_kill());
            Err::<(), _>(NotAppended::LastIsDamaged)
        });
        assert!(going_on.is_err());
        drop((store, writer));
        folder = left.unwrap();

        let (store, mut writer) = open(&folder);
        assert_eq!(store_both(&mut writer, "after a kill"), Ok(first + 1));
        let left = folder.as_after_a_kill();
        drop((store, writer));
        if round % 2 == 0 {
            folder = left;
        }
    }
    let numbers: Vec<i64> = checked(&folder).into_iter().map(|(it, _)| it).collect();
    assert_eq!(numbers, (1..=8).collect::<Vec<_>>());
}

/// An hour back and a day ahead. The stamps say so, and the order does not change.
#[test]
fn a_clock_that_is_set_does_not_change_the_order_of_the_entries() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let (clock, stamps) = stamps();
    let hour = Duration::from_secs(3600);
    let start = UNIX_EPOCH + 100 * hour;
    for (number, civil) in (1..).zip([start, start - hour, start + 24 * hour, start]) {
        clock.advance(Duration::from_secs(1));
        clock.set_civil(civil);
        let entry = Entry::of(act(&stamps, json!(number))).unwrap();
        assert_eq!(writer.change(|change| append(change, &entry)), Ok(number));
    }
    let bodies: Vec<Json> = checked(&folder).into_iter().map(|(_, it)| it).collect();
    assert_eq!(bodies, [1, 2, 3, 4]);
    let times =
        "SELECT concat(at_utc_us / 3600000000, ' ', boot_ns / 1000000000) FROM base_journal";
    let times = ask(&folder, times);
    assert_eq!(times, ["100 1", "99 2", "124 3", "100 4"]);
}

/// Two crates of the node, each with a connection of its own. They begin each of their changes together, so that one
/// has to wait for the other every time.
#[test]
fn two_writers_at_the_same_time_make_one_chain() {
    const EACH: usize = 200;
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let together = Barrier::new(2);
    let write = |name: &str| {
        let mut writer = store.writer(&TABLES).unwrap();
        let store_one = |_| {
            together.wait();
            store_both(&mut writer, name).unwrap()
        };
        (0..EACH).map(store_one).collect::<Vec<u64>>()
    };
    let (one, other) = thread::scope(|threads| {
        let (one, other) = (
            threads.spawn(|| write("one")),
            threads.spawn(|| write("other")),
        );
        (one.join().unwrap(), other.join().unwrap())
    });
    let words = words(&folder);
    let of = |name: &str| -> Vec<u64> {
        let of_it = words.iter().filter(|(_, words)| words == name);
        of_it.map(|(number, _)| number.unsigned_abs()).collect()
    };
    assert_eq!((of("one"), of("other")), (one, other));
    let numbers = words.iter().map(|(number, _)| *number);
    assert!(numbers.eq(1..=400));
    for pair in words.chunks(2) {
        assert_ne!(pair[0].1, pair[1].1);
    }
}

/// The act happened in an earlier minute, and other entries were stored since.
#[test]
fn an_entry_that_is_stored_late_keeps_the_stamp_of_its_act() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let (clock, stamps) = stamps();
    let late = Entry::of(act(&stamps, json!("late"))).unwrap();
    clock.advance(Duration::from_secs(60));
    let in_time = Entry::of(act(&stamps, json!("in time"))).unwrap();
    assert_eq!(writer.change(|change| append(change, &in_time)), Ok(1));
    assert_eq!(writer.change(|change| append_late(change, &late)), Ok(2));
    checked(&folder);
    let stamps = "SELECT concat_ws(' ', at_utc_us, boot_ns, start, boot, recorded_late, clock_trusted) \
                  FROM base_journal ORDER BY sequence";
    let stamps = ask(&folder, stamps);
    let expected = [
        "160000000 60000000000 7 boot-1 0 0",
        "100000000 0 7 boot-1 1 0",
    ];
    assert_eq!(stamps, expected);
}

/// The disk has whatever somebody wrote there.
#[test]
fn nothing_is_appended_to_a_last_entry_that_has_no_hash_or_no_number_after_it() {
    let highest = i64::MAX;
    for (does, refused) in [
        (
            format!("UPDATE base_journal SET sequence = {highest} WHERE sequence = 2"),
            NotAppended::NoNumberLeft,
        ),
        (
            "UPDATE base_journal SET hash = x'0102' WHERE sequence = 2".to_owned(),
            NotAppended::LastIsDamaged,
        ),
        (
            "UPDATE base_journal SET hash = zeroblob(33) WHERE sequence = 2".to_owned(),
            NotAppended::LastIsDamaged,
        ),
    ] {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        for words in ["one", "two"] {
            store_both(&mut writer, words).unwrap();
        }
        drop((store, writer));
        drop(other(
            &folder,
            &format!("PRAGMA ignore_check_constraints = ON; {does}"),
        ));
        let (_store, mut writer) = open(&folder);
        for _ in 0..2 {
            let changed = store_both(&mut writer, "three");
            assert_eq!(
                changed,
                Err(ChangeError::NotStored(refused.clone())),
                "{does}"
            );
        }
        assert_eq!(notes(&folder), ["one", "two"], "{does}");
        let words = refused.to_string();
        assert!(words.contains("last entry of the node journal"), "{words}");
    }
}

/// Somebody alters a table while the node runs. It is named, and nothing is stored.
#[test]
fn a_table_that_was_altered_since_the_start_is_named() {
    for (table, column) in [
        ("base_journal", "hash"),
        ("base_journal", "reason"),
        ("base_journal_subject", "subject_kind"),
        ("base_service", "code"),
    ] {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        let does = format!("ALTER TABLE {table} RENAME COLUMN {column} TO other");
        drop(other(&folder, &does));
        let beside = Subject::of(id::<crate::id::kind::Point>(1));
        let entry = altered(|act| act.others = vec![beside]).unwrap();
        let changed = writer.change(|change| {
            NodeService::Node.id(change, id(1))?;
            append(change, &entry)
        });
        let expected = NotAppended::Store(StoreError::OtherShape(table));
        assert_eq!(changed, Err(ChangeError::NotStored(expected)), "{does}");
    }
}

/// The start of a node looks at the newest entry of two kinds while it holds the lock.
#[test]
fn an_entry_is_found_by_its_kind_or_its_subject_without_a_walk_through_the_journal() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let newest_seen = |writer: &mut Writer, kind| writer.read(|moment| newest(moment, kind));
    assert_eq!(newest_seen(&mut writer, "base.example.seen"), Ok(None));
    for words in ["one", "two"] {
        store_both(&mut writer, words).unwrap();
    }
    let place = Place {
        sequence: 2,
        start: Some(7),
    };
    assert_eq!(
        newest_seen(&mut writer, "base.example.seen"),
        Ok(Some(place))
    );
    assert_eq!(newest_seen(&mut writer, "base.example"), Ok(None));

    let plan = |question: &str| {
        let reader = read(&folder);
        let mut plan = reader
            .prepare(&format!("EXPLAIN QUERY PLAN {question}"))
            .unwrap();
        let values = vec!["x"; plan.parameter_count()];
        let steps = plan.query_map(params_from_iter(values), |row| row.get("detail"));
        steps.unwrap().map(Result::unwrap).collect::<Vec<String>>()
    };
    let by_kind = "SEARCH base_journal USING INDEX base_journal_by_kind (kind=?)";
    assert_eq!(plan(NEWEST), [by_kind]);
    // A scan that ends at its first row, because the rows lie in this order and nothing is sorted.
    assert_eq!(plan(LAST), ["SCAN base_journal"]);
    // Everything about a thing.
    for table in ["base_journal", "base_journal_subject"] {
        let about = format!("SELECT * FROM {table} WHERE subject = ? ORDER BY sequence DESC");
        let expected = format!("SEARCH {table} USING INDEX {table}_by_subject (subject=?)");
        assert_eq!(plan(&about), [expected]);
    }
}

#[test]
fn a_service_keeps_the_id_of_its_first_entry_that_was_stored() {
    let folder = Folder::new();
    let fresh = |number| -> ServiceId { id(number) };
    let (store, mut writer) = open(&folder);
    let given_up = writer.change(|change| {
        assert_eq!(NodeService::Node.id(change, fresh(1)), Ok(fresh(1)));
        // Asked for twice in one change it is the same.
        assert_eq!(NodeService::Node.id(change, fresh(2)), Ok(fresh(1)));
        Err::<(), _>(StoreError::NoTable)
    });
    assert!(given_up.is_err());
    let stored = writer.change(|change| NodeService::Node.id(change, fresh(3)));
    assert_eq!(stored, Ok(fresh(3)));
    let left = folder.as_after_a_kill();
    drop((store, writer));
    for folder in [folder, left] {
        for number in 4..6 {
            let (_store, mut writer) = open(&folder);
            let again = writer.change(|change| NodeService::Node.id(change, fresh(number)));
            assert_eq!(again, Ok(fresh(3)));
        }
    }
}

#[test]
fn an_id_of_a_service_that_is_none_is_an_error_and_gets_no_other_in_its_place() {
    let folder = Folder::new();
    drop(open(&folder));
    let point: PointId = id(1);
    let row = format!("INSERT INTO base_service VALUES ('{point}', 'node')");
    drop(other(&folder, &row));
    let (_store, mut writer) = open(&folder);
    let refused = writer.change(|change| NodeService::Node.id(change, id(2)));
    let Err(ChangeError::NotStored(StoreError::Sqlite(words))) = refused else {
        panic!("{refused:?}");
    };
    assert!(words.contains("node service"), "{words}");
}

#[test]
fn every_service_has_a_code_and_a_name_of_its_own() {
    let words = NodeService::ALL.map(|it| (it.code(), it.name()));
    assert_eq!(words, [("node", "Node")]);
}
