//! That a check finds whatever was altered, removed or added, and names the first number of it.

use std::fs;
use std::sync::{Arc, Mutex};
use std::thread;

use proptest::prelude::*;
use rusqlite::types::Value as Sql;

use super::super::check::{COLUMNS, Holds};
use super::*;

/// Five entries. The first, the middle and the last one have everything, and two side rows each.
fn five() -> Folder {
    stored(&[full(), bare(), full(), bare(), full()])
}

const PLACES: [i64; 3] = [1, 3, 5];

fn check(folder: &Folder) -> Checked {
    check_chain(&read(folder)).unwrap()
}

/// The first number that a check of `folder` names after somebody `does` this to a copy.
fn broken_after(folder: &Folder, does: &str) -> Option<Broken> {
    let folder = folder.as_after_a_kill();
    drop(tamper(&folder, does));
    check(&folder).broken
}

fn broken(sequence: i64, how: Damage) -> Option<Broken> {
    Some(Broken { sequence, how })
}

#[test]
fn a_chain_that_holds_is_reached_to_its_newest_entry() {
    for entries in [vec![], vec![full()], vec![bare(), full(), full()]] {
        let folder = stored(&entries);
        let checked = check(&folder);
        assert_eq!(checked.broken, None);
        let newest = "SELECT concat(sequence, ' ', lower(hex(hash))) FROM base_journal \
                      ORDER BY sequence DESC LIMIT 1";
        let reached = checked
            .reached
            .map(|head| format!("{} {}", head.sequence, head.hash));
        assert_eq!(
            reached.into_iter().collect::<Vec<_>>(),
            ask(&folder, newest)
        );
    }
}

/// Each column of the table, the hash as well, in the first entry, one in the middle and the last.
#[test]
fn an_altered_column_names_its_entry() {
    let folder = five();
    let hash = ("hash", Holds::Digest);
    for (column, holds) in COLUMNS.into_iter().skip(1).chain([hash]) {
        let another = match holds {
            Holds::Integer => format!("{column} + 1"),
            Holds::Text => format!("{column} || 'x'"),
            Holds::Digest => format!("CAST(substr({column}, 2) || x'07' AS BLOB)"),
        };
        let may_miss = MAY_MISS.split_whitespace().any(|it| it == column);
        let missing = may_miss.then(|| "NULL".to_owned());
        for value in [another].into_iter().chain(missing) {
            for sequence in PLACES {
                let set = format!("UPDATE base_journal SET {column} = {value}");
                let does = format!("{set} WHERE sequence = {sequence}");
                let found = broken_after(&folder, &does);
                assert_eq!(found, broken(sequence, Damage::Altered), "{does}");
            }
        }
    }
}

#[test]
fn a_removed_entry_is_missing_at_its_number() {
    let folder = five();
    for (gone, first) in [("= 1", 1), ("= 3", 3), ("< 4", 1), ("IN (2, 4)", 2)] {
        let entries = format!("DELETE FROM base_journal WHERE sequence {gone}");
        let both = format!("{entries}; DELETE FROM base_journal_subject WHERE sequence {gone}");
        for does in [entries, both] {
            let found = broken_after(&folder, &does);
            assert_eq!(found, broken(first, Damage::Missing), "{does}");
        }
    }
    // Of the last one only what it left behind can be found.
    let does = "DELETE FROM base_journal WHERE sequence = 5";
    assert_eq!(broken_after(&folder, does), broken(5, Damage::WithoutEntry));
}

#[test]
fn a_side_row_that_is_added_altered_or_taken_out_names_its_entry() {
    let folder = five();
    for sequence in PLACES {
        let of_it = format!("base_journal_subject WHERE sequence = {sequence}");
        let first = format!("subject = (SELECT min(subject) FROM {of_it})");
        let set = |what: &str| {
            format!(
                "UPDATE base_journal_subject SET {what} WHERE sequence = {sequence} AND {first}"
            )
        };
        for does in [
            format!("INSERT INTO base_journal_subject VALUES ({sequence}, 'zz', 'point')"),
            format!("INSERT INTO base_journal_subject VALUES ({sequence}, 'aa', 'point')"),
            format!("DELETE FROM {of_it}"),
            format!("DELETE FROM {of_it} AND {first}"),
            set("subject = subject || 'x'"),
            set("subject_kind = 'point'"),
        ] {
            let found = broken_after(&folder, &does);
            assert_eq!(found, broken(sequence, Damage::Altered), "{does}");
        }
    }
    // One that had none.
    let does = "INSERT INTO base_journal_subject VALUES (2, 'zz', 'point')";
    assert_eq!(broken_after(&folder, does), broken(2, Damage::Altered));
}

/// Side rows for a number that no entry has, on both sides of the journal and where there is none.
#[test]
fn side_rows_without_an_entry_are_named() {
    let folders = [(stored(&[]), 1), (five(), 6)];
    for (folder, next) in folders {
        for sequence in [i64::MIN, -3, 0, next, next + 7, i64::MAX] {
            let does =
                format!("INSERT INTO base_journal_subject VALUES ({sequence}, 'x', 'point')");
            let found = broken_after(&folder, &does);
            assert_eq!(found, broken(sequence, Damage::WithoutEntry), "{does}");
        }
    }
}

/// Whoever does it can work out a hash, and does it for one entry. The next one still has the old hash.
#[test]
fn an_entry_that_was_written_anew_with_a_right_hash_is_found_at_the_next() {
    for sequence in [1, 3, 4] {
        let folder = five();
        rewrite(&folder, sequence, "subject_kind", "boiler");
        let checked = check(&folder);
        assert_eq!(checked.broken, broken(sequence + 1, Damage::NotNext));
        let reached = checked.reached.map(|head| head.sequence);
        assert_eq!(reached, Some(sequence.unsigned_abs()));
    }
}

/// The two things that a chain does not show. What it holds to is another entry then than before.
#[test]
fn only_a_head_from_outside_shows_a_newest_entry_that_was_cut_off_or_written_anew() {
    let folder = five();
    let head = check(&folder).reached;
    let cut = folder.as_after_a_kill();
    let gone = "DELETE FROM base_journal WHERE sequence = 5; \
                DELETE FROM base_journal_subject WHERE sequence = 5";
    drop(tamper(&cut, gone));
    rewrite(&folder, 5, "subject_kind", "boiler");
    for (folder, sequence) in [(cut, 4), (folder, 5)] {
        let checked = check(&folder);
        assert_eq!(checked.broken, None);
        assert_eq!(checked.reached.map(|head| head.sequence), Some(sequence));
        assert_ne!(checked.reached, head);
    }
}

/// Values that no node writes. SQLite keeps them all the same.
#[test]
fn an_entry_that_cannot_be_read_is_named() {
    let folder = five();
    let (entry, side) = ("UPDATE base_journal SET", "UPDATE base_journal_subject SET");
    let no_text = "CAST(x'22ff22' AS TEXT)";
    let long = format!("printf('%.*c', {}, 'x')", LONGEST_BODY + 1);
    let many = "WITH RECURSIVE n (i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM n WHERE i < 1025) \
                INSERT INTO base_journal_subject SELECT 4, 'x' || i, 'point' FROM n";
    for (does, sequence) in [
        (format!("{entry} body = {no_text} WHERE sequence = 3"), 3),
        (format!("{entry} body = {long} WHERE sequence = 1"), 1),
        (
            format!("{side} subject_kind = {no_text} WHERE sequence = 5"),
            5,
        ),
        (format!("{side} subject_kind = {long}"), 1),
        (many.to_owned(), 4),
        (format!("{entry} sequence = 0 WHERE sequence = 3"), 0),
        (format!("{entry} sequence = -sequence"), -5),
    ] {
        let found = broken_after(&folder, &does);
        assert_eq!(found, broken(sequence, Damage::Unreadable), "{does}");
    }
}

/// A value of another type with the very same bytes. The hash covers the bytes, so it is still right.
#[test]
fn a_value_that_only_changed_its_type_is_found() {
    let folder = five();
    for (alters, sequence) in [
        ("body = CAST(body AS BLOB)", 3),
        ("start = CAST(x'0000000000000007' AS TEXT)", 3),
        ("previous_hash = CAST(previous_hash AS TEXT)", 1),
    ] {
        // Without STRICT the table takes any type.
        let does = format!(
            "PRAGMA writable_schema = ON;
             UPDATE sqlite_schema SET sql = replace(sql, ') STRICT', ')') WHERE name = 'base_journal';
             PRAGMA writable_schema = RESET;
             UPDATE base_journal SET {alters} WHERE sequence = {sequence};
             PRAGMA writable_schema = ON;
             UPDATE sqlite_schema SET sql = sql || ' STRICT' WHERE name = 'base_journal';"
        );
        let copy = folder.as_after_a_kill();
        drop(tamper(&copy, &does));
        let reader = read(&copy);
        let row = "SELECT * FROM base_journal WHERE sequence = ?";
        let has_its_hash = reader.query_row(row, [sequence], |row| {
            let hash = Digest::of(&bytes::of(&covered(row), &others(&reader, sequence)));
            Ok(row.get_ref("hash")? == ValueRef::Blob(hash.as_bytes()))
        });
        assert_eq!(has_its_hash, Ok(true), "{alters}");
        let found = check_chain(&reader).unwrap().broken;
        assert_eq!(found, broken(sequence, Damage::Unreadable), "{alters}");
    }
}

/// The disk gives other bytes back than were written to it.
#[test]
fn a_damaged_page_of_the_file_names_the_first_entry_on_it() {
    let entries: Vec<Entry> = (1..=100).map(|it| entry(&format!("<{it}>"))).collect();
    for damaged in [1, 50, 100] {
        let folder = stored(&entries);
        let first = damage_page_of(&folder, damaged);
        let expected = broken(first, Damage::Unreadable);
        let checked = check(&folder);
        assert_eq!(checked.broken, expected);
        let before = first.unsigned_abs() - 1;
        assert_eq!(checked.reached.map_or(0, |head| head.sequence), before);

        let mut to = Vec::new();
        let done = export(
            &read(&folder),
            &Filter::default(),
            Format::JsonLines,
            &mut to,
        );
        assert!(
            matches!(done, Err(NotExported::Damaged(it)) if Some(it) == expected),
            "{done:?}"
        );
        assert_eq!(to.iter().filter(|it| **it == b'\n').count() as u64, before);
    }
}

/// Damages the page with the entry that says `<number>`, and gives the number of the first entry on it.
fn damage_page_of(folder: &Folder, number: i64) -> i64 {
    const PAGE: usize = 4096;
    let mut file = fs::read(folder.file()).unwrap();
    let page_of = |number: i64| {
        let words = format!("<{number}>");
        let place = file
            .windows(words.len())
            .position(|it| it == words.as_bytes());
        place.unwrap() / PAGE
    };
    let page = page_of(number);
    let first = (1..=number).find(|it| page_of(*it) == page).unwrap();
    file[page * PAGE..][..PAGE].fill(0xEE);
    fs::write(folder.file(), file).unwrap();
    first
}

/// A table of another version of the node has no damaged entries. It is another table.
#[test]
fn a_table_of_another_shape_is_named_and_no_entry_is() {
    let another_hash = "RENAME COLUMN hash TO old; ALTER TABLE base_journal ADD COLUMN hash TEXT";
    for (table, does) in [
        ("base_journal", "RENAME COLUMN body TO words"),
        ("base_journal", another_hash),
        ("base_journal_subject", "RENAME COLUMN subject TO id"),
    ] {
        let folder = five();
        // It was open already.
        let reader = read(&folder);
        drop(tamper(&folder, &format!("ALTER TABLE {table} {does}")));
        let expected = StoreError::OtherShape(table);
        assert_eq!(check_chain(&reader), Err(expected.clone()), "{does}");
        let exported = export(&reader, &Filter::default(), Format::Csv, &mut Vec::new());
        assert!(
            matches!(exported, Err(NotExported::Store(error)) if error == expected),
            "{does}"
        );
    }
}

#[test]
fn an_entry_that_is_appended_during_a_check_is_there_as_a_whole_or_not_at_all() {
    const MOST: u64 = 300;
    let folder = stored(&[]);
    let (_store, mut writer) = open(&folder);
    let entry = full();
    let append_all = move || {
        for _ in 0..MOST {
            writer.change(|change| append(change, &entry)).unwrap();
        }
    };
    let mut reached = thread::scope(|threads| {
        let going_on = threads.spawn(append_all);
        let mut reached = Vec::new();
        while !going_on.is_finished() {
            reached.push(check(&folder));
        }
        reached
    });
    reached.push(check(&folder));
    assert!(
        reached.iter().all(|checked| checked.broken.is_none()),
        "{reached:?}"
    );
    let numbers = reached
        .iter()
        .map(|checked| checked.reached.map_or(0, |head| head.sequence));
    assert!(numbers.clone().is_sorted(), "{reached:?}");
    assert_eq!(numbers.max(), Some(MOST));
}

/// Another connection writes during the whole check, and moves the log into the database each time. That is done to the
/// end only when no view is older than the last change, and so not during a check that keeps one view.
#[test]
fn a_check_does_not_keep_the_log_from_being_moved_into_the_database() {
    let folder = stored(&vec![bare(); 50]);
    let mut reader = read(&folder);
    let beside = other(&folder, "PRAGMA wal_autocheckpoint = 0");
    let moved = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&moved);
    let between = move || {
        let all = "PRAGMA wal_checkpoint(PASSIVE)";
        let frames = beside.query_row(all, [], |row| Ok((row.get(1)?, row.get(2)?)));
        let (in_the_log, moved): (i64, i64) = frames.unwrap();
        seen.lock().unwrap().push(in_the_log == moved);
        beside
            .execute("INSERT INTO base_note (words) VALUES ('x')", [])
            .unwrap();
        false
    };
    reader.progress_handler(200, Some(between)).unwrap();
    let checked = check_chain(&reader).unwrap();
    assert_eq!(checked.reached.map(|head| head.sequence), Some(50));
    let moved = moved.lock().unwrap();
    // The first one was before the first change.
    let later = moved.iter().skip(1).filter(|is_all| **is_all).count();
    assert!(later > 5, "{later} of {}", moved.len());
}

/// What a column can be altered to, whatever its rules are.
fn any_value(holds: Holds) -> BoxedStrategy<Sql> {
    match holds {
        Holds::Integer => prop_oneof![(-9..9_i64), any::<i64>()]
            .prop_map(Sql::Integer)
            .boxed(),
        Holds::Text => any::<String>().prop_map(Sql::Text).boxed(),
        Holds::Digest => proptest::collection::vec(any::<u8>(), 0..40)
            .prop_map(Sql::Blob)
            .boxed(),
    }
}

proptest! {
    /// One column of one entry becomes something else, or a side row does.
    #[test]
    fn whatever_is_altered_the_check_names_the_first_number_of_it(
        sequence in 1..=5_i64,
        (column, value) in (0..COVERED + 3).prop_flat_map(|column| {
            let holds = COLUMNS.get(column).map_or(Holds::Text, |(_, holds)| *holds);
            let holds = if column == COVERED { Holds::Digest } else { holds };
            (Just(column), any_value(holds))
        }),
    ) {
        let folder = five();
        let other = tamper(&folder, "");
        let (table, name) = match column {
            COVERED => ("base_journal", "hash"),
            column if column < COVERED => ("base_journal", COLUMNS[column].0),
            column if column == COVERED + 1 => ("base_journal_subject", "subject"),
            _ => ("base_journal_subject", "subject_kind"),
        };
        // One row, and none when it has this value or the table has another with it already.
        let one = "1 = (SELECT count(*) FROM base_journal_subject AS one WHERE one.sequence = it.sequence \
                   AND one.subject <= it.subject)";
        let one = if table == "base_journal" { "true" } else { one };
        let does = format!(
            "UPDATE OR IGNORE {table} AS it SET {name} = ?1 WHERE sequence = ?2 AND {name} IS NOT ?1 AND {one}"
        );
        let altered = other.execute(&does, (&value, sequence)).unwrap();
        drop(other);
        let expected = match value {
            _ if altered == 0 => None,
            Sql::Integer(moved) if name == "sequence" => Some(sequence.min(moved)),
            _ => Some(sequence),
        };
        prop_assert_eq!(check(&folder).broken.map(|broken| broken.sequence), expected);
    }
}
