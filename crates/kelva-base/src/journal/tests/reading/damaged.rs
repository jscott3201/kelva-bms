//! That a damaged entry holds nothing back that can be read.

use std::collections::BTreeMap;
use std::fs::OpenOptions;

use proptest::prelude::*;

use super::*;
use crate::journal::check::Entries;

/// What a page after `sequence` is after somebody `does` this to a copy.
fn page_after(folder: &Folder, does: &str, sequence: u64) -> Result<Page, NoPage> {
    let folder = folder.as_after_a_kill();
    drop(tamper(&folder, does));
    reader(&folder).page(after(sequence), at_most(9))
}

fn damaged(sequence: i64, how: Damage, go_on: u64) -> Result<Page, NoPage> {
    Err(NoPage::Damaged {
        broken: Broken { sequence, how },
        go_on: after(go_on - 1),
    })
}

/// It names the next number, and the page from there is the error. Whoever goes on has the entries behind it.
#[test]
fn a_page_ends_before_an_entry_that_was_altered_or_cannot_be_read_or_is_missing() {
    let folder = five();
    let entry = "UPDATE base_journal SET";
    for (does, how) in [
        (format!("{entry} body = '[]'"), Damage::Altered),
        (format!("{entry} hash = zeroblob(32)"), Damage::Altered),
        (
            "DELETE FROM base_journal_subject".to_owned(),
            Damage::Altered,
        ),
        (
            format!("{entry} body = CAST(x'ff' AS TEXT)"),
            Damage::Unreadable,
        ),
        (format!("{entry} operation = ''"), Damage::Unreadable),
        ("DELETE FROM base_journal".to_owned(), Damage::Missing),
    ] {
        let does = format!("{does} WHERE sequence = 3");
        let page = page_after(&folder, &does, 0).unwrap();
        assert_eq!(numbers(&page.entries), [1, 2], "{does}");
        assert_eq!((page.end, page.newest), (PageEnd::Damage, 5), "{does}");
        assert_eq!(page.cursor.next_sequence(), 3, "{does}");
        assert_eq!(page_after(&folder, &does, 2), damaged(3, how, 4), "{does}");
        let page = page_after(&folder, &does, 3).unwrap();
        assert_eq!(numbers(&page.entries), [4, 5], "{does}");
        assert_eq!(page.end, PageEnd::Newest, "{does}");
    }
}

/// Each has the hash of what it says, so whoever wrote it is another build or no node at all.
#[test]
fn an_entry_with_a_word_that_this_build_does_not_know_cannot_be_read() {
    let point = id::<kind::Point>(1);
    let upper = point.to_string().to_uppercase();
    let too_long = "x".repeat(257);
    for (column, value) in [
        ("subject_kind", "boiler"),
        ("subject_kind", "device"),
        ("subject", "zz_00000000000000000000000000"),
        ("subject", &*upper),
        ("subject", &*format!("{point}/3")),
        ("actor_kind", "robot"),
        ("actor_kind", "node_service"),
        ("actor_kind", "person"),
        ("actor_known", "own"),
        ("actor", &*point.to_string()),
        ("actor_name", &*too_long),
        ("actor_name", "a\u{202e}b"),
        ("actor_sponsor", "nobody"),
        ("actor_session", "a b"),
        ("actor_origin", "a b"),
        ("outcome", "ignored"),
        ("outcome", "applied"),
        ("reason", "Out of range"),
        ("boot", "a b"),
        ("kind", "seen"),
        ("operation", "points command"),
    ] {
        let folder = five();
        rewrite(&folder, 3, column, value);
        let found = follow(&reader(&folder), after(0), 9).damaged;
        let expected = [(3, Damage::Unreadable, 4)];
        assert_eq!(found, expected, "{column} = {value}");
    }
    for (column, value) in [
        ("recorded_late", 2),
        ("clock_trusted", -1),
        ("start", 0),
        ("boot_ns", -1),
    ] {
        let folder = five();
        rewrite(&folder, 3, column, value);
        let found = follow(&reader(&folder), after(0), 9).damaged;
        assert_eq!(found, [(3, Damage::Unreadable, 4)], "{column} = {value}");
    }
    // A part is named by an id and its number, each in its one spelling.
    for (part, is_known) in [
        (format!("{point}/3"), true),
        (format!("{point}/03"), false),
        (format!("{point}/"), false),
        ("boiler/3".to_owned(), false),
    ] {
        let folder = five();
        rewrite(&folder, 3, "subject_kind", "fault_episode");
        rewrite(&folder, 3, "subject", &part);
        let found = follow(&reader(&folder), after(0), 9).damaged;
        assert_eq!(found.is_empty(), is_known, "{part}");
    }
    // Only an agent has one, and nobody knows whose the device was.
    let folder = five();
    let person = id::<kind::Person>(5).to_string();
    rewrite(&folder, 2, "actor_sponsor", person);
    let found = follow(&reader(&folder), after(0), 9).damaged;
    assert_eq!(found, [(2, Damage::Unreadable, 3)]);
    // The service says by its name which one it is, and so does an id beside the subject.
    let folder = five();
    let service = "UPDATE base_journal SET actor_kind = 'node_service', actor_known = 'own', actor_sponsor = NULL, \
                   actor = 'sv_00000000000000000000000000' WHERE sequence = 3";
    let beside = "UPDATE base_journal_subject SET subject_kind = 'boiler' WHERE sequence = 5";
    drop(tamper(&folder, &format!("{service}; {beside}")));
    rewrite(&folder, 3, "actor_name", "Boiler room");
    rewrite(&folder, 5, "reason", "out_of_range");
    let found = follow(&reader(&folder), after(0), 9).damaged;
    let unreadable = Damage::Unreadable;
    assert_eq!(found, [(3, unreadable, 4), (5, unreadable, 6)]);
    rewrite(&folder, 3, "actor_name", "Node");
    let found = follow(&reader(&folder), after(0), 9).damaged;
    assert_eq!(found, [(5, unreadable, 6)]);
}

#[test]
fn a_hole_is_one_error_however_wide_it_is() {
    let folder = five();
    let highest = i64::MAX;
    for (does, expected) in [
        (
            "DELETE FROM base_journal WHERE sequence < 4".to_owned(),
            vec![(1, Damage::Missing, 4)],
        ),
        (
            "DELETE FROM base_journal WHERE sequence IN (2, 4)".to_owned(),
            vec![(2, Damage::Missing, 3), (4, Damage::Missing, 5)],
        ),
        // Its number is a part of what its hash covers.
        (
            "UPDATE base_journal SET sequence = 1000000 WHERE sequence = 5".to_owned(),
            vec![
                (5, Damage::Missing, 1_000_000),
                (1_000_000, Damage::Altered, 1_000_001),
            ],
        ),
        (
            format!("UPDATE base_journal SET sequence = {highest} WHERE sequence = 5"),
            vec![
                (5, Damage::Missing, highest.unsigned_abs()),
                (highest, Damage::Altered, highest.unsigned_abs() + 1),
            ],
        ),
    ] {
        let folder = folder.as_after_a_kill();
        drop(tamper(&folder, &does));
        assert_eq!(follow(&reader(&folder), after(0), 2).damaged, expected);
    }
}

/// The disk gives other bytes back than were written to it, also for the page with the end of the table, by which the
/// newest entry is found.
#[test]
fn whatever_page_of_the_file_is_damaged_every_entry_on_the_others_is_given() {
    let whole = a_hundred();
    for places in [vec![1], vec![50], vec![100], vec![30, 60, 100]] {
        let folder = whole.as_after_a_kill();
        let mut lost = Vec::new();
        for place in places {
            let before = follow(&reader(&folder), after(0), 7).entries;
            damage_page_of(&folder, place);
            let left = numbers(&follow(&reader(&folder), after(0), 7).entries);
            let on_it = numbers(&before).into_iter().filter(|it| !left.contains(it));
            let on_it: Vec<u64> = on_it.collect();
            assert!(
                on_it.contains(&place.unsigned_abs()) && on_it.len() < 25,
                "{place}: {on_it:?}"
            );
            lost.extend(on_it);
        }
        let found = follow(&reader(&folder), after(0), 7);
        let expected: Vec<_> = lost
            .iter()
            .map(|it| (it.cast_signed(), Damage::Unreadable, it + 1))
            .collect();
        assert_eq!(found.damaged, expected);
        assert_eq!(found.entries.len() + lost.len(), 100);
        // The end is known all the same.
        let refused = reader(&folder).page(after(101), at_most(1));
        let ahead = NoPage::Ahead {
            after: 101,
            newest: 100,
        };
        assert_eq!(refused, Err(ahead));
    }
}

/// It leads to all the others, so no entry can be read. Each is named, and that comes to an end.
#[test]
fn a_journal_whose_first_page_is_damaged_ends_at_its_newest_entry_all_the_same() {
    let folder = a_hundred();
    let root = "SELECT CAST(rootpage AS TEXT) FROM sqlite_schema WHERE name = 'base_journal'";
    let root: usize = ask(&folder, root)[0].parse().unwrap();
    damage_page(&folder, root - 1);
    let found = follow(&reader(&folder), after(0), 7);
    let expected = (1..=100).map(|it: i64| (it, Damage::Unreadable, it.unsigned_abs() + 1));
    assert_eq!(found.damaged, expected.collect::<Vec<_>>());
    assert_eq!(found.entries, []);
}

/// The disk has another number for the third of five rows. SQLite looks for a row by halves, so it does not find the two
/// after it either, and gives a row of the number 9 for the next one.
#[test]
fn a_row_that_is_out_of_its_place_does_not_lead_past_the_newest_entry() {
    let folder = so_many(5);
    let page = page_with(&folder, 3).0;
    renumber(&folder, page, 3, 9);
    let found = follow(&reader(&folder), after(0), 9);
    let missing = |sequence: u64| (sequence.cast_signed(), Damage::Missing, sequence + 1);
    assert_eq!(found.damaged, [3, 4, 5].map(missing));
    assert_eq!(numbers(&found.entries), [1, 2]);
}

/// So many entries on one page. Each says its number as `<number>`.
fn so_many(count: u8) -> Folder {
    let entries: Vec<Entry> = (1..=count).map(|it| entry(&format!("<{it}>"))).collect();
    stored(&entries)
}

/// Gives the row at this place of a page of the table another number, as the disk would.
fn renumber(folder: &Folder, page: usize, place: u8, number: u8) {
    let mut file = fs::read(folder.file()).unwrap();
    let page = &mut file[page * PAGE..][..PAGE];
    // The places of the rows are after the eight bytes of the head, and a row begins with two bytes for its length.
    let at = 6 + 2 * usize::from(place);
    let row = usize::from(page[at]) * 256 + usize::from(page[at + 1]);
    assert_eq!(page[row + 2], place);
    page[row + 2] = number;
    fs::write(folder.file(), file).unwrap();
}

/// The number of any one row is another than it was: a lower one, a higher one, or that of another row. What SQLite finds
/// by its number is given, and each other number is heard of, by itself or as one of those up to which an error says that
/// there is none.
#[test]
fn whatever_number_a_row_has_every_entry_that_can_be_found_is_given_and_every_other_is_named() {
    for count in [5, 12] {
        let whole = so_many(count);
        let page = page_with(&whole, 1).0;
        for place in 1..=count {
            for number in (0..=count + 4).filter(|number| *number != place) {
                let what = format!("{place} of {count} is {number}");
                let folder = whole.as_after_a_kill();
                renumber(&folder, page, place, number);
                let reader = reader(&folder);
                let found = follow(&reader, after(0), 4);
                let given = numbers(&found.entries);
                assert_eq!(given, that_can_be_found(&folder), "{what}");
                let named = found.damaged.iter();
                let named = named.flat_map(|(at, _, next)| at.unsigned_abs()..*next);
                let mut all: Vec<u64> = named.chain(given).collect();
                all.sort_unstable();
                let is_newest = place == count && number > count;
                let newest = if is_newest { number } else { count };
                assert_eq!(all, (1..=newest.into()).collect::<Vec<_>>(), "{what}");
                // Whoever had read all of it before is not ahead.
                let at_the_end = reader.page(after(count.into()), at_most(1));
                assert!(!matches!(at_the_end, Err(NoPage::Ahead { .. })), "{what}");
            }
        }
    }
}

/// The numbers for which SQLite finds a row with the right hash.
fn that_can_be_found(folder: &Folder) -> Vec<u64> {
    let raw = read(folder);
    let moment = raw.unchecked_transaction().unwrap();
    let mut entries = Entries::of(&moment).unwrap();
    let mut can_be = |it: &i64| matches!(entries.read(*it, |_| ()), Ok(Some(())));
    let found = (1..=20).filter(|it| can_be(it));
    found.map(i64::unsigned_abs).collect()
}

/// A row that no node has written. It is no entry, and has no part in what the newest one is.
#[test]
fn a_journal_with_nothing_but_rows_below_the_first_number_has_no_entry() {
    let folder = stored(&vec![bare(); 3]);
    drop(tamper(
        &folder,
        "UPDATE base_journal SET sequence = sequence - 9",
    ));
    let reader = reader(&folder);
    let page = reader.page(after(0), at_most(9)).unwrap();
    assert_eq!(page.entries, []);
    assert_eq!((page.newest, page.end), (0, PageEnd::Newest));
    let (after_it, newest) = (4, 0);
    let ahead = NoPage::Ahead {
        after: after_it,
        newest,
    };
    assert_eq!(reader.page(after(after_it), at_most(9)), Err(ahead));
}

/// A hundred entries, of which the log has only the page with this one. The log is cut short under a reader that is open,
/// so the disk has an error for that page and for no other. SQLite does not say that the file is damaged.
fn with_an_error_of_the_disk_at(number: i64) -> (Reader, Vec<u64>, (Folder, Store, Writer)) {
    let folder = a_hundred();
    let on_it = page_with(&folder, number).1;
    let on_it = on_it.into_iter().map(i64::unsigned_abs).collect();
    let (store, writer) = open(&folder);
    let write = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE sequence =";
    drop(other(&folder, &format!("{write} {number}")));
    let reader = reader(&folder);
    let log = OpenOptions::new().write(true).open(folder.log()).unwrap();
    log.set_len(log.metadata().unwrap().len() - 1).unwrap();
    (reader, on_it, (folder, store, writer))
}

#[test]
fn the_entries_before_one_that_the_disk_does_not_give_are_given_whatever_the_limit_is() {
    let (reader, on_it, _open) = with_an_error_of_the_disk_at(50);
    let before = on_it[0] - 1;
    for limit in [1000, 60, 30, 1] {
        let mut given = Vec::new();
        let mut cursor = after(0);
        let error = loop {
            match reader.page(cursor, at_most(limit)) {
                Ok(page) => {
                    assert_ne!(page.end, PageEnd::Newest);
                    let is_cut = page.cursor.after == before && page.entries.len() < limit;
                    assert_eq!(page.end == PageEnd::Damage, is_cut, "{limit}");
                    given.extend(numbers(&page.entries));
                    cursor = page.cursor;
                }
                Err(error) => break error,
            }
        };
        assert_eq!(given, (1..=before).collect::<Vec<_>>(), "{limit}");
        // It is not passed over, and the cursor is good for the next try.
        assert!(is_of_the_disk(&error), "{error:?}");
        assert_eq!(reader.page(cursor, at_most(limit)), Err(error));
    }
}

/// The start before a page cannot be told then, and neither can the end of the journal. Nobody hears that there is no
/// entry, or that one is the first of its start, when that is not known.
#[test]
fn an_error_of_the_disk_before_a_page_or_at_the_end_of_the_journal_is_no_answer() {
    let (reader, on_it, _open) = with_an_error_of_the_disk_at(50);
    let last = *on_it.last().unwrap();
    let error = reader.page(after(last), at_most(9)).unwrap_err();
    assert!(is_of_the_disk(&error), "{error:?}");
    let page = reader.page(after(last + 1), at_most(9)).unwrap();
    assert_eq!(page.entries[0].sequence, last + 2);

    let (reader, _, _open) = with_an_error_of_the_disk_at(100);
    let error = reader.page(after(0), at_most(9)).unwrap_err();
    assert!(is_of_the_disk(&error), "{error:?}");
}

fn is_of_the_disk(error: &NoPage) -> bool {
    matches!(error, NoPage::Store(StoreError::Sqlite(words)) if words.contains("disk I/O error"))
}

/// A table of another version of the node has no damaged entries. It is another table.
#[test]
fn a_table_of_another_shape_is_named_and_no_entry_is() {
    // Each entry can be read, and has nothing in the place of its hash.
    let another_hash = "RENAME COLUMN hash TO old; ALTER TABLE base_journal ADD COLUMN hash TEXT";
    for (table, does) in [
        ("base_journal", "RENAME COLUMN body TO words"),
        ("base_journal", another_hash),
        ("base_journal_subject", "RENAME COLUMN subject TO id"),
        ("base_journal_identity", "RENAME COLUMN id TO name"),
    ] {
        let folder = five();
        // It was open already.
        let reader = reader(&folder);
        drop(tamper(&folder, &format!("ALTER TABLE {table} {does}")));
        let expected = NoPage::Store(StoreError::OtherShape(table));
        assert_eq!(reader.page(after(0), at_most(9)), Err(expected), "{does}");
    }
}

/// By the primary key and by the index of the kinds, so a page takes as long in a journal of any length.
#[test]
fn a_page_does_not_walk_through_the_journal() {
    let steps_of_a_page = |entries: usize| {
        let folder = stored(&vec![bare(); entries]);
        let mut reader = reader(&folder);
        let steps = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let count = std::sync::Arc::clone(&steps);
        let counting = move || {
            count.fetch_add(1, Ordering::Relaxed);
            false
        };
        reader
            .connection()
            .progress_handler(1, Some(counting))
            .unwrap();
        let from = after(entries as u64 - 3);
        assert_eq!(reader.page(from, at_most(2)).unwrap().entries.len(), 2);
        steps.load(Ordering::Relaxed)
    };
    assert_eq!(steps_of_a_page(10), steps_of_a_page(1000));
}

/// What somebody does to one entry.
#[derive(Clone, Copy, Debug)]
enum Harm {
    Remove,
    Alter,
    Garble,
    AddBeside,
    /// With the right hash.
    WriteAnotherWord,
}

impl Harm {
    fn to(self, folder: &Folder, sequence: i64) -> Damage {
        let of_it = format!("WHERE sequence = {sequence}");
        let (does, how) = match self {
            Self::Remove => (format!("DELETE FROM base_journal {of_it}"), Damage::Missing),
            Self::Alter => (
                format!("UPDATE base_journal SET at_utc_us = 5 {of_it}"),
                Damage::Altered,
            ),
            Self::Garble => (
                format!("UPDATE base_journal SET kind = CAST(x'ff' AS TEXT) {of_it}"),
                Damage::Unreadable,
            ),
            Self::AddBeside => (
                format!("INSERT INTO base_journal_subject VALUES ({sequence}, 'x', 'point')"),
                Damage::Altered,
            ),
            Self::WriteAnotherWord => {
                rewrite(folder, sequence, "subject_kind", "boiler");
                return Damage::Unreadable;
            }
        };
        drop(tamper(folder, &does));
        how
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 128,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Whoever follows the pages, and goes on after each error, gets each entry that can be read once and in order, with
    /// the right marks, and hears once of every other number.
    #[test]
    fn whatever_is_damaged_every_entry_is_given_or_named_once(
        starts in proptest::collection::vec(0..3_u64, 1..14),
        harms in proptest::collection::btree_map(
            1..14_i64,
            prop_oneof![
                Just(Harm::Remove),
                Just(Harm::Remove),
                Just(Harm::Alter),
                Just(Harm::Garble),
                Just(Harm::AddBeside),
                Just(Harm::WriteAnotherWord),
            ],
            0..7,
        ),
        limit in 1..6_usize,
    ) {
        let of_start = |start: &u64| {
            let clock = stamps().0.clock();
            let start = (*start > 0).then_some(*start);
            let stamps = Stamps::new(clock, BootId::new("boot-1").unwrap(), start).unwrap();
            Entry::of(act(&stamps, json!({}))).unwrap()
        };
        let folder = stored(&starts.iter().map(of_start).collect::<Vec<_>>());
        let all = 1..=starts.len() as i64;
        let harms: BTreeMap<i64, Damage> = harms
            .into_iter()
            .filter(|(sequence, _)| all.contains(sequence))
            .map(|(sequence, harm)| (sequence, harm.to(&folder, sequence)))
            .collect();

        let is_there = |sequence: &i64| harms.get(sequence) != Some(&Damage::Missing);
        let there: Vec<i64> = all.filter(is_there).collect();
        let (mut entries, mut damaged, mut start_before) = (Vec::new(), Vec::new(), 0);
        let mut heard_up_to = 0;
        for sequence in 1..=there.last().copied().unwrap_or(0) {
            if sequence <= heard_up_to {
                continue;
            }
            if let Some(how) = harms.get(&sequence) {
                let next = there.iter().find(|it| **it > sequence);
                let next = next.copied().unwrap_or(sequence + 1);
                damaged.push((sequence, *how, next.unsigned_abs()));
                heard_up_to = next - 1;
            } else {
                let start = starts[usize::try_from(sequence - 1).unwrap()];
                let is_first = start > 0 && start != start_before;
                entries.push((sequence.unsigned_abs(), is_first));
                start_before = if start > 0 { start } else { start_before };
            }
        }
        let found = follow(&reader(&folder), after(0), limit);
        prop_assert_eq!(found.damaged, damaged);
        let found = found.entries.iter();
        let found = found.map(|entry| (entry.sequence, entry.is_first_of_start));
        prop_assert_eq!(found.collect::<Vec<_>>(), entries);
    }
}
