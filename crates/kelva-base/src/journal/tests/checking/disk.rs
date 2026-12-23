//! That an error of the store loses nothing of what was found before it, and that nothing is found by it.

use super::*;

fn is_of_the_disk(checked: &Checked) -> bool {
    matches!(&checked.stopped, Stopped::Store(StoreError::Sqlite(words)) if words.contains("disk I/O error"))
}

/// The open break is in the place then, and the ones that have ended are given.
#[test]
fn an_error_of_the_disk_keeps_the_breaks_and_the_place_from_before_it() {
    let folder = a_hundred();
    drop(tamper(&folder, "VACUUM"));
    let bad = page_with(&folder, 50).1[0];
    let first = bad - 2;
    let does = format!("{ALTER} = 3; {GARBLE} IN ({first}, {bad} - 1); {ALTER} = 97");
    drop(tamper(&folder, &does));
    let sound = folder.as_after_a_kill();
    let (reader, _writer, _store) = with_a_bad_page(&folder, 50, read);

    let checked = check_by(&reader);
    assert!(is_of_the_disk(&checked), "{checked:?}");
    assert_eq!(named(&checked.breaks), one(3, Damage::Altered));
    let (how, tried) = (Damage::Unreadable, 0);
    let open = Before::OpenBreak(OpenBreak { first, how, tried });
    assert_eq!(Ok(checked.place), ChainPlace::new(bad, open));

    // It stays there for as long as the disk has the error, and nothing is given twice.
    let again = walk(&reader, checked.place, 1, || false);
    assert!(is_of_the_disk(&again), "{again:?}");
    assert_eq!((&*again.breaks, again.place), (&[][..], checked.place));

    let rest = walk(&read(&sound), checked.place, 1, || false);
    let mut breaks = checked.breaks;
    breaks.extend(rest.breaks);
    let whole = check(&sound).breaks;
    assert_eq!(breaks, whole);
    assert_eq!(whole.len(), 3);
}

/// The index cannot be read, so the table is asked what comes next, and that is on the page with the error.
#[test]
fn an_error_of_the_disk_behind_a_damaged_entry_is_no_damage() {
    let folder = a_hundred();
    // So that it is not among the last rows, which are asked where the journal ends.
    append_some(&folder, 40);
    drop(tamper(&folder, "VACUUM"));
    let bad = page_with(&folder, 50).1[0];
    drop(tamper(&folder, &format!("{GARBLE} = {bad} - 1")));
    damage_the_index_by_kind(&folder);
    let (reader, _writer, _store) = with_a_bad_page(&folder, 50, read);
    let checked = check_by(&reader);
    assert!(is_of_the_disk(&checked), "{checked:?}");
    assert_eq!(checked.breaks, []);
    let place = (checked.place.next(), reached(&checked));
    assert_eq!(place, (bad - 1, Some(bad.unsigned_abs() - 2)));
}

/// What is below the first number is looked for before that number is, and is given although the call comes to nothing
/// else. The next call from the beginning gives it once more.
#[test]
fn rows_below_the_first_number_are_named_although_the_disk_does_not_give_the_first_entry() {
    let folder = with_rows_below_the_first();
    let (reader, _writer, _store) = with_a_bad_page(&folder, 1, read);
    for _ in 0..2 {
        let checked = check_by(&reader);
        assert!(is_of_the_disk(&checked), "{checked:?}");
        let expected = [(-60, None, Damage::Unreadable)];
        assert_eq!(named(&checked.breaks), expected);
        assert_eq!(checked.place, ChainPlace::BEGINNING);
    }
}

/// Where a break ends or begins depends on what the end of the table says. When the disk does not give that, the check
/// says nothing of the number, and comes to it again.
#[test]
fn a_number_is_no_break_for_as_long_as_the_disk_does_not_say_what_comes_after_it() {
    let folder = a_hundred();
    drop(tamper(
        &folder,
        &format!("{REMOVE} IN (30, 31); {ALTER} = 5"),
    ));
    let sound = folder.as_after_a_kill();
    let (reader, _writer, _store) = with_a_bad_page(&folder, 100, read);
    let checked = check_by(&reader);
    assert!(is_of_the_disk(&checked), "{checked:?}");
    assert_eq!(named(&checked.breaks), one(5, Damage::Altered));
    assert_eq!((checked.place.next(), reached(&checked)), (30, Some(29)));
    let rest = walk(&read(&sound), checked.place, 1, || false);
    let expected = [(30, Some(31), Damage::Missing)];
    assert_eq!(named(&rest.breaks), expected);
}

/// The pages with the lowest and with the highest numbers of the side rows are read when no entry is.
#[test]
fn an_error_of_the_disk_at_either_end_of_the_side_rows_is_no_end_of_the_check() {
    let folder = stored(&vec![full(); 100]);
    let end = check(&folder).place;
    for (number, place) in [(1, ChainPlace::BEGINNING), (100, end)] {
        let folder = folder.as_after_a_kill();
        let write = "UPDATE base_journal_subject SET subject_kind = 'room' WHERE sequence =";
        let write = format!("{write} {number}");
        let (reader, _writer, _store) = with_a_bad_page_after(&folder, &write, read);
        let checked = walk(&reader, place, 1, || false);
        assert!(is_of_the_disk(&checked), "{checked:?}");
        assert_eq!((&*checked.breaks, checked.place), (&[][..], place));
        assert_eq!(checked.reached, None);
    }
}
