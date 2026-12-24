//! That the entries of one kind come back in their order whatever lies between them, and what it costs.

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use proptest::prelude::*;

use super::super::of_kind::{AFTER, UP_TO};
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
    let mut reader = read(folder);
    let page = page_of_kind(&reader.transaction().unwrap(), KINDS[0], after, limit)?;
    let numbers = page.entries.iter().map(|entry| entry.sequence);
    Ok((numbers.collect(), page.newest, page.end))
}

/// The number of the last entry of that kind up to this one.
fn last(folder: &Folder, up_to: u64) -> Result<Option<u64>, NoEntry> {
    let mut reader = read(folder);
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
        let mut reader = read(&folder);
        let moment = reader.transaction().unwrap();
        let entry = entry_of_kind(&moment, KINDS[0], 3).map(drop);
        assert_eq!(entry, damaged(3, how));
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
        let mut reader = read(&folder);
        let whole = newest_entry(&reader.transaction().unwrap(), KINDS[0]);
        assert_eq!(whole.unwrap().unwrap().sequence, 51);
        drop(reader);
        spoils(&folder);
        let mut reader = read(&folder);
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

/// That entry is whole, and only its kind says that it was not asked for.
#[test]
fn an_index_that_leads_to_an_entry_of_another_kind_gives_that_entry_to_nobody() {
    let folder = mixed(&[1, 0, 1]).as_after_a_kill();
    let mut file = fs::read(folder.file()).unwrap();
    let record = [KINDS[0].as_bytes(), &[2, 2]].concat();
    let is_there = |at: &usize| file[*at..].starts_with(&record);
    let place = (0..file.len()).find(is_there).unwrap();
    file[place + record.len() - 1] = 3;
    fs::write(folder.file(), file).unwrap();
    assert_eq!(page(&folder, 0, ALL), damaged(3, Damage::Altered));
    assert_eq!(last(&folder, u64::MAX), damaged(3, Damage::Altered));
    // And so does whoever has a wrong number from somewhere else.
    let mut reader = read(&folder);
    let moment = reader.transaction().unwrap();
    let of = |kind, sequence| entry_of_kind(&moment, kind, sequence).map(|entry| entry.sequence);
    assert_eq!(of(KINDS[0], 1), damaged(1, Damage::Altered));
    assert_eq!((of(KINDS[1], 1), of(KINDS[0], 2)), (Ok(1), Ok(2)));
}

/// The number in one record of the index is another one than that which the index is sorted by.
#[test]
fn an_index_that_leads_back_is_an_error_and_nobody_goes_round_in_it() {
    for wrong in [1, 5] {
        let folder = mixed(&[0, 0, 0, 0, 1]).as_after_a_kill();
        let mut file = fs::read(folder.file()).unwrap();
        let record = [KINDS[0].as_bytes(), &[3, 3]].concat();
        let is_there = |at: &usize| file[*at..].starts_with(&record);
        let place = (0..file.len()).find(is_there).unwrap();
        file[place + record.len() - 1] = wrong;
        fs::write(folder.file(), file).unwrap();

        assert_eq!(page(&folder, 0, ALL), Ok((vec![1, 2], 4, PageEnd::Damage)));
        let next = page(&folder, 2, ALL);
        let is_told = matches!(&next, Err(NoEntry::Store(StoreError::Sqlite(_))));
        assert!(is_told, "{wrong}: {next:?}");
        assert_eq!(page(&folder, 3, ALL), Ok((vec![4], 4, PageEnd::Newest)));
        if wrong == 5 {
            let back = last(&folder, 3);
            let is_told = matches!(&back, Err(NoEntry::Store(StoreError::Sqlite(_))));
            assert!(is_told, "{back:?}");
        }
    }
}

/// The record that SQLite ends at says a lower number than the last one that was given.
#[test]
fn an_index_whose_last_record_is_wrong_does_not_say_that_there_is_more_for_ever() {
    let folder = mixed(&[0, 0, 0]).as_after_a_kill();
    let mut file = fs::read(folder.file()).unwrap();
    let record = [KINDS[0].as_bytes(), &[3, 3]].concat();
    let is_there = |at: &usize| file[*at..].starts_with(&record);
    let place = (0..file.len()).find(is_there).unwrap();
    file[place + record.len() - 1] = 1;
    fs::write(folder.file(), file).unwrap();
    // It is taken for the newest one, and the page ends there.
    assert_eq!(page(&folder, 0, ALL), Ok((vec![1], 1, PageEnd::Newest)));
    assert_eq!(page(&folder, 1, ALL), Ok((vec![], 1, PageEnd::Newest)));
}

#[test]
fn a_kind_is_found_by_its_index_and_nothing_is_sorted() {
    let folder = mixed(&[0]);
    for question in [AFTER, UP_TO] {
        let reader = read(&folder);
        let mut plan = reader
            .prepare(&format!("EXPLAIN QUERY PLAN {question}"))
            .unwrap();
        let steps = plan.query_map((KINDS[0], 1), |row| row.get("detail"));
        let steps: Vec<String> = steps.unwrap().map(Result::unwrap).collect();
        let range = if question == AFTER {
            "sequence>?"
        } else {
            "sequence<?"
        };
        let expected = format!(
            "SEARCH base_journal USING COVERING INDEX base_journal_by_kind (kind=? AND {range})"
        );
        assert_eq!(steps, [expected]);
    }
}

/// How many steps SQLite takes for the end of the kind, a page of it and the way back.
fn steps(folder: &Folder) -> [u64; 3] {
    let mut reader = read(folder);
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
    let few = [0, 0, 1, 0];
    let mut many = few.to_vec();
    many.extend([1; 10_000]);
    assert_eq!(steps(&mixed(&few)), steps(&mixed(&many)));
}
