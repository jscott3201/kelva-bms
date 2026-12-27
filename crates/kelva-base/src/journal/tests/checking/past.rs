//! That a check goes on after a break: what comes next is held against nothing, and what comes after that is.

use super::*;

#[test]
fn breaks_far_apart_are_all_named() {
    let does = format!("{ALTER} = 3; {REMOVE} BETWEEN 30 AND 61; {ALTER} = 97");
    let altered = |number| (number, Some(number), Damage::Altered);
    let expected = [altered(3), (30, Some(61), Damage::Missing), altered(97)];
    assert_eq!(named_after(&a_hundred(), &does), expected);
}

/// Each number with something else wrong is a break of its own, and so is each that is altered. Only missing ones are one
/// break together, and only those that cannot be read.
#[test]
fn breaks_side_by_side_are_told_apart() {
    let does = format!("{ALTER} IN (2, 3); {REMOVE} IN (4, 5); {GARBLE} IN (6, 7); {ALTER} = 8");
    let does = format!("{does}; {GARBLE} = 9; {REMOVE} = 10");
    let expected = [
        (2, Some(2), Damage::Altered),
        (3, Some(3), Damage::Altered),
        (4, Some(5), Damage::Missing),
        (6, Some(7), Damage::Unreadable),
        (8, Some(8), Damage::Altered),
        // That the next one is missing is not looked at: the table has none before 11.
        (9, Some(10), Damage::Unreadable),
    ];
    assert_eq!(named_after(&a_hundred(), &does), expected);
}

/// The entry after a break has some hash as that of the one before, which cannot be right or wrong any more. Its own hash
/// is the one that the next entry has to have.
#[test]
fn the_chain_is_followed_again_from_the_entry_after_a_break() {
    for (does, how) in [
        (format!("{ALTER} = 2"), Damage::Altered),
        (format!("{GARBLE} = 2"), Damage::Unreadable),
        (format!("{REMOVE} = 2"), Damage::Missing),
    ] {
        for anew in [3, 4] {
            let folder = five();
            drop(tamper(&folder, &does));
            rewrite(&folder, anew, "subject_kind", "boiler");
            let next = (anew + 1, Some(anew + 1), Damage::NotNext);
            let expected = [(2, Some(2), how), next];
            assert_eq!(named(&check(&folder).breaks), expected, "{does}, {anew}");
        }
    }
}

/// So does the node once it goes on after such an entry: it has no hash to go by.
#[test]
fn entries_that_begin_with_32_zero_bytes_after_one_without_a_hash_are_no_break() {
    let folder = five();
    let hash = "UPDATE base_journal SET hash = x'07' WHERE sequence = 5";
    drop(tamper(&folder, hash));
    // The altered one was not reached.
    assert_eq!(reached(&check(&folder)), Some(4));
    let previous = append_by_hand(&folder, 6, [0; 32]);
    append_by_hand(&folder, 7, previous);
    let checked = check(&folder);
    assert_eq!(named(&checked.breaks), one(5, Damage::Altered));
    assert_eq!(reached(&checked), Some(7));
}

/// Whoever knows the break sees by the hashes that it is another one.
#[test]
fn an_entry_that_is_altered_again_is_another_break() {
    let folder = five();
    let hashes = |folder: &Folder| {
        let breaks = check(folder).breaks;
        assert_eq!(breaks.len(), 1);
        breaks[0].hashes.unwrap()
    };
    let was = check(&stored(&[full(), bare(), full()])).reached.unwrap();
    // Nothing that the entry says was altered, only its hash.
    let hash = "UPDATE base_journal SET hash = zeroblob(32) WHERE sequence = 3";
    drop(tamper(&folder, hash));
    let first = hashes(&folder);
    assert_eq!((first.entry, first.before), (was.hash, None));
    drop(tamper(&folder, &format!("{ALTER} = 3")));
    let second = hashes(&folder);
    drop(tamper(&folder, &format!("{ALTER} = 3")));
    let third = hashes(&folder);
    assert_eq!(
        BTreeSet::from([first.entry, second.entry, third.entry]).len(),
        3
    );
    assert_eq!(hashes(&folder), third);

    // The break is at the entry after the one that was written anew, and has the hashes of both.
    let folder = five();
    let kept = check(&stored(&[full(), bare(), full(), bare()])).reached;
    rewrite(&folder, 3, "subject_kind", "boiler");
    let first = hashes(&folder);
    assert_eq!(first.entry, kept.unwrap().hash);
    rewrite(&folder, 3, "subject_kind", "device");
    let second = hashes(&folder);
    assert_eq!(first.entry, second.entry);
    assert!(first.before.is_some() && first.before != second.before);
}

/// Whoever compares two checks takes each break that is not the same in all for a new one.
#[test]
fn a_break_that_has_grown_is_another_one_and_appended_entries_that_can_be_read_make_none_grow() {
    for (does, how) in [(REMOVE, MISSING), (GARBLE, UNREADABLE)] {
        let folder = a_hundred();
        drop(tamper(&folder, &format!("{does} BETWEEN 20 AND 38")));
        let was = check(&folder).breaks;
        drop(tamper(&folder, &format!("{does} BETWEEN 39 AND 60")));
        let is = check(&folder).breaks;
        assert_eq!(named(&was), [(20, Some(38), how)]);
        assert_eq!(named(&is), [(20, Some(60), how)]);
        assert_ne!(is, was);
    }
    // The page with the entry 30, and then the one after it.
    let folder = a_hundred();
    let last = page_with(&folder, 30).1.last().copied();
    let first = damage_page_of(&folder, 30);
    let was = check(&folder).breaks;
    damage_page_of(&folder, last.unwrap() + 1);
    let is = check(&folder).breaks;
    assert_eq!(named(&was), [(first, last, UNREADABLE)]);
    assert_eq!((is.len(), is[0].first), (1, first));
    assert_ne!(is, was);

    // The second number is too high for an entry.
    let [far, too_high] = [31, 60].map(|bits| 1_i64 << bits);
    for does in [
        format!("{ALTER} = 100"),
        format!("{GARBLE} > 90"),
        format!("UPDATE base_journal SET sequence = {far} WHERE sequence = 100"),
        format!("UPDATE base_journal SET sequence = {too_high} WHERE sequence = 100"),
    ] {
        let folder = a_hundred();
        drop(tamper(&folder, &does));
        let was = check(&folder).breaks;
        append_some(&folder, 3);
        assert_eq!(check(&folder).breaks, was, "{does}");
    }

    // The store takes entries without side rows, and nobody can read that they have none.
    let folder = with_a_damaged_last_page_of_the_side_rows();
    let first = check(&folder).breaks[0].first;
    for last in [100, 102, 104] {
        let found = named(&check(&folder).breaks);
        assert_eq!(found, [(first, Some(last), UNREADABLE)]);
        append_some(&folder, 2);
    }
}

/// Most of the pages of the file with the rows of the entries are found from one page. So all these entries are gone with
/// it, and the index says which numbers they had.
#[test]
fn an_inner_page_that_is_damaged_is_one_break_and_what_is_after_it_is_found() {
    let words = "x".repeat(600);
    let entries: Vec<Entry> = (0..6000).map(|_| entry(&words)).collect();
    let folder = stored(&entries);
    drop(tamper(&folder, &format!("{ALTER} = 5990")));
    let root = root_of(&folder, "base_journal");
    let file = fs::read(folder.file()).unwrap();
    // The root has the number of the page to its second child after the first cell: the head has 12 bytes, and then come
    // the places of the cells, of which each begins with the number of a page.
    let root = &file[root * PAGE..][..PAGE];
    let number = |at: usize| usize::from(root[at]) * 256 + usize::from(root[at + 1]);
    assert_eq!(root[0], 5, "it is no inner page");
    let cell = number(14);
    let child = number(cell) * 65536 + number(cell + 2);
    assert_eq!(file[(child - 1) * PAGE], 5, "it is no inner page");
    damage_page(&folder, child - 1);

    let checked = check(&folder);
    let [(first, Some(last), Damage::Unreadable), altered] = *named(&checked.breaks) else {
        panic!("{:?}", checked.breaks)
    };
    assert_eq!(altered, (5990, Some(5990), Damage::Altered));
    assert!(
        first > 1000 && last - first > 1000 && last < 5990,
        "{first} to {last}"
    );
    assert_eq!(reached(&checked), Some(6000));
}
