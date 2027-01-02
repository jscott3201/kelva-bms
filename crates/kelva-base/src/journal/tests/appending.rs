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

/// A change that ends three claims has three entries.
#[test]
fn the_entries_of_one_change_follow_each_other_and_are_stored_together_or_not_at_all() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let entries = ["one", "two", "three"].map(entry);
    let append_all = |change: &Transaction<'_>| -> Result<Vec<u64>, NotAppended> {
        entries.iter().map(|entry| append(change, entry)).collect()
    };
    let given_up = writer.change(|change| {
        assert_eq!(append_all(change), Ok(vec![1, 2, 3]));
        Err::<(), _>(NotAppended::NoNumberLeft)
    });
    assert!(given_up.is_err());
    assert_eq!(checked(&folder), []);
    assert_eq!(writer.change(append_all), Ok(vec![1, 2, 3]));
    assert_eq!(words(&folder), numbered(&["one", "two", "three"]));
}

/// Somebody has left a row for an entry that is not there, so the store does not take the entry's own. Its hash would
/// cover a row that the store has in other words.
#[test]
fn an_entry_whose_side_row_the_store_refuses_is_not_stored() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let beside = [1, 2].map(|number| Subject::of(id::<crate::id::kind::Point>(number)));
    let left = format!("1 {} field_device", beside[1].id());
    let leaves = "PRAGMA foreign_keys = OFF; INSERT INTO base_journal_subject VALUES";
    let leaves = format!("{leaves} (1, '{}', 'field_device')", beside[1].id());
    drop(other(&folder, &leaves));
    let entry = altered(|act| act.others = beside.to_vec()).unwrap();
    let changed = writer.change(|change| {
        note(change, "one")?;
        append(change, &entry)
    });
    let Err(ChangeError::NotStored(NotAppended::Store(StoreError::Sqlite(why)))) = changed else {
        panic!("{changed:?}");
    };
    assert!(why.contains("base_journal_subject"), "{why}");
    assert_eq!(checked(&folder), []);
    assert_eq!(notes(&folder), [""; 0]);
    let rows = "SELECT concat_ws(' ', sequence, subject, subject_kind) FROM base_journal_subject";
    assert_eq!(ask(&folder, rows), [left]);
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
        // It says first what somebody can look at.
        (
            format!("UPDATE base_journal SET sequence = {highest}, hash = x'' WHERE sequence = 2"),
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

/// What the public SQL says is the number that the append gives, in the same change.
fn both_numbers(writer: &mut Writer) -> Result<(u64, u64), ChangeError<NotAppended>> {
    let entry = entry("next");
    writer.change(|change| {
        let next = format!("SELECT {NEXT_NUMBER}");
        let next = change.query_row(&next, [], |row| row.get::<_, i64>(0));
        let next = next.map_err(StoreError::from)?.unsigned_abs();
        Ok((next, append(change, &entry)?))
    })
}

/// Another crate writes the number into a row of its own before the entry has it.
#[test]
fn the_next_number_that_a_statement_asks_for_is_the_one_that_the_append_gives() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    assert_eq!(both_numbers(&mut writer), Ok((1, 1)));
    for number in 2..=5 {
        assert_eq!(both_numbers(&mut writer), Ok((number, number)));
    }
    // Rows that somebody has taken away, before the last one, at the end and everywhere.
    for (gone, next) in [
        ("sequence IN (3, 4)", 6),
        ("sequence IN (5, 6)", 3),
        ("true", 1),
    ] {
        drop(tamper(
            &folder,
            &format!("DELETE FROM base_journal WHERE {gone}"),
        ));
        assert_eq!(both_numbers(&mut writer), Ok((next, next)), "{gone}");
    }
}

/// The highest number is that of the last entry, so SQLite has none after it, and a row has none to name.
#[test]
fn after_the_highest_number_there_is_none_for_a_row_and_none_for_an_entry() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    store_both(&mut writer, "one").unwrap();
    let highest = |number: i64| format!("UPDATE base_journal SET sequence = {number}");
    drop(tamper(&folder, &highest(i64::MAX - 1)));
    let last = i64::MAX.unsigned_abs();
    assert_eq!(both_numbers(&mut writer), Ok((last, last)));
    let kind = format!("SELECT typeof({NEXT_NUMBER})");
    assert_eq!(ask(&folder, &kind), ["real"]);
    let refused = Err(ChangeError::NotStored(NotAppended::NoNumberLeft));
    assert_eq!(store_both(&mut writer, "two"), refused);
    assert_eq!(notes(&folder), ["one"]);
    let count = "SELECT concat(count(*)) FROM base_journal";
    assert_eq!(ask(&folder, count), ["2"]);
}

/// Somebody alters a table while the node runs. It is named, and nothing is stored.
#[test]
fn a_table_that_was_altered_since_the_start_is_named() {
    let another_hash = "ALTER TABLE base_journal RENAME COLUMN hash TO old; \
                        ALTER TABLE base_journal ADD COLUMN hash TEXT";
    // SQLite gives a number after a text and after a floating-point number too, and such a table would take it.
    let another_key = |type_of_it: &str| {
        let key = format!("sequence {type_of_it} PRIMARY KEY");
        let table = SHAPE.table.replace("sequence INTEGER PRIMARY KEY", &key);
        assert_ne!(table, SHAPE.table);
        format!(
            "PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON; \
             ALTER TABLE base_journal RENAME TO old; {table}; \
             INSERT INTO base_journal SELECT * FROM old; DROP TABLE old"
        )
    };
    let [text, real] = ["TEXT", "REAL"].map(another_key);
    for (table, does) in [
        ("base_journal", &*text),
        ("base_journal", &*real),
        (
            "base_journal",
            "ALTER TABLE base_journal RENAME COLUMN hash TO other",
        ),
        (
            "base_journal",
            "ALTER TABLE base_journal RENAME COLUMN reason TO other",
        ),
        // The last entry can be read, and has nothing in the place of its hash. It is not damaged.
        ("base_journal", another_hash),
        (
            "base_journal_subject",
            "ALTER TABLE base_journal_subject RENAME COLUMN subject_kind TO other",
        ),
        (
            "base_service",
            "ALTER TABLE base_service RENAME COLUMN code TO other",
        ),
    ] {
        let folder = Folder::new();
        let (_store, mut writer) = open(&folder);
        store_both(&mut writer, "one").unwrap();
        drop(other(&folder, does));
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
        let reader = plain(&folder);
        let mut plan = reader
            .prepare(&format!("EXPLAIN QUERY PLAN {question}"))
            .unwrap();
        let values = vec!["x"; plan.parameter_count()];
        let steps = plan.query_map(params_from_iter(values), |row| row.get("detail"));
        steps.unwrap().map(Result::unwrap).collect::<Vec<String>>()
    };
    let by_kind = "SEARCH base_journal USING INDEX base_journal_by_kind (kind=?)";
    assert_eq!(plan(NEWEST), [by_kind]);
    // A scan that ends at its first row, because the rows lie in this order and nothing is sorted. The next number is a search
    // for the end of the table.
    let next = ["SCALAR SUBQUERY 1", "SEARCH base_journal"];
    assert_eq!(plan(LAST), ["SCAN base_journal", next[0], next[1]]);
    assert_eq!(plan(&format!("SELECT {NEXT_NUMBER}"))[1..], next);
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
    for service in NodeService::ALL {
        let row = format!(
            "DELETE FROM base_service; INSERT INTO base_service VALUES ('{point}', '{}')",
            service.code()
        );
        drop(other(&folder, &row));
        let (_store, mut writer) = open(&folder);
        let refused = writer.change(|change| service.id(change, id(2)));
        let Err(ChangeError::NotStored(StoreError::Sqlite(words))) = refused else {
            panic!("{refused:?}");
        };
        assert!(words.contains("node service"), "{words}");
    }
}

#[test]
fn every_service_has_a_code_and_a_name_of_its_own() {
    let words = NodeService::ALL.map(|it| (it.code(), it.name()));
    let expected = [
        ("node", "Node"),
        ("event_recorder", "Event recorder"),
        ("node_file", "Node file"),
        ("health_events", "Health events"),
    ];
    assert_eq!(words, expected);
}

/// What the types never make, written past them. Each row breaks one rule.
#[test]
fn the_tables_refuse_a_row_that_no_entry_makes() {
    let folder = Folder::new();
    let (_store, mut writer) = open(&folder);
    let by_name = Who::PersonAsNamed(Name::new("Ada").unwrap());
    let refused = altered(|act| {
        act.actor = by_name.into();
        act.outcome = Some(Outcome::Refused("out_of_range"));
    });
    for entry in [refused, altered(|_| ())] {
        let entry = entry.unwrap();
        writer.change(|change| append(change, &entry)).unwrap();
    }
    let mut write = |does: &str| {
        let written = writer.change(|change| Ok::<_, StoreError>(change.execute_batch(does)?));
        written.unwrap_err().to_string()
    };
    let (by_name, at_the_device) = (1, 2);
    for (row, alters, rule) in [
        (
            by_name,
            "actor_kind = 'at_the_device'",
            "(actor_known IS NULL) = (actor_kind",
        ),
        (
            at_the_device,
            "actor_kind = 'person'",
            "(actor_known IS NULL) = (actor_kind",
        ),
        (by_name, "actor_name = NULL", "(actor_name IS NULL) ="),
        (
            at_the_device,
            "actor_name = 'Ada'",
            "(actor_name IS NULL) =",
        ),
        (by_name, "actor = 'x'", "(actor IS NULL) ="),
        (by_name, "actor_known = 'signed_in'", "(actor IS NULL) ="),
        (by_name, "reason = NULL", "(reason IS NULL) ="),
        (by_name, "outcome = 'applied'", "(reason IS NULL) ="),
    ] {
        let why = write(&format!(
            "CREATE TEMP TABLE one AS SELECT * FROM base_journal WHERE sequence = {row};
             UPDATE one SET sequence = 3, {alters};
             INSERT INTO base_journal SELECT * FROM one;"
        ));
        assert!(why.contains(rule), "{alters}: {why}");
    }
    let why = write("INSERT INTO base_journal_subject VALUES (3, 'x', 'point')");
    assert!(why.contains("FOREIGN KEY"), "{why}");
    assert_eq!(checked(&folder).len(), 2);
}
