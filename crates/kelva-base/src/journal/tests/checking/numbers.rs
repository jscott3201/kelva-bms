//! That a check comes to every number that an entry can have, and to the end, whatever a row or a page says.

use super::*;

/// The breaks, and at how many numbers one call has looked for them. Calls of seven numbers each find the same.
fn found_in_steps(reader: &Connection, most_tries: u32) -> (Vec<Named>, usize) {
    let mut steps = 0;
    let count = || {
        steps += 1;
        false
    };
    let (breaks, _) = in_calls(reader, most_tries, count);
    let mut calls = 0;
    let (in_parts, _) = in_calls(reader, most_tries, || {
        calls += 1;
        calls % 7 == 0
    });
    assert_eq!(in_parts, breaks);
    (named(&breaks), steps)
}

fn move_last_to(folder: &Folder, number: i64) {
    let moves = format!("UPDATE base_journal SET sequence = {number} WHERE sequence = 100");
    drop(tamper(folder, &moves));
}

const MISSING: Damage = Damage::Missing;
const UNREADABLE: Damage = Damage::Unreadable;

/// The row is named with its new number and the entry that it was with its old one, on every day in the same way.
#[test]
fn a_row_with_a_number_that_no_entry_can_have_is_one_break_and_its_old_number_is_another() {
    let folder = a_hundred();
    let hash = check(&folder).reached.unwrap().hash;
    let too_high = 1 << 60;
    move_last_to(&folder, too_high);
    let mut previous = append_by_hand(&folder, 101, *hash.as_bytes());
    let expected = [(100, Some(100), MISSING), (too_high, None, UNREADABLE)];
    assert_eq!(named(&check(&folder).breaks), expected);
    for number in 102..110 {
        previous = append_by_hand(&folder, number, previous);
    }
    let checked = check(&folder);
    assert_eq!(named(&checked.breaks), expected);
    assert_eq!(reached(&checked), Some(109));
    // What the node appends goes on after the row, and is a part of its break.
    append_some(&folder, 70);
    assert_eq!(named(&check(&folder).breaks), expected);
    // More of them than are looked at from the end of the table say nothing of where the journal ends.
    damage_the_index_by_kind(&folder);
    assert_eq!(found_in_steps(&read(&folder), 9).0, expected);
}

/// Its side rows have the same number, so nothing says that they are left over.
#[test]
fn a_row_with_too_high_a_number_and_its_side_rows_are_one_break() {
    let folder = five();
    let too_high = 1_i64 << 60;
    let moves = ["base_journal", "base_journal_subject"]
        .map(|table| format!("UPDATE {table} SET sequence = {too_high} WHERE sequence = 5"));
    drop(tamper(&folder, &moves.join(";")));
    let row = (too_high, None, UNREADABLE);
    assert_eq!(named(&check(&folder).breaks), [row]);
    // Those of an entry before the end of the journal are.
    let left_over = "INSERT INTO base_journal_subject VALUES (7, 'x', 'point')";
    drop(tamper(&folder, left_over));
    let expected = [(5, None, Damage::WithoutEntry), row];
    assert_eq!(named(&check(&folder).breaks), expected);
}

/// The highest number that counts, and the one after it.
#[test]
fn an_entry_can_have_the_number_2_to_the_52_and_none_above_it() {
    let highest = 1 << 52;
    for (number, expected) in [
        (
            highest,
            vec![
                (100, Some(highest - 1), MISSING),
                (highest, Some(highest), Damage::Altered),
            ],
        ),
        (highest + 1, vec![(highest + 1, None, UNREADABLE)]),
        (i64::MAX, vec![(i64::MAX, None, UNREADABLE)]),
    ] {
        let folder = a_hundred();
        move_last_to(&folder, number);
        let (found, steps) = found_in_steps(&read(&folder), 1);
        assert_eq!(found, expected);
        assert!(steps < 110, "{steps}");
    }
}

/// Neither goes through the numbers up to there one by one, and the entries after the row are given.
#[test]
fn a_last_number_that_was_raised_far_does_not_make_the_check_long() {
    let far = 1 << 31;
    let folder = a_hundred();
    move_last_to(&folder, far);
    let raised = [
        (100, Some(far - 1), MISSING),
        (far, Some(far), Damage::Altered),
    ];
    let (found, steps) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, raised);
    assert!(steps < 110, "{steps}");
    damage_the_index_by_kind(&folder);
    let (found, steps) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, raised);
    assert!(steps < 110, "{steps}");

    let far = 1 << 51;
    for appended in [1, 60] {
        let folder = a_hundred();
        move_last_to(&folder, far);
        append_some(&folder, appended);
        let first = damage_page_of(&folder, 100);
        let (found, steps) = found_in_steps(&read(&folder), 1);
        let [(from, Some(last), UNREADABLE)] = *found else {
            panic!("{found:?}")
        };
        assert_eq!(from, first);
        assert!(steps < 200, "{steps}");
        let appended = i64::try_from(appended).unwrap();
        if appended == 1 {
            assert_eq!(last, far + 1);
        } else {
            assert!(last > far && last < far + appended, "{last}");
            let newest = (far + appended).unsigned_abs();
            assert_eq!(reached(&check(&folder)), Some(newest));
        }
    }
}

fn damage_the_table(folder: &Folder) {
    let root = "SELECT CAST(rootpage AS TEXT) FROM sqlite_schema WHERE name = 'base_journal'";
    let root: usize = ask(folder, root)[0].parse().unwrap();
    damage_page(folder, root - 1);
}

/// Nobody knows where the journal ends then. The bound is on the numbers of the break, in however many calls.
#[test]
fn a_check_that_nothing_leads_on_ends_after_so_many_tries() {
    let folder = a_hundred();
    damage_the_table(&folder);
    // The index still has every number.
    let (found, _) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, [(1, Some(100), UNREADABLE)]);

    damage_the_index_by_kind(&folder);
    let reader = read(&folder);
    let (found, steps) = found_in_steps(&reader, 500);
    assert_eq!(found, [(1, None, UNREADABLE)]);
    // The last one ends the call by itself.
    assert_eq!(steps, 499);

    // The bound of the node.
    let (first, how, tried) = (1, UNREADABLE, 999_990);
    let place = ChainPlace::new(999_991, Before::OpenBreak(OpenBreak { first, how, tried }));
    let clock = stamps().0.clock();
    let checked = check_chain(&reader, place.unwrap(), SECOND, &clock);
    assert_eq!(named(&checked.breaks), [(1, None, UNREADABLE)]);
    assert_eq!(
        (checked.stopped, checked.place.next()),
        (Stopped::End, 1_000_001)
    );
}

/// The index cannot say which entry is next, so the numbers of the page are tried up to the first that is on another one.
/// The table still says it behind an entry that cannot be read by itself, and behind a hole.
#[test]
fn a_damaged_page_and_a_damaged_index_hide_no_entry_behind_them() {
    let folder = a_hundred();
    let does = format!("{GARBLE} = 3; {REMOVE} IN (6, 7); {ALTER} = 90");
    drop(tamper(&folder, &does));
    let on_it = page_with(&folder, 50).1;
    damage_page_of(&folder, 50);
    damage_the_index_by_kind(&folder);
    let (first, last) = (on_it[0], on_it[on_it.len() - 1]);
    let (found, steps) = found_in_steps(&read(&folder), 50);
    let expected = [
        (3, Some(3), UNREADABLE),
        (6, Some(7), MISSING),
        (first, Some(last), UNREADABLE),
        (90, Some(90), Damage::Altered),
    ];
    assert_eq!(found, expected);
    assert!(steps < 110, "{steps}");
}

/// The rows that no entry has are named as well when the check ends because it has tried enough.
#[test]
fn a_check_that_ends_after_so_many_tries_names_a_row_with_too_high_a_number() {
    let folder = a_hundred();
    let too_high = 1 << 60;
    move_last_to(&folder, too_high);
    let first = damage_page_of(&folder, 50);
    damage_the_index_by_kind(&folder);
    let (found, _) = found_in_steps(&read(&folder), 5);
    let expected = [(first, None, UNREADABLE), (too_high, None, UNREADABLE)];
    assert_eq!(found, expected);
}

/// It has a lower number than it had, and nothing that can be read shows that it is out of its place.
#[test]
fn a_row_alone_at_the_end_does_not_end_the_check() {
    let folder = a_hundred();
    let last = page_with(&folder, 100).1[0];
    let but_one = format!("{REMOVE} > {last}; VACUUM");
    drop(tamper(&folder, &but_one));
    let page = page_with(&folder, last).0;
    let first = damage_page_of(&folder, last - 1);
    renumber(&folder, page, 1, 30);
    damage_the_index_by_kind(&folder);
    let (found, _) = found_in_steps(&read(&folder), 50);
    assert_eq!(found, [(first, None, UNREADABLE)]);
}

/// SQLite does not find every such row by its number, and the index has the one that it had. The new number is the end of
/// the journal all the same, and the check goes there at once.
#[test]
fn a_row_among_the_last_that_was_raised_far_does_not_make_the_check_long() {
    let far: i64 = 1 << 51;
    let raised = far + (1 << 45);
    // As a row has its number in the file: seven bits in a byte, and the first bit says that another byte follows.
    let bytes_of = |number: i64| -> Vec<u8> {
        let bits = |at: u32| (number >> (7 * at)).to_le_bytes()[0] & 0x7F;
        let more = |at: u32| if at > 0 { 0x80 } else { 0 };
        (0..8).rev().map(|at| bits(at) | more(at)).collect()
    };
    let whole = so_many(4);
    let moves = format!("UPDATE base_journal SET sequence = {far} WHERE sequence = 4");
    drop(tamper(&whole, &moves));
    append_some(&whole, 8);
    for row in 1..=8 {
        let folder = whole.as_after_a_kill();
        let mut file = fs::read(folder.file()).unwrap();
        let number = bytes_of(far + row);
        let at = file.windows(8).position(|it| it == number).unwrap();
        file[at..][..8].copy_from_slice(&bytes_of(raised));
        fs::write(folder.file(), file).unwrap();
        let (found, steps) = found_in_steps(&read(&folder), 1000);
        assert!(steps < 100, "{steps}");
        let (_, last, _) = found[found.len() - 1];
        assert_eq!(last, Some(raised), "{row}");
        assert!(has(&found, far + row), "{row}");
    }
}

/// The lowest of the next numbers of all kinds is next.
#[test]
fn entries_of_several_kinds_are_found_by_the_index_in_their_order() {
    let kinds = ["base.example.a", "base.example.b", "base.example.c"];
    let entries = (1..=100).map(|number: usize| {
        let act = |act: &mut Act<Json>| {
            act.kind = kinds[number * number % 3];
            act.body = json!({ "words": format!("<{number}>") });
        };
        altered(act).unwrap()
    });
    let folder = stored(&entries.collect::<Vec<_>>());
    for number in [100, 50] {
        let on_it = page_with(&folder, number).1;
        let expected = (damage_page_of(&folder, number), on_it.last().copied());
        let (found, _) = found_in_steps(&read(&folder), 1);
        assert_eq!(found[0], (expected.0, expected.1, UNREADABLE));
        assert_eq!(found.len(), if number == 100 { 1 } else { 2 });
    }
}

/// Damages the record of the index with this number. It has the number that it is sorted by, and then that of the row,
/// which is 3 after this.
fn damage_the_record_of(folder: &Folder, kind: &str, number: u8) {
    let mut file = fs::read(folder.file()).unwrap();
    let record = [kind.as_bytes(), &[number, number]].concat();
    let at = file.windows(record.len()).position(|it| it == record);
    file[at.unwrap() + record.len() - 1] = 3;
    fs::write(folder.file(), file).unwrap();
}

#[test]
fn a_number_from_the_index_that_was_not_asked_for_leads_nowhere() {
    let folder = a_hundred();
    drop(tamper(&folder, &format!("{GARBLE} = 50")));
    damage_the_record_of(&folder, "base.example.seen", 51);
    let (found, steps) = found_in_steps(&read(&folder), 1);
    assert_eq!(found, one(50, UNREADABLE));
    assert!(steps < 110, "{steps}");
}

/// The other kind has its next entry far behind the page, and between the two are entries that can be read.
#[test]
fn an_index_with_a_wrong_number_for_one_kind_is_not_believed_for_another() {
    let kinds = ["base.example.first", "base.example.later"];
    let entries = (1..=100).map(|number: usize| {
        let act = |act: &mut Act<Json>| {
            act.kind = kinds[usize::from(number > 30)];
            act.body = json!({ "words": format!("<{number}>") });
        };
        altered(act).unwrap()
    });
    let folder = stored(&entries.collect::<Vec<_>>());
    let last = page_with(&folder, 1).1.last().copied();
    assert!(last < Some(30));
    damage_page_of(&folder, 1);
    damage_the_record_of(&folder, kinds[0], 5);
    let (found, steps) = found_in_steps(&read(&folder), 9);
    assert_eq!(found, [(1, last, UNREADABLE)]);
    assert!(steps < 110, "{steps}");
}

/// Whether one of the breaks has this number. One that begins below 1 is of nothing else.
fn has(breaks: &[Named], number: i64) -> bool {
    let mut breaks = breaks.iter().filter(|(first, ..)| *first > 0);
    breaks.any(|(first, last, _)| *first <= number && last.is_none_or(|last| number <= last))
}

/// Holds a check of `folder` against what SQLite finds by its number: each of these entries is named by no break, and
/// each other number up to `count` is named by one.
fn check_names_what_cannot_be_found(folder: &Folder, count: u8, what: &str) {
    let (found, steps) = found_in_steps(&read(folder), 300);
    let can_be_found = that_can_be_found(folder);
    for number in 1..=count {
        let is_there = can_be_found.contains(&number.into());
        assert_ne!(
            has(&found, number.into()),
            is_there,
            "{number}, {what}: {found:?}"
        );
    }
    assert!(steps < 450, "{steps}, {what}");
}

/// The number of any one row is another than it was: a lower one, a higher one, or that of another row. The index has the
/// one that it was, or cannot be read either.
#[test]
fn whatever_number_a_row_has_nothing_is_passed_over_and_no_good_entry_is_named() {
    for count in [1, 5, 12] {
        let with_the_index = so_many(count);
        let without = with_the_index.as_after_a_kill();
        damage_the_index_by_kind(&without);
        let page = page_with(&with_the_index, 1).0;
        for place in 1..=count {
            for number in (0..=count + 4).filter(|number| *number != place) {
                for whole in [&with_the_index, &without] {
                    let what = format!("{place} of {count} is {number}");
                    let folder = whole.as_after_a_kill();
                    renumber(&folder, page, place, number);
                    check_names_what_cannot_be_found(&folder, count, &what);
                }
            }
        }
    }
}

/// Two rows, and one behind a hole that is wider than what is looked for number by number.
#[test]
fn rows_out_of_their_places_lead_past_no_entry_when_the_index_cannot_be_read_either() {
    let whole = so_many(8);
    let page = page_with(&whole, 1).0;
    for is_there in [true, false] {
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
            if !is_there {
                damage_the_index_by_kind(&folder);
            }
            // The table ends with a 7 in its order then, and nothing is left that says that there was an 8.
            let is_hidden = !is_there && pair == [(7, 1), (8, 7)];
            let count = if is_hidden { 7 } else { 8 };
            check_names_what_cannot_be_found(&folder, count, &format!("{pair:?}"));
        }
    }
    let (whole, page, on_it) = with_a_wide_hole();
    damage_the_index_by_kind(&whole);
    for place in 1..=u8::try_from(on_it.len()).unwrap() {
        for number in [3, 60, 100] {
            let folder = whole.as_after_a_kill();
            renumber(&folder, page, place, number);
            check_names_what_cannot_be_found(&folder, 100, &format!("{place} is {number}"));
        }
    }
}

/// The numbers from 1 on are on other pages, so nothing else names the page.
#[test]
fn a_damaged_page_with_nothing_but_what_no_entry_has_is_named() {
    let folder = with_rows_below_the_first();
    assert_eq!(named(&check(&folder).breaks), [(-60, None, UNREADABLE)]);
    let file = fs::read(folder.file()).unwrap();
    let has_it = |page: &[u8]| page[0] == 13 && page.windows(4).any(|it| it == b"(60>");
    let page = file.chunks(PAGE).position(has_it).unwrap();
    damage_page(&folder, page);
    assert_eq!(named(&check(&folder).breaks), [(0, None, UNREADABLE)]);
    // With the number 1 on it the page is one break.
    let folder = a_hundred();
    let last = page_with(&folder, 1).1.last().copied();
    damage_page_of(&folder, 1);
    assert_eq!(named(&check(&folder).breaks), [(1, last, UNREADABLE)]);

    // The side rows of a journal without an entry.
    let folder = stored(&[]);
    let root =
        "SELECT CAST(rootpage AS TEXT) FROM sqlite_schema WHERE name = 'base_journal_subject'";
    let root: usize = ask(&folder, root)[0].parse().unwrap();
    damage_page(&folder, root - 1);
    let found = named(&check(&folder).breaks);
    assert_eq!(found, [(0, None, UNREADABLE), (1, None, UNREADABLE)]);
}
