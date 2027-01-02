//! That a check finds whatever was altered, removed or added, and names the numbers of it and no other.

mod disk;
mod index;
mod numbers;
mod parts;
mod past;
mod place;
mod several;
mod sides;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use super::super::check::{COLUMNS, Holds, walk};
use super::super::entry::LONGEST_SUBJECT;
use super::*;
use crate::id::{EntityId, EntityKind};

const PLACES: [i64; 3] = [1, 3, 5];

/// The first and the last number of a break, and what is wrong.
type Named = (i64, Option<i64>, Damage);

fn named(breaks: &[Break]) -> Vec<Named> {
    let named = breaks.iter().map(|it| (it.first, it.last, it.how));
    named.collect()
}

/// All that a check of `folder` names after somebody `does` this to a copy.
fn named_after(folder: &Folder, does: &str) -> Vec<Named> {
    let folder = folder.as_after_a_kill();
    drop(tamper(&folder, does));
    let checked = check(&folder);
    assert_eq!(checked.stopped, Stopped::End, "{does}");
    named(&checked.breaks)
}

/// A break of one number, and nothing else.
fn one(number: i64, how: Damage) -> Vec<Named> {
    vec![(number, Some(number), how)]
}

/// All breaks of the calls that it takes to the end of the journal, and how many calls those are. `is_over` says after each
/// number whether a call ends. Between two calls the place is taken apart and put together again.
fn in_calls(
    reader: &store::Reader,
    most_tries: u32,
    mut is_over: impl FnMut() -> bool,
) -> (Vec<Break>, usize) {
    let (mut breaks, mut place) = (Vec::new(), ChainPlace::BEGINNING);
    for calls in 1..10_000 {
        let checked = walk(reader, place, most_tries, &mut is_over);
        breaks.extend(checked.breaks);
        place = ChainPlace::new(checked.place.next(), checked.place.before()).unwrap();
        match checked.stopped {
            Stopped::End => return (breaks, calls),
            Stopped::Time | Stopped::Breaks => (),
            Stopped::Store(error) => panic!("at {place:?}: {error}"),
        }
    }
    panic!("no end at {place:?}");
}

/// What somebody does to entries.
const ALTER: &str = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE sequence";
const GARBLE: &str = "UPDATE base_journal SET kind = CAST(x'ff' AS TEXT) WHERE sequence";
const REMOVE: &str = "DELETE FROM base_journal WHERE sequence";

/// Appends an entry with this number, the hash of `previous` before it and its right hash, as nobody's `append` would.
fn append_by_hand(folder: &Folder, sequence: i64, previous: [u8; 32]) -> [u8; 32] {
    let entry = bare();
    let columns = entry.columns(sequence, &previous, false);
    let hash = Digest::of(&bytes::of(&columns, entry.others()));
    let row = columns.into_iter().chain([hash.as_bytes().into()]);
    let other = tamper(folder, "");
    other.execute(INSERT, params_from_iter(row)).unwrap();
    *hash.as_bytes()
}

fn append_some(folder: &Folder, count: usize) {
    let (_store, mut writer) = open(folder);
    for _ in 0..count {
        writer.change(|change| append(change, &bare())).unwrap();
    }
}

/// As `base_journal` has them, with the numbers from -60 to -1, which fill some pages before that of the number 1.
fn with_rows_below_the_first() -> Folder {
    let folder = a_hundred();
    let columns: Vec<&str> = COLUMNS.iter().skip(1).map(|(name, _)| *name).collect();
    let columns = columns
        .join(", ")
        .replace("body", "replace(body, '<', '(')");
    let copy = format!(
        "INSERT INTO base_journal SELECT -sequence, {columns}, hash FROM base_journal WHERE sequence <= 60; VACUUM"
    );
    drop(tamper(&folder, &copy));
    folder
}

/// A hundred entries, each with side rows, of which the last page cannot be read.
fn with_a_damaged_last_page_of_the_side_rows() -> Folder {
    let folder = stored(&vec![full(); 100]);
    let root = root_of(&folder, "base_journal_subject");
    let file = fs::read(folder.file()).unwrap();
    let head = &file[root * PAGE..][..12];
    // A page with others below it, and the number of the last of these.
    assert_eq!((head[0], &head[8..10]), (2, &[0, 0][..]));
    let last = usize::from(head[10]) * 256 + usize::from(head[11]);
    damage_page(&folder, last - 1);
    folder
}

const MISSING: Damage = Damage::Missing;
const UNREADABLE: Damage = Damage::Unreadable;

/// The breaks, and at how many numbers one call has looked for them. Calls of one number or of seven find the same.
fn found_in_steps(reader: &store::Reader, most_tries: u32) -> (Vec<Named>, usize) {
    let mut steps = 0;
    let count = || {
        steps += 1;
        false
    };
    let (breaks, _) = in_calls(reader, most_tries, count);
    for size in [1, 7] {
        let mut looked_at = 0;
        let (in_parts, _) = in_calls(reader, most_tries, || {
            looked_at += 1;
            looked_at % size == 0
        });
        assert_eq!(in_parts, breaks);
    }
    (named(&breaks), steps)
}

fn move_last_to(folder: &Folder, number: i64) {
    let moves = format!("UPDATE base_journal SET sequence = {number} WHERE sequence = 100");
    drop(tamper(folder, &moves));
}

/// Whether one of the breaks has this number. One that begins below 1 is of nothing else.
fn has(breaks: &[Named], number: i64) -> bool {
    let mut breaks = breaks.iter().filter(|(first, ..)| *first > 0);
    breaks.any(|(first, last, _)| *first <= number && last.is_none_or(|last| number <= last))
}

/// The number of the newest entry that a check has reached.
fn reached(checked: &Checked) -> Option<u64> {
    checked.reached.map(|head| head.sequence)
}

#[test]
fn a_chain_that_holds_is_reached_to_its_newest_entry() {
    for entries in [vec![], vec![full()], vec![bare(), full(), full()]] {
        let folder = stored(&entries);
        let checked = check(&folder);
        assert_eq!(
            (&*checked.breaks, &checked.stopped),
            (&[][..], &Stopped::End)
        );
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

/// Each column of the table, the hash as well, in the first entry, one in the middle and the last. The entry after it has
/// the hash that it had before, and is no second break.
#[test]
fn an_altered_column_names_its_entry_and_no_other() {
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
                let found = named_after(&folder, &does);
                assert_eq!(found, one(sequence, Damage::Altered), "{does}");
            }
        }
    }
}

#[test]
fn removed_entries_are_missing_and_those_in_a_row_are_one_break() {
    let folder = five();
    let missing = |first, last| (first, Some(last), Damage::Missing);
    for (gone, expected) in [
        ("= 1", vec![missing(1, 1)]),
        ("= 3", vec![missing(3, 3)]),
        ("< 4", vec![missing(1, 3)]),
        ("IN (2, 4)", vec![missing(2, 2), missing(4, 4)]),
    ] {
        let entries = format!("DELETE FROM base_journal WHERE sequence {gone}");
        let both = format!("{entries}; DELETE FROM base_journal_subject WHERE sequence {gone}");
        for does in [entries, both] {
            assert_eq!(named_after(&folder, &does), expected, "{does}");
        }
    }
    // Of the last one only what it left behind can be found.
    let does = "DELETE FROM base_journal WHERE sequence = 5";
    let expected = [(5, None, Damage::WithoutEntry)];
    assert_eq!(named_after(&folder, does), expected);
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
            let found = named_after(&folder, &does);
            assert_eq!(found, one(sequence, Damage::Altered), "{does}");
        }
    }
    // One that had none.
    let does = "INSERT INTO base_journal_subject VALUES (2, 'zz', 'point')";
    assert_eq!(named_after(&folder, does), one(2, Damage::Altered));
}

/// Side rows for a number that no entry has, on both sides of the journal and where there is none. After the last entry
/// the next one is the first that is not there, whichever the side rows are of.
#[test]
fn side_rows_without_an_entry_name_the_first_that_is_not_there() {
    let folder = five();
    for (folder, next) in [(&stored(&[]), 1), (&folder, 6)] {
        for (sequence, first) in [
            (i64::MIN, i64::MIN),
            (-3, -3),
            (0, 0),
            (next, next),
            (next + 7, next),
            (i64::MAX, next),
        ] {
            let does =
                format!("INSERT INTO base_journal_subject VALUES ({sequence}, 'x', 'point')");
            let expected = [(first, None, Damage::WithoutEntry)];
            assert_eq!(named_after(folder, &does), expected, "{does}");
        }
    }
    // Of the last two only the last had side rows.
    for (gone, first) in [(">= 4", 4), (">= 1", 1)] {
        let does = format!("DELETE FROM base_journal WHERE sequence {gone}");
        let expected = [(first, None, Damage::WithoutEntry)];
        assert_eq!(named_after(&folder, &does), expected, "{does}");
    }
}

/// Whoever does it can work out a hash, and does it for one entry. The next one still has the old hash.
#[test]
fn an_entry_that_was_written_anew_with_a_right_hash_is_found_at_the_next() {
    for sequence in [1, 3, 4] {
        let folder = five();
        rewrite(&folder, sequence, "subject_kind", "boiler");
        let checked = check(&folder);
        assert_eq!(named(&checked.breaks), one(sequence + 1, Damage::NotNext));
        assert_eq!(reached(&checked), Some(5));
    }
}

/// The first entry follows 32 zero bytes, and nothing else. It has another hash then, and that the second does not follow
/// it either is the same break.
#[test]
fn a_first_entry_that_follows_another_one_is_found_at_its_own_number() {
    let folder = five();
    rewrite(&folder, 1, "previous_hash", [7; 32]);
    let checked = check(&folder);
    assert_eq!(named(&checked.breaks), one(1, Damage::NotNext));
    assert_eq!(reached(&checked), Some(5));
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
        assert_eq!(checked.breaks, []);
        assert_eq!(reached(&checked), Some(sequence));
        assert_ne!(checked.reached, head);
    }
}

/// Values that no node writes. SQLite keeps them all the same.
#[test]
fn an_entry_that_cannot_be_read_is_named() {
    let folder = five();
    let (entry, side) = ("UPDATE base_journal SET", "UPDATE base_journal_subject SET");
    let no_text = "CAST(x'22ff22' AS TEXT)";
    let longer = |than: usize| format!("printf('%.*c', {}, 'x')", than + 1);
    let (long, long_id) = (longer(LONGEST_BODY), longer(LONGEST_SUBJECT));
    // Two bytes for each letter.
    let long_in_bytes = format!("replace({}, 'x', 'é')", longer(LONGEST_BODY / 2));
    let many = "WITH RECURSIVE n (i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM n WHERE i < 1025) \
                INSERT INTO base_journal_subject SELECT 3, 'x' || i, 'point' FROM n";
    let sizes = [
        format!("{entry} body = {no_text} WHERE sequence = 3"),
        format!("{entry} body = {long} WHERE sequence = 3"),
        format!("{entry} body = {long_in_bytes} WHERE sequence = 3"),
        format!("{entry} operation = '' WHERE sequence = 3"),
        format!("{entry} previous_hash = x'' WHERE sequence = 3"),
        format!("{side} subject_kind = {no_text} WHERE sequence = 3"),
        format!("{side} subject_kind = {long_id} WHERE sequence = 3"),
        format!("{side} subject_kind = '' WHERE sequence = 3"),
        format!("INSERT INTO base_journal_subject VALUES (3, {long_id}, 'point')"),
        many.to_owned(),
    ];
    for does in sizes {
        let found = named_after(&folder, &does);
        assert_eq!(found, one(3, Damage::Unreadable), "{does}");
    }
    // Rows below the first number, of which the lowest is named, and what they have left behind.
    let below = |number| (number, None, Damage::Unreadable);
    for (does, expected) in [
        (
            format!("{entry} sequence = 0 WHERE sequence = 3"),
            vec![below(0), (3, Some(3), Damage::Missing)],
        ),
        (
            format!("{entry} sequence = -sequence"),
            vec![below(-5), (1, None, Damage::WithoutEntry)],
        ),
    ] {
        assert_eq!(named_after(&folder, &does), expected, "{does}");
    }
}

#[test]
fn the_largest_entry_that_a_node_can_append_is_checked_and_exported() {
    let folder = stored(&[largest()]);
    let sizes = "SELECT concat(octet_length(body), ' ', min(octet_length(other.subject)), ' ', count(*)) \
                 FROM base_journal JOIN base_journal_subject AS other USING (sequence)";
    let expected = format!("{LONGEST_BODY} {LONGEST_SUBJECT} {MOST_OTHERS}");
    assert_eq!(ask(&folder, sizes), [expected]);

    let checked = check(&folder);
    assert_eq!(checked.breaks, []);
    assert_eq!(reached(&checked), Some(1));
    for format in [Format::JsonLines, Format::Csv] {
        let done = export(&read(&folder), &Filter::default(), format, &mut Vec::new());
        assert_eq!(done.unwrap(), 1);
    }
}

#[test]
fn no_id_and_no_kind_of_a_subject_is_longer_than_an_entry_may_have_beside_it() {
    for kind in EntityKind::ALL {
        let id = format!("{}_{}", kind.prefix(), "0".repeat(26));
        let id: EntityId = id.parse().unwrap();
        for subject in [
            Subject::of(id),
            Subject::part(id, u64::MAX, PartKind::FaultEpisode),
        ] {
            let longest = subject.id().len().max(subject.kind().len());
            assert!(longest <= LONGEST_SUBJECT, "{subject:?}");
        }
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
        let raw = plain(&copy);
        let row = "SELECT * FROM base_journal WHERE sequence = ?";
        let has_its_hash = raw.query_row(row, [sequence], |row| {
            let hash = Digest::of(&bytes::of(&covered(row), &others(&raw, sequence)));
            Ok(row.get_ref("hash")? == ValueRef::Blob(hash.as_bytes()))
        });
        assert_eq!(has_its_hash, Ok(true), "{alters}");
        let found = named(&check(&copy).breaks);
        assert_eq!(found, one(sequence, Damage::Unreadable), "{alters}");
    }
}

/// The disk gives other bytes back than were written to it.
#[test]
fn a_damaged_page_of_the_file_names_the_entries_on_it() {
    let whole = a_hundred();
    for damaged in [1, 50, 100] {
        let folder = whole.as_after_a_kill();
        let on_it = page_with(&folder, damaged).1;
        let first = damage_page_of(&folder, damaged);
        let checked = check(&folder);
        let expected = [(first, on_it.last().copied(), Damage::Unreadable)];
        assert_eq!(named(&checked.breaks), expected);
        let before = first.unsigned_abs() - 1;
        let newest = if damaged == 100 { before } else { 100 };
        assert_eq!(reached(&checked), Some(newest));
        let (sequence, how) = (first, Damage::Unreadable);
        let expected = Some(Broken { sequence, how });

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

        // Another damaged entry, before the first that is asked for, has no part in it.
        if first > 2 {
            let earlier = "UPDATE base_journal SET reason = 'x' WHERE sequence = 1";
            drop(tamper(&folder, earlier));
            let filter = Filter {
                first: Some(2),
                ..Filter::default()
            };
            let done = export(&read(&folder), &filter, Format::Csv, &mut Vec::new());
            assert!(
                matches!(done, Err(NotExported::Damaged(it)) if Some(it) == expected),
                "{done:?}"
            );
        }
    }
}

/// A table of another version of the node has no damaged entries. It is another table.
#[test]
fn a_table_of_another_shape_is_named_and_no_entry_is() {
    let another_hash = "RENAME COLUMN hash TO old; ALTER TABLE base_journal ADD COLUMN hash TEXT";
    // With this one no entry can be read.
    let another_boot = "RENAME COLUMN boot TO old; \
                        ALTER TABLE base_journal ADD COLUMN boot BLOB DEFAULT x'07'";
    for (table, does) in [
        ("base_journal", "RENAME COLUMN body TO words"),
        ("base_journal", another_hash),
        ("base_journal", another_boot),
        ("base_journal_subject", "RENAME COLUMN subject TO id"),
    ] {
        let folder = five();
        // It was open already.
        let reader = read(&folder);
        drop(tamper(&folder, &format!("ALTER TABLE {table} {does}")));
        let expected = StoreError::OtherShape(table);
        // Also when the time is up while a break is open.
        for is_over in [false, true] {
            let checked = walk(&reader, ChainPlace::BEGINNING, 9, || is_over);
            assert_eq!(checked.stopped, Stopped::Store(expected.clone()), "{does}");
            assert_eq!(checked.breaks, [], "{does}");
            assert_eq!(checked.place, ChainPlace::BEGINNING, "{does}");
        }
        let exported = export(&reader, &Filter::default(), Format::Csv, &mut Vec::new());
        assert!(
            matches!(exported, Err(NotExported::Store(error)) if error == expected),
            "{does}"
        );
    }
}

/// At each step that SQLite takes during a check, one check for each, until a check ends before its step comes.
#[test]
fn an_entry_that_is_appended_during_a_check_is_there_as_a_whole_or_not_at_all() {
    let one = stored(&[bare()]);
    let mut reached = BTreeSet::new();
    for step in 1.. {
        let folder = one.as_after_a_kill();
        let (_store, mut writer) = open(&folder);
        let mut reader = read(&folder);
        let (entry, taken) = (full(), Arc::new(AtomicU32::new(0)));
        let count = Arc::clone(&taken);
        let append_then = move || {
            if count.fetch_add(1, Ordering::Relaxed) + 1 == step {
                writer.change(|change| append(change, &entry)).unwrap();
            }
            false
        };
        reader
            .connection()
            .progress_handler(1, Some(append_then))
            .unwrap();
        let checked = check_by(&reader);
        assert_eq!(checked.breaks, [], "appended at the step {step}");
        reached.extend(checked.reached.map(|head| head.sequence));
        if taken.load(Ordering::Relaxed) < step {
            break;
        }
    }
    assert_eq!(reached, BTreeSet::from([1, 2]));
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
    reader
        .connection()
        .progress_handler(200, Some(between))
        .unwrap();
    assert_eq!(reached(&check_by(&reader)), Some(50));
    let moved = moved.lock().unwrap();
    // The first one was before the first change.
    let later = moved.iter().skip(1).filter(|is_all| **is_all).count();
    assert!(later > 5, "{later} of {}", moved.len());
}

#[test]
fn each_damage_says_what_is_wrong_and_where() {
    let journal = "of the node journal";
    for (sequence, how, says) in [
        (
            4,
            Damage::Missing,
            format!("the entry 4 {journal} is missing"),
        ),
        (
            -7,
            Damage::Unreadable,
            format!("the entry -7 {journal} cannot be read"),
        ),
        (
            4,
            Damage::Altered,
            format!("the entry 4 {journal} was altered: it has not the hash of what it says"),
        ),
        (
            4,
            Damage::NotNext,
            format!(
                "the entry 4 {journal} does not follow the one before it: that one has another hash"
            ),
        ),
        (
            1,
            Damage::WithoutEntry,
            format!(
                "the entry 1 {journal} is missing, and only ids that it or a later one named are there"
            ),
        ),
        (
            0,
            Damage::WithoutEntry,
            "the node journal has ids for an entry 0, and the first entry has the number 1"
                .to_owned(),
        ),
    ] {
        assert_eq!(Broken { sequence, how }.to_string(), says);
    }
}
