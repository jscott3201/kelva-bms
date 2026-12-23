//! That an index of the kinds that says something wrong hides nothing from a check.

use super::*;

/// The kind of the entries of [`a_hundred`].
const SEEN: &str = "base.example.seen";

/// Lets the index of [`a_hundred`] have only so many records, the first ones. It can still be read to its end.
fn cut_the_index(folder: &Folder, left: u8) {
    let root = root_of(folder, "base_journal_by_kind");
    let mut file = fs::read(folder.file()).unwrap();
    let head = &mut file[root * PAGE..][..5];
    // A page without others below it, and the count of its records.
    assert_eq!((head[0], head[3]), (10, 0));
    head[4] = left;
    fs::write(folder.file(), file).unwrap();
}

/// Nothing says which entries the page had, so the break has no last number. It is there on every day, with the same first
/// one, and whoever goes on from the end is told again.
#[test]
fn a_last_page_that_cannot_be_read_is_named_although_the_index_ends_before_it() {
    let whole = a_hundred();
    let first = page_with(&whole, 100).1[0];
    let before = first - 1;
    let at = |how| (before, Some(before), how);
    let page = (first, None, UNREADABLE);
    for (does, expected) in [
        (String::new(), vec![page]),
        (ALTER.to_owned(), vec![at(Damage::Altered), page]),
        (GARBLE.to_owned(), vec![at(UNREADABLE), page]),
        // It is not known whether it was on the page.
        (REMOVE.to_owned(), vec![(before, None, UNREADABLE)]),
    ] {
        let folder = whole.as_after_a_kill();
        if !does.is_empty() {
            drop(tamper(&folder, &format!("{does} = {before}")));
        }
        damage_page_of(&folder, 100);
        for left in [before - 1, 30, 0] {
            let folder = folder.as_after_a_kill();
            cut_the_index(&folder, u8::try_from(left).unwrap());
            let reader = read(&folder);
            let (found, steps) = found_in_steps(&reader, 9);
            assert_eq!(found, expected, "{does}, {left}");
            assert!(steps < 110, "{steps}");
            let end = walk(&reader, ChainPlace::BEGINNING, 1, || false).place;
            let again = walk(&reader, end, 1, || false);
            assert_eq!(named(&again.breaks), expected[expected.len() - 1..]);
        }
    }
}

/// The page is one break then, up to the last number that the index has. The number after it is on the page as well, for all
/// that SQLite can say, and is no second one.
#[test]
fn a_last_page_that_cannot_be_read_is_one_break_up_to_the_end_of_the_index() {
    let folder = a_hundred();
    let first = damage_page_of(&folder, 100);
    for last in [100, 99, first] {
        cut_the_index(&folder, u8::try_from(last).unwrap());
        let reader = read(&folder);
        let (found, steps) = found_in_steps(&reader, 1);
        assert_eq!(found, [(first, Some(last), UNREADABLE)]);
        assert!(steps < 110, "{steps}");
        let end = walk(&reader, ChainPlace::BEGINNING, 1, || false).place;
        assert_eq!(walk(&reader, end, 1, || false).breaks, []);
    }
}

/// The entry before it was read before the page was damaged. So no break has the page.
#[test]
fn a_page_that_is_damaged_after_a_check_is_named_by_one_that_goes_on_from_the_end() {
    let folder = a_hundred();
    let end = check(&folder).place;
    damage_page_of(&folder, 100);
    let checked = walk(&read(&folder), end, 1, || false);
    assert_eq!(named(&checked.breaks), [(101, None, UNREADABLE)]);

    // It is the only one, and nothing can be read at all.
    let folder = so_many(5);
    damage_page(&folder, root_of(&folder, "base_journal"));
    cut_the_index(&folder, 0);
    let (found, _) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, [(1, None, UNREADABLE)]);
}

/// The table says so at a number at which there is no entry, or none that can be read.
#[test]
fn a_check_goes_on_past_the_end_of_an_index_that_has_lost_records() {
    for (does, how) in [(GARBLE, UNREADABLE), (REMOVE, MISSING)] {
        let folder = a_hundred();
        drop(tamper(&folder, &format!("{does} = 50; {ALTER} = 70")));
        let first = damage_page_of(&folder, 100);
        cut_the_index(&folder, 40);
        let (found, _) = found_in_steps(&read(&folder), 1);
        let expected = [
            (50, Some(50), how),
            (70, Some(70), Damage::Altered),
            (first, None, UNREADABLE),
        ];
        assert_eq!(found, expected);
    }
}

/// The index says a number far behind the page, or has lost all that are near. The table cannot say what is next on the
/// page, and still has entries before that number.
#[test]
fn a_wrong_number_from_the_index_leads_past_no_entry_behind_a_damaged_page() {
    let whole = a_hundred();
    drop(tamper(&whole, &format!("{ALTER} IN (25, 35)")));
    let last = page_with(&whole, 1).1.last().copied();
    damage_page_of(&whole, 1);
    for lost in [true, false] {
        let folder = whole.as_after_a_kill();
        if lost {
            cut_the_index(&folder, 5);
        } else {
            damage_the_record_of(&folder, SEEN, 5, 34);
        }
        let (found, steps) = found_in_steps(&read(&folder), 50);
        let altered = |number| (number, Some(number), Damage::Altered);
        assert_eq!(found, [(1, last, UNREADABLE), altered(25), altered(35)]);
        assert!(steps < 110, "{steps}");
    }
}

/// Either of the two bytes of a record that say what its numbers are says something else. That is damage, and no error of the
/// store.
#[test]
fn a_number_in_the_index_that_is_none_any_more_does_not_end_the_check() {
    let whole = a_hundred();
    drop(tamper(&whole, &format!("{GARBLE} = 50")));
    let file = fs::read(whole.file()).unwrap();
    let record = [&[1, 1], SEEN.as_bytes(), &[51, 51]].concat();
    let at = file.windows(record.len()).position(|it| it == record);
    for (byte, says) in (0..=1).flat_map(|byte| (0..=20).map(move |says| (byte, says))) {
        let mut file = file.clone();
        file[at.unwrap() + byte] = says;
        let folder = whole.as_after_a_kill();
        fs::write(folder.file(), file).unwrap();
        let (found, _) = found_in_steps(&read(&folder), 1);
        assert_eq!(found, one(50, UNREADABLE), "{byte}, {says}");
    }
}

/// Damages the record of the index with this number. It has the number that it is sorted by, and then that of the row,
/// which `says` something else after this.
fn damage_the_record_of(folder: &Folder, kind: &str, number: u8, says: u8) {
    let mut file = fs::read(folder.file()).unwrap();
    let record = [kind.as_bytes(), &[number, number]].concat();
    let at = file.windows(record.len()).position(|it| it == record);
    file[at.unwrap() + record.len() - 1] = says;
    fs::write(folder.file(), file).unwrap();
}

#[test]
fn a_number_from_the_index_that_was_not_asked_for_leads_nowhere() {
    let folder = a_hundred();
    drop(tamper(&folder, &format!("{GARBLE} = 50")));
    damage_the_record_of(&folder, SEEN, 51, 3);
    let (found, steps) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, one(50, UNREADABLE));
    assert!(steps < 110, "{steps}");
}

/// The other kind has its next entry far behind the page. Between the two are entries that can be read, and the page with
/// the one before that entry cannot be, so the table does not say so.
#[test]
fn an_index_with_a_wrong_number_for_one_kind_is_not_believed_for_another() {
    let kinds = ["base.example.first", "base.example.later"];
    let entries = (1..=100).map(|number: usize| {
        let act = |act: &mut Act<Json>| {
            act.kind = kinds[usize::from(number >= 50)];
            act.body = json!({ "words": format!("<{number}>") });
        };
        altered(act).unwrap()
    });
    let folder = stored(&entries.collect::<Vec<_>>());
    let pages = [1, 49].map(|number| {
        let on_it = page_with(&folder, number).1;
        (on_it[0], on_it.last().copied(), UNREADABLE)
    });
    assert!(pages[0].1 < Some(30) && pages[1].0 > 31 && pages[1].1 < Some(90));
    damage_page_of(&folder, 1);
    damage_page_of(&folder, 49);
    damage_the_record_of(&folder, kinds[0], 5, 3);
    let (found, steps) = found_in_steps(&read(&folder), 9);
    assert_eq!(found, pages);
    assert!(steps < 110, "{steps}");
}

/// The row was raised, and then its page was damaged. Only the index still has its number.
#[test]
fn a_number_above_those_of_entries_that_only_the_index_has_is_named() {
    let folder = a_hundred();
    let first = page_with(&folder, 100).1[0];
    let too_high = 1 << 60;
    move_last_to(&folder, too_high);
    damage_page_of(&folder, 99);
    let (found, _) = found_in_steps(&read(&folder), 1);
    let expected = [(first, Some(99), UNREADABLE), (too_high, None, UNREADABLE)];
    assert_eq!(found, expected);
}
