//! That rows which are not where SQLite looks for them hold back nothing that it can find.

use super::*;
use crate::journal::check::Entries;

/// The disk has another number for the third of five rows. SQLite looks for a row by halves, so it does not find the two
/// after it either, and gives a row of the number 9 for the next one. That none of the three is there is one error.
#[test]
fn a_row_that_is_out_of_its_place_does_not_lead_past_the_newest_entry() {
    let folder = so_many(5);
    let page = page_with(&folder, 3).0;
    renumber(&folder, page, 3, 9);
    let found = follow(&reader(&folder), after(0), 9);
    assert_eq!(found.damaged, [(3, Damage::Missing, 6)]);
    assert_eq!(numbers(&found.entries), [1, 2]);
}

/// So many entries on one page. Each says its number as `<number>`.
fn so_many(count: u8) -> Folder {
    let entries: Vec<Entry> = (1..=count).map(|it| entry(&format!("<{it}>"))).collect();
    stored(&entries)
}

/// Gives the row at this place of a page of the table another number, as the disk would. The first has the place 1.
fn renumber(folder: &Folder, page: usize, place: u8, number: u8) {
    let mut file = fs::read(folder.file()).unwrap();
    let page = &mut file[page * PAGE..][..PAGE];
    // The places of the rows are after the eight bytes of the head, and a row begins with two bytes for its length.
    let at = 6 + 2 * usize::from(place);
    let row = usize::from(page[at]) * 256 + usize::from(page[at + 1]);
    // A number above that takes two bytes.
    assert!(page[row + 2].max(number) < 128);
    page[row + 2] = number;
    fs::write(folder.file(), file).unwrap();
}

/// The number of any one row is another than it was: a lower one, a higher one, or that of another row. What SQLite finds
/// by its number is given, and each other number is heard of, by itself or as one of those up to which an error says that
/// there is none.
#[test]
fn whatever_number_a_row_has_every_entry_that_can_be_found_is_given_and_every_other_is_named() {
    for count in [1, 5, 12] {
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
                let is_newest = place == count && number > count;
                let newest = if is_newest { number } else { count };
                let all: Vec<u64> = (1..=newest.into()).collect();
                assert_eq!(given_or_named(&found), all, "{what}");
                // Whoever had read all of it before is not ahead.
                let at_the_end = reader.page(after(count.into()), at_most(1));
                assert!(!matches!(at_the_end, Err(NoPage::Ahead { .. })), "{what}");
            }
        }
    }
}

/// The number of each entry, and each number of which an error says that it is damaged or that none is there.
fn given_or_named(found: &Followed) -> Vec<u64> {
    let named = found.damaged.iter();
    let named = named.flat_map(|(at, _, next)| at.unsigned_abs()..*next);
    let mut all: Vec<u64> = named.chain(numbers(&found.entries)).collect();
    all.sort_unstable();
    all
}

/// The numbers for which SQLite finds a row with the right hash.
fn that_can_be_found(folder: &Folder) -> Vec<u64> {
    let raw = read(folder);
    let moment = raw.unchecked_transaction().unwrap();
    let mut entries = Entries::of(&moment).unwrap();
    let mut can_be = |it: &i64| matches!(entries.read(*it, |_| ()), Ok(Some(())));
    let found = (1..=130).filter(|it| can_be(it));
    found.map(i64::unsigned_abs).collect()
}

/// Two rows of eight. With each of these pairs the table gives a wrong answer to which entry is next or which is the
/// newest, and it looks like a right one.
#[test]
fn two_rows_out_of_their_places_hold_back_nothing_that_can_be_found() {
    let whole = so_many(8);
    let page = page_with(&whole, 1).0;
    for pair in [
        [(2, 5), (5, 1)],
        [(2, 7), (7, 2)],
        [(2, 8), (8, 1)],
        [(7, 1), (8, 2)],
        [(7, 1), (8, 7)],
        [(7, 4), (8, 5)],
    ] {
        let folder = whole.as_after_a_kill();
        for (place, number) in pair {
            renumber(&folder, page, place, number);
        }
        let found = follow(&reader(&folder), after(0), 4);
        let given = numbers(&found.entries);
        assert_eq!(given, that_can_be_found(&folder), "{pair:?}");
        assert_eq!(given_or_named(&found), [1, 2, 3, 4, 5, 6, 7, 8], "{pair:?}");
    }
}

/// The entries 1 to 4 and 85 to 100 on one page, with its number and theirs.
fn with_a_wide_hole() -> (Folder, usize, Vec<i64>) {
    let folder = a_hundred();
    let hole = "DELETE FROM base_journal WHERE sequence BETWEEN 5 AND 84; VACUUM";
    drop(tamper(&folder, hole));
    let (page, on_it) = page_with(&folder, 90);
    assert_eq!(on_it.len(), 20);
    (folder, page, on_it)
}

/// Behind a hole that is wider than what is looked for number by number, the table is asked which entry is next. One row
/// of the page there has a higher number than it had, or a lower one.
#[test]
fn a_row_out_of_its_place_behind_a_wide_hole_holds_back_nothing_that_can_be_found() {
    let (whole, page, on_it) = with_a_wide_hole();
    for place in 1..=u8::try_from(on_it.len()).unwrap() {
        for number in [3, 60, 100] {
            let folder = whole.as_after_a_kill();
            renumber(&folder, page, place, number);
            let given = numbers(&follow(&reader(&folder), after(0), 9).entries);
            assert_eq!(given, that_can_be_found(&folder), "{place} is {number}");
        }
    }
}

/// The second row has the number 99, so the numbers from 2 to 66 are looked for one by one. The way back from 99 leads to
/// the row 99, which has the number 66 now and is not found by it. The entries 85 to 98 are between the two.
#[test]
fn a_way_back_to_a_number_that_was_looked_for_in_vain_is_none() {
    let (folder, page, _) = with_a_wide_hole();
    renumber(&folder, page, 2, 99);
    renumber(&folder, page, 19, 66);
    let given = numbers(&follow(&reader(&folder), after(0), 9).entries);
    assert_eq!(given, that_can_be_found(&folder));
    assert!(given.ends_with(&[97, 98, 100]), "{given:?}");
}

/// Neither the end of the table nor the index can be trusted by itself then.
#[test]
fn a_row_out_of_its_place_and_a_bad_index_hold_back_nothing_while_the_last_row_is_the_highest() {
    let whole = a_hundred();
    damage_the_index_by_kind(&whole);
    let with = |row: i64, number: u8| {
        let folder = whole.as_after_a_kill();
        let (page, on_it) = page_with(&folder, row);
        let place = (1..).zip(on_it).find(|(_, it)| *it == row).unwrap().0;
        renumber(&folder, page, place, number);
        folder
    };
    for (row, number) in [(60, 70), (60, 50), (95, 90), (99, 98)] {
        let found = follow(&reader(&with(row, number)), after(0), 9);
        let next = row.unsigned_abs() + 1;
        assert_eq!(found.damaged, [(row, Damage::Missing, next)], "{number}");
        assert_eq!(found.entries.len(), 99, "{row} is {number}");
    }
    // For all that the rows say it is the last one that was lowered. Here it is so the second time, and nobody is told
    // that 99 is the end.
    for (row, number) in [(45, 120), (100, 99)] {
        let refused = reader(&with(row, number)).page(after(0), at_most(9));
        assert!(matches!(refused, Err(NoPage::Store(_))), "{refused:?}");
    }
}

/// The page before it is damaged, so nothing shows that it is out of its place.
#[test]
fn a_row_alone_at_the_end_does_not_say_which_entry_is_the_newest() {
    let whole = a_hundred();
    let last = page_with(&whole, 100).1[0];
    let but_one = format!("DELETE FROM base_journal WHERE sequence > {last}; VACUUM");
    drop(tamper(&whole, &but_one));
    let (page, on_it) = page_with(&whole, last);
    assert_eq!(on_it, [last]);
    let (page_before, on_it) = page_with(&whole, last - 1);
    for number in [30, 120] {
        let folder = whole.as_after_a_kill();
        renumber(&folder, page, 1, number);
        damage_page(&folder, page_before);
        let page = reader(&folder).page(after(0), at_most(1000)).unwrap();
        assert_eq!(page.cursor.after, on_it[0].unsigned_abs() - 1, "{number}");
        assert_eq!(page.newest, last.unsigned_abs(), "{number}");
        assert_eq!(page.end, PageEnd::Damage, "{number}");
        damage_the_index_by_kind(&folder);
        let refused = reader(&folder).page(after(0), at_most(1000));
        assert!(matches!(refused, Err(NoPage::Store(_))), "{number}");
    }
}

/// The only record of the index by the kinds has a damaged head. SQLite takes one byte of it for a length when it
/// compares, and two when it gives the kind back. So it finds `zzz`, which is higher than `b`, and says `b`, each time.
#[test]
fn a_kind_that_the_index_gives_again_and_again_comes_to_an_end() {
    let folder = stored(&[bare()]);
    let long = "k".repeat(400);
    drop(tamper(
        &folder,
        &format!("UPDATE base_journal SET kind = '{long}'"),
    ));
    let mut file = fs::read(folder.file()).unwrap();
    let has_it = |page: &[u8]| page.windows(400).any(|it| it == long.as_bytes());
    let page_of = |file: &[u8], of: u8| {
        let mut pages = file.chunks(PAGE);
        pages.position(|page| page[0] == of && has_it(page))
    };
    let index = page_of(&file, 10).unwrap() * PAGE;
    let table = page_of(&file, 13).unwrap();
    // The place of the first record is after the eight bytes of the head, and two bytes for its length are before it.
    let record = usize::from(file[index + 8]) * 256 + usize::from(file[index + 9]) + 2;
    let record = &mut file[index + record..][..200];
    record.fill(0);
    record[0] = 0x81;
    // A text of three bytes, and one of one byte.
    record[1..3].copy_from_slice(&[13 + 2 * 3, 13 + 2]);
    record[129..132].copy_from_slice(b"zzz");
    record[147] = b'b';
    fs::write(folder.file(), file).unwrap();
    // So that the index is asked.
    damage_page(&folder, table);

    let mut reader = reader(&folder);
    let mut steps = 0;
    let stop = move || {
        steps += 1;
        steps > 100
    };
    reader
        .connection()
        .progress_handler(1000, Some(stop))
        .unwrap();
    let page = reader.page(after(0), at_most(9)).unwrap();
    assert_eq!((page.newest, page.end), (0, PageEnd::Newest));
}
