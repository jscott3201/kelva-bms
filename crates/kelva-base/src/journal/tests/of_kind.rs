//! That the entries of one kind come back in their order whatever lies between them, and what it costs.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proptest::prelude::*;

use super::super::of_kind::{AFTER, BESIDE, ENDS, NEAREST};
use super::*;

const ALL: NonZeroUsize = NonZeroUsize::MAX;

/// Entries of the first and the second of the [`KINDS`], in this order.
fn mixed(places: &[usize]) -> Folder {
    let entries = (1..).zip(places);
    let entries: Vec<_> = entries
        .map(|(number, place)| of_kind(*place, number))
        .collect();
    stored(&entries)
}

/// The numbers on the page of the first of the [`KINDS`] after this one, the newest, and why it ends.
fn page(
    folder: &Folder,
    after: u64,
    limit: NonZeroUsize,
) -> Result<(Vec<u64>, u64, PageEnd), NoEntry> {
    let mut reader = plain(folder);
    let page = page_of_kind(&reader.transaction().unwrap(), KINDS[0], after, limit)?;
    let numbers = page.entries.iter().map(|entry| entry.sequence);
    Ok((numbers.collect(), page.newest, page.end))
}

/// The number of the last entry of that kind up to this one.
fn last(folder: &Folder, up_to: u64) -> Result<Option<u64>, NoEntry> {
    let mut reader = plain(folder);
    let entry = last_of_kind(&reader.transaction().unwrap(), KINDS[0], up_to)?;
    Ok(entry.map(|entry| entry.sequence))
}

fn damaged<T>(sequence: i64, how: Damage) -> Result<T, NoEntry> {
    Err(NoEntry::Damaged(Broken { sequence, how }))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_pages_of_a_kind_and_the_way_back_have_each_entry_of_it_once_and_in_order(
        places in proptest::collection::vec(0..2_usize, 0..40),
        limit in 1..6_usize,
    ) {
        let folder = mixed(&places);
        let expected: Vec<u64> = (1..).zip(&places).filter(|(_, place)| **place == 0).map(|(it, _)| it).collect();
        let newest = expected.last().copied().unwrap_or(0);
        let limit = NonZeroUsize::new(limit).unwrap();
        let (mut found, mut after) = (Vec::new(), 0);
        loop {
            let (numbers, told, end) = page(&folder, after, limit).unwrap();
            prop_assert_eq!(told, newest);
            after = numbers.last().copied().unwrap_or(after);
            found.extend(numbers);
            prop_assert_eq!(end == PageEnd::Newest, after == newest);
            if end == PageEnd::Newest {
                break;
            }
            prop_assert_eq!(end, PageEnd::Limit);
        }
        prop_assert_eq!(&found, &expected);

        let mut back = Vec::new();
        let mut up_to = u64::MAX;
        while let Some(number) = last(&folder, up_to).unwrap() {
            back.push(number);
            up_to = number - 1;
        }
        back.reverse();
        prop_assert_eq!(back, expected);
    }
}

#[test]
fn a_page_of_a_kind_has_as_many_entries_as_were_asked_for_and_never_more_than_the_longest() {
    const MOST: usize = Reader::LONGEST_PAGE;
    let folder = mixed(&[0; MOST + 1]);
    let all = MOST as u64 + 1;
    for (after, limit, last, end) in [
        (0, 1, 1, PageEnd::Limit),
        (0, MOST, all - 1, PageEnd::Limit),
        (0, MOST + 1, all - 1, PageEnd::Limit),
        (0, usize::MAX, all - 1, PageEnd::Limit),
        // The last one is on it, and the page is full.
        (1, MOST, all, PageEnd::Newest),
        (all - 3, 2, all - 1, PageEnd::Limit),
        (all, 1, all, PageEnd::Newest),
    ] {
        let expected = Vec::from_iter(after + 1..=last);
        let page = page(&folder, after, NonZeroUsize::new(limit).unwrap());
        assert_eq!(page, Ok((expected, all, end)), "{after} {limit}");
    }
}

#[test]
fn a_page_of_a_kind_with_big_bodies_ends_at_a_megabyte_and_the_next_goes_on() {
    let body = json!({ "words": "x".repeat(LONGEST_BODY - 100) });
    let big = Entry::of(act(&stamps().1, Of::<0>(body))).unwrap();
    let entries: Vec<_> = (0..70)
        .flat_map(|it| [big.clone(), of_kind(1, it)])
        .collect();
    let folder = stored(&entries);
    let (first, newest, end) = page(&folder, 0, ALL).unwrap();
    assert_eq!((newest, end), (139, PageEnd::Limit));
    assert!((60..66).contains(&first.len()), "{}", first.len());
    let (second, _, end) = page(&folder, *first.last().unwrap(), ALL).unwrap();
    assert_eq!(end, PageEnd::Newest);
    assert_eq!(
        [first, second].concat(),
        Vec::from_iter((1..140).step_by(2))
    );
}

#[test]
fn an_entry_that_was_altered_ends_the_page_and_the_ones_after_it_can_be_got() {
    let folder = mixed(&[0, 1, 0, 0, 1, 0]);
    other(
        &folder,
        "UPDATE base_journal SET body = '{}' WHERE sequence IN (2, 3)",
    );
    assert_eq!(page(&folder, 0, ALL), Ok((vec![1], 6, PageEnd::Damage)));
    assert_eq!(page(&folder, 1, ALL), damaged(3, Damage::Altered));
    assert_eq!(page(&folder, 3, ALL), Ok((vec![4, 6], 6, PageEnd::Newest)));
    assert_eq!(last(&folder, 3), damaged(3, Damage::Altered));
    assert_eq!(last(&folder, 2), Ok(Some(1)));
}

/// It is none of its kind any more, and nothing here says so. The check of the whole chain does.
#[test]
fn an_entry_whose_kind_was_altered_or_that_was_taken_away_is_passed_over_and_the_check_finds_it() {
    let to = KINDS[2];
    for (does, how) in [
        (
            format!("UPDATE base_journal SET kind = '{to}' WHERE sequence = 3"),
            Damage::Altered,
        ),
        (
            "DELETE FROM base_journal WHERE sequence = 3".to_owned(),
            Damage::Missing,
        ),
    ] {
        let folder = mixed(&[0, 1, 0, 0]);
        other(&folder, &does);
        assert_eq!(page(&folder, 0, ALL), Ok((vec![1, 4], 4, PageEnd::Newest)));
        assert_eq!(last(&folder, 3), Ok(Some(1)));
        let breaks = check(&folder).breaks;
        assert_eq!(breaks.len(), 1);
        assert_eq!((breaks[0].first, breaks[0].how), (3, how));
        // Whoever knows its number is told.
        let mut reader = plain(&folder);
        let moment = reader.transaction().unwrap();
        let entry = entry_of_kind(&moment, KINDS[0], 3).map(drop);
        assert_eq!(entry, damaged(3, how));
        let past_the_end = entry_of_kind(&moment, KINDS[0], 5).map(drop);
        assert_eq!(past_the_end, damaged(5, Damage::Missing));
    }
}

/// The page of the table with the newest entries as well, on which a newer one would be.
#[test]
fn an_entry_on_a_damaged_page_of_the_file_is_named_and_the_others_are_given() {
    let places: Vec<_> = (0..100).map(|number| number % 2).collect();
    for number in [51, 99] {
        let folder = mixed(&places).as_after_a_kill();
        let (_, on_it) = page_with(&folder, number);
        damage_page_of(&folder, number);
        let is_on_it = |it: &u64| on_it.contains(&it.cast_signed());
        let (lost, there): (Vec<u64>, Vec<u64>) = (1..100).step_by(2).partition(is_on_it);
        let (mut found, mut named, mut after) = (Vec::new(), Vec::new(), 0);
        while after < 99 {
            match page(&folder, after, ALL) {
                Ok((numbers, newest, _)) => {
                    assert_eq!(newest, 99);
                    after = *numbers.last().unwrap();
                    found.extend(numbers);
                }
                Err(NoEntry::Damaged(broken)) => {
                    assert_eq!(broken.how, Damage::Unreadable);
                    after = broken.sequence.unsigned_abs();
                    named.push(after);
                }
                Err(error) => panic!("{error}"),
            }
        }
        assert_eq!((found, named), (there, lost));
    }
}

/// Whoever asks for the newest entry judges by it whether the clock is right, and takes less for certain than whoever goes on
/// to the next entry: a number that only the index says is none that the entry has.
#[test]
fn a_row_that_the_file_does_not_give_is_an_error_of_the_store_to_the_newest_and_a_damaged_entry_here()
 {
    // The index has the entry, and nothing takes it out of there with the row.
    let takes_away = "PRAGMA writable_schema = ON;
         CREATE TEMP TABLE kept AS
             SELECT * FROM sqlite_schema WHERE type = 'index' AND tbl_name = 'base_journal';
         DELETE FROM sqlite_schema WHERE type = 'index' AND tbl_name = 'base_journal';
         PRAGMA writable_schema = RESET;
         DELETE FROM base_journal WHERE sequence = 51;
         PRAGMA writable_schema = ON;
         INSERT INTO sqlite_schema SELECT * FROM kept;
         PRAGMA writable_schema = RESET;";
    // Without STRICT the table takes any type.
    let is_no_number = "PRAGMA writable_schema = ON;
         UPDATE sqlite_schema SET sql = replace(sql, ') STRICT', ')') WHERE name = 'base_journal';
         PRAGMA writable_schema = RESET;
         UPDATE base_journal SET start = 'x' WHERE sequence = 51;
         PRAGMA writable_schema = ON;
         UPDATE sqlite_schema SET sql = sql || ' STRICT' WHERE name = 'base_journal';";
    let places: Vec<_> = (0..100).map(|number| usize::from(number > 50)).collect();
    let is = |spoils: &dyn Fn(&Folder), how| {
        let folder = mixed(&places).as_after_a_kill();
        let mut reader = plain(&folder);
        let whole = newest_entry(&reader.transaction().unwrap(), KINDS[0]);
        assert_eq!(whole.unwrap().unwrap().sequence, 51);
        drop(reader);
        spoils(&folder);
        let mut reader = plain(&folder);
        let moment = reader.transaction().unwrap();
        let newest = newest_entry(&moment, KINDS[0]);
        let is_of_the_store = matches!(&newest, Err(NoEntry::Store(StoreError::Sqlite(_))));
        assert!(is_of_the_store, "{newest:?}");
        assert_eq!(last_of_kind(&moment, KINDS[0], u64::MAX), damaged(51, how));
    };
    let page = |folder: &Folder| {
        damage_page_of(folder, 51);
    };
    is(&page, Damage::Unreadable);
    is(&|folder| drop(tamper(folder, takes_away)), Damage::Missing);
    is(
        &|folder| drop(tamper(folder, is_no_number)),
        Damage::Unreadable,
    );
}

/// Changes one byte of the record that the index by the kinds has for an entry, as a disk does. A record is its kind and twice
/// the number: SQLite searches by the first, and gives the second.
fn spoil_the_record(whole: &[u8], kind: &str, number: u8, byte: usize, to: u8) -> Vec<u8> {
    let record = [kind.as_bytes(), &[number, number]].concat();
    let is_there = |at: &usize| whole[*at..].starts_with(&record);
    let mut places = (0..whole.len()).filter(is_there);
    let place = places.next().unwrap();
    assert_eq!(places.next(), None);
    let mut file = whole.to_vec();
    file[place + byte] = to;
    file
}

/// Every answer of the reader of the kind is the right one, or it is the error of the store. Gives how many were the error.
fn wrong_answers_are_errors(folder: &Folder, kind: &str, right: &[u64], what: &str) -> usize {
    let mut reader = plain(folder);
    let moment = reader.transaction().unwrap();
    let is_told = |error: NoEntry| match error {
        NoEntry::Store(StoreError::Sqlite(words)) if words.contains("does not agree") => (),
        other => panic!("{what}: {other}"),
    };
    let mut errors = 0;
    let newest = right.last().copied().unwrap_or(0);
    for place in 0..=newest + 2 {
        let behind: Vec<u64> = right.iter().copied().filter(|it| *it > place).collect();
        for limit in [1, 3, usize::MAX] {
            let limit = NonZeroUsize::new(limit).unwrap();
            match page_of_kind(&moment, kind, place, limit) {
                Ok(page) => {
                    let numbers: Vec<u64> = page.entries.iter().map(|it| it.sequence).collect();
                    assert!(behind.starts_with(&numbers), "{what}: {place} {numbers:?}");
                    let is_all = numbers.len() == behind.len();
                    assert_eq!(page.end == PageEnd::Newest, is_all, "{what}: {place}");
                    assert_eq!(page.newest, newest, "{what}: {place}");
                    errors += usize::from(page.end == PageEnd::Damage);
                }
                Err(error) => {
                    is_told(error);
                    errors += 1;
                }
            }
        }
        match last_of_kind(&moment, kind, place) {
            Ok(entry) => {
                let last = right.iter().copied().rfind(|it| *it <= place);
                assert_eq!(entry.map(|it| it.sequence), last, "{what}: up to {place}");
            }
            Err(error) => {
                is_told(error);
                errors += 1;
            }
        }
    }
    errors
}

/// Each record of the kind and of those beside it says each other number once, to a search and to whoever reads it, and once
/// it is of the kind before and of the kind after.
#[test]
fn no_wrong_record_of_the_index_hides_an_entry_from_anybody_who_is_not_told() {
    let places = [0, 1, 1, 2, 1, 1, 0, 1, 1, 2, 1, 0];
    let folder = mixed(&places).as_after_a_kill();
    let whole = fs::read(folder.file()).unwrap();
    let right: Vec<u64> = (1..)
        .zip(places)
        .filter(|(_, it)| *it == 1)
        .map(|(it, _)| it)
        .collect();
    assert_eq!(
        wrong_answers_are_errors(&folder, KINDS[1], &right, "whole"),
        0
    );
    let letter = KINDS[1].len() - 1;
    // The number 1 is in no byte of its own.
    for (number, place) in (2..).zip(&places[1..]) {
        let kind = KINDS[*place];
        let numbers = [letter + 1, letter + 2].map(|byte| (byte, 0..=14));
        for (byte, to) in [
            (letter, b'a'..=b'c'),
            numbers[0].clone(),
            numbers[1].clone(),
        ] {
            for to in to {
                let file = spoil_the_record(&whole, kind, number, byte, to);
                if file == whole {
                    continue;
                }
                fs::write(folder.file(), file).unwrap();
                let what = format!("the record of {number} has {to} at {byte}");
                let errors = wrong_answers_are_errors(&folder, KINDS[1], &right, &what);
                // One that says the number to nobody but a search can be where it belongs all the same.
                let is_met = *place == 1 && byte != letter + 1;
                assert!(errors > 0 || !is_met, "{what}");
            }
        }
    }
}

/// The files in which one record on this page of an index is a wrong one: its kind is no text any more, or one before or behind
/// all others, its number is NULL, or its place on the page leads to another record. Only each `step`th record is spoiled, and
/// a copy is one of each `step`th.
///
/// On a page above others there are no copies. A place there leads to a page as well, so that one would be gone as a whole.
/// SQLite's own check finds that, and nobody here does.
fn wrong_records(whole: &[u8], page: usize, step: usize) -> Vec<(String, Vec<u8>)> {
    let two = |at: usize| usize::from(whole[at]) * 256 + usize::from(whole[at + 1]);
    let page = page * PAGE;
    // A page above others has the number of one before each record, and one more in its head.
    let (head, before) = match whole[page] {
        2 => (12, 4),
        10 => (8, 0),
        other => panic!("{other} is no page of an index"),
    };
    let places = (0..two(page + 3)).map(|it| page + head + 2 * it);
    let places: Vec<usize> = places.step_by(step).collect();
    let mut files = Vec::new();
    let mut spoil = |what: String, at: usize, to: &[u8]| {
        let mut file = whole.to_vec();
        file[at..at + to.len()].copy_from_slice(to);
        files.push((what, file));
    };
    for &place in &places {
        // The length of the record and that of its head come before the types: a text of fourteen bytes, and a number.
        let types = page + two(place) + before + 2;
        assert_eq!(whole[types], 13 + 2 * 14);
        spoil(format!("{place} has no text"), types, &[12 + 2 * 14]);
        spoil(format!("{place} has no number"), types + 1, &[0]);
        for first in ["a", "z"] {
            spoil(
                format!("{place} has a kind in {first}"),
                types + 3,
                first.as_bytes(),
            );
        }
        let is_above = before > 0;
        for &other in places.iter().filter(|it| **it != place && !is_above) {
            let copy = &whole[other..other + 2];
            spoil(format!("{place} leads to {other}"), place, copy);
        }
    }
    files
}

/// Each record of a small index, whatever its kind is, to whoever reads any of the kinds.
#[test]
fn no_record_that_is_as_another_one_or_of_another_type_hides_an_entry() {
    let places = [0, 2, 2, 1, 0, 1, 1, 0];
    let folder = mixed(&places).as_after_a_kill();
    let whole = fs::read(folder.file()).unwrap();
    let rights = [0, 1, 2].map(|kind| {
        let of_it = (1..).zip(places).filter(|(_, it)| *it == kind);
        of_it.map(|(number, _)| number).collect::<Vec<u64>>()
    });
    for (what, file) in wrong_records(&whole, root_of(&folder, "base_journal_by_kind"), 1) {
        fs::write(folder.file(), file).unwrap();
        let errors = KINDS.iter().zip(&rights);
        let errors =
            errors.map(|(kind, right)| wrong_answers_are_errors(&folder, kind, right, &what));
        assert!(errors.sum::<usize>() > 0, "{what}");
    }
}

/// Whoever follows a kind from its beginning, and whoever looks back from each of `places`, has all or is told.
fn has_all_or_is_told(folder: &Folder, kind: &str, right: &[u64], places: &[u64], what: &str) {
    let mut reader = plain(folder);
    let moment = reader.transaction().unwrap();
    let (mut found, mut after) = (Vec::new(), 0);
    let is_told = loop {
        // It goes round for ever if an answer leads back.
        assert!(found.len() <= right.len(), "{what}");
        match page_of_kind(&moment, kind, after, NonZeroUsize::new(100).unwrap()) {
            Ok(page) => {
                found.extend(page.entries.iter().map(|it| it.sequence));
                after = found.last().copied().unwrap_or(after);
                if page.end == PageEnd::Newest {
                    break false;
                }
            }
            Err(error) => {
                assert!(matches!(error, NoEntry::Store(_)), "{what}: {error}");
                break true;
            }
        }
    };
    assert!(right.starts_with(&found), "{what}: {found:?}");
    assert!(is_told || found == right, "{what}: {found:?}");
    for place in places {
        match last_of_kind(&moment, kind, *place) {
            Ok(last) => {
                let expected = right.iter().rfind(|it| *it <= place);
                assert_eq!(last.map(|it| it.sequence).as_ref(), expected, "{what}");
            }
            Err(error) => assert!(matches!(error, NoEntry::Store(_)), "{what}: {error}"),
        }
    }
}

/// The index has pages above its pages then, and a search begins at the records there.
#[test]
fn no_wrong_record_of_a_large_index_hides_an_entry_either() {
    let places: Vec<usize> = (0..500).map(|number| [1, 0, 1, 2][number % 4]).collect();
    let folder = mixed(&places).as_after_a_kill();
    let whole = fs::read(folder.file()).unwrap();
    let right: Vec<u64> = (1..=500).step_by(2).collect();
    let letter = KINDS[1].len() - 1;
    for number in (129..500_u64).step_by(2) {
        let bytes = u16::try_from(number).unwrap().to_be_bytes();
        let record = [KINDS[1].as_bytes(), &bytes, &bytes].concat();
        let place = whole
            .windows(record.len())
            .position(|it| it == record)
            .unwrap();
        for (byte, to) in [
            (letter, b'a'),
            (letter, b'c'),
            (letter + 1, 0),
            (letter + 3, 0),
        ] {
            let mut file = whole.clone();
            if std::mem::replace(&mut file[place + byte], to) == to {
                continue;
            }
            fs::write(folder.file(), file).unwrap();
            let what = format!("{number} {byte} {to}");
            has_all_or_is_told(&folder, KINDS[1], &right, &[number], &what);
        }
    }

    let root = root_of(&folder, "base_journal_by_kind");
    let above = &whole[root * PAGE..][..PAGE];
    // The last of the pages below it, whose number is in its head.
    let last = above[8..12]
        .iter()
        .fold(0, |page, it| page * 256 + usize::from(*it))
        - 1;
    let mut files = wrong_records(&whole, root, 1);
    files.extend(wrong_records(&whole, last, 40));
    for (what, file) in files {
        fs::write(folder.file(), file).unwrap();
        for (kind, first, step) in [(0, 2, 4), (1, 1, 2), (2, 4, 4)] {
            let right: Vec<u64> = (first..=500).step_by(step).collect();
            let places = [0, 1, 250, 499, u64::MAX];
            has_all_or_is_told(&folder, KINDS[kind], &right, &places, &what);
        }
    }
}

/// Two wrong records beside each other: the first says too much, and nobody can read the one that would tell.
#[test]
fn a_number_is_not_taken_when_the_record_behind_it_cannot_be_read() {
    let folder = mixed(&[0; 9]).as_after_a_kill();
    let whole = fs::read(folder.file()).unwrap();
    let place = |number: u8| {
        let record = [KINDS[0].as_bytes(), &[number, number]].concat();
        whole
            .windows(record.len())
            .position(|it| it == record)
            .unwrap()
    };
    let mut file = whole.clone();
    // The record of 5 says 8, and that of 6 has a type of its number that SQLite does not know.
    file[place(5) + KINDS[0].len() + 1] = 8;
    file[place(6) - 1] = 0;
    fs::write(folder.file(), file).unwrap();
    assert_eq!(
        page(&folder, 0, ALL),
        Ok((vec![1, 2, 3, 4], 9, PageEnd::Damage))
    );
}

/// Whoever has a wrong number from somewhere else, and not from the index.
#[test]
fn an_entry_of_another_kind_is_given_to_nobody_and_nobody_is_told_that_it_was_altered() {
    let folder = mixed(&[1, 0, 1]);
    let mut reader = plain(&folder);
    let moment = reader.transaction().unwrap();
    let of = |kind, sequence| entry_of_kind(&moment, kind, sequence).map(|entry| entry.sequence);
    assert_eq!(of(KINDS[0], 1), Err(NoEntry::OtherKind(1)));
    assert_eq!((of(KINDS[1], 1), of(KINDS[0], 2)), (Ok(1), Ok(2)));
    let words = of(KINDS[0], 1).unwrap_err().to_string();
    assert_eq!(
        words,
        "the entry 1 of the node journal is of another kind than the one that was asked for"
    );
}

/// As an error of the disk does. SQLite would read on, and what it gives then is of another moment.
#[test]
fn after_the_end_of_its_transaction_nobody_gets_an_entry_from_a_moment() {
    let folder = mixed(&[0, 0]);
    let mut reader = plain(&folder);
    let moment = reader.transaction().unwrap();
    let ask = || {
        [
            page_of_kind(&moment, KINDS[0], 0, ALL).map(drop),
            last_of_kind(&moment, KINDS[0], u64::MAX).map(drop),
            entry_of_kind(&moment, KINDS[0], 1).map(drop),
        ]
    };
    assert_eq!(ask(), [Ok(()), Ok(()), Ok(())]);
    moment.execute_batch("ROLLBACK").unwrap();
    for answer in ask() {
        let is_told = matches!(&answer, Err(NoEntry::Store(StoreError::Sqlite(_))));
        assert!(is_told, "{answer:?}");
    }
}

#[test]
fn a_kind_is_found_by_its_index_and_nothing_is_sorted() {
    let folder = mixed(&[0]);
    for (question, range) in [
        (AFTER, "kind=? AND sequence>?"),
        (NEAREST[0], "kind=? AND sequence<?"),
        (NEAREST[1], "kind=? AND sequence>?"),
        (ENDS[0], "kind=?"),
        (ENDS[1], "kind=?"),
        (BESIDE[0], "kind<?"),
        (BESIDE[1], "kind>?"),
    ] {
        let reader = plain(&folder);
        let mut plan = reader
            .prepare(&format!("EXPLAIN QUERY PLAN {question}"))
            .unwrap();
        // The plan is the same whatever is asked for.
        let steps = plan.raw_query().mapped(|row| row.get("detail"));
        let steps: Vec<String> = steps.map(Result::unwrap).collect();
        let expected =
            format!("SEARCH base_journal USING COVERING INDEX base_journal_by_kind ({range})");
        assert_eq!(steps, [expected]);
    }
}

/// How many steps SQLite takes for the end of the kind, a page of it and the way back.
fn steps(folder: &Folder) -> [u64; 3] {
    let mut reader = plain(folder);
    let steps = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&steps);
    let count = move || {
        counted.fetch_add(1, Ordering::Relaxed);
        false
    };
    reader.progress_handler(1, Some(count)).unwrap();
    let moment = reader.transaction().unwrap();
    let after = |ask: &dyn Fn()| {
        ask();
        steps.swap(0, Ordering::Relaxed)
    };
    [
        after(&|| drop(newest_entry(&moment, KINDS[0]).unwrap())),
        after(&|| drop(page_of_kind(&moment, KINDS[0], 0, ALL).unwrap())),
        after(&|| drop(last_of_kind(&moment, KINDS[0], 2).unwrap())),
    ]
}

#[test]
fn ten_thousand_entries_of_other_kinds_after_the_newest_of_a_kind_cost_no_step_more() {
    // Two of another kind are asked for at the end of this one.
    let few = [0, 0, 1, 1, 0];
    let mut many = few.to_vec();
    many.extend([1; 10_000]);
    assert_eq!(steps(&mixed(&few)), steps(&mixed(&many)));
}
