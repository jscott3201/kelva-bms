//! Which entry is the first of its start.

use super::*;

/// An entry of the start with this number, or of none.
fn of_start(start: Option<u64>) -> Entry {
    let (clock, _) = stamps();
    let stamps = Stamps::new(
        clock.clock(),
        untrusted(),
        BootId::new("boot-1").unwrap(),
        start,
    )
    .unwrap();
    Entry::of(act(&stamps, json!({}))).unwrap()
}

/// The journal of entries of these starts.
fn starts(starts: &[Option<u64>]) -> Folder {
    let entries: Vec<_> = starts.iter().copied().map(of_start).collect();
    stored(&entries)
}

/// The numbers of the entries that have the mark, read by pages of so many.
fn marked(folder: &Folder, limit: usize) -> Vec<u64> {
    let entries = follow(&reader(folder), after(0), limit).entries;
    let marked = entries.iter().filter(|entry| entry.is_first_of_start);
    marked.map(|entry| entry.sequence).collect()
}

/// Wherever a page begins. An entry of a step of the command line tool has no start, and does not end one. A store that
/// somebody put back can have a lower number after a higher one.
#[test]
fn the_first_entry_of_each_start_is_marked_and_no_other() {
    let numbers = [1, 1, 2, 0, 2, 0, 0, 3, 3, 1, 0].map(|start| (start > 0).then_some(start));
    let folder = starts(&numbers);
    for limit in 1..=numbers.len() {
        assert_eq!(marked(&folder, limit), [1, 3, 8, 10], "{limit} on a page");
    }
    let folder = starts(&[None, None, Some(1), Some(1)]);
    assert_eq!(marked(&folder, 1), [3]);
}

/// Otherwise nobody would hear of the start.
#[test]
fn the_next_one_is_marked_when_the_first_of_a_start_is_damaged() {
    let whole = starts(&[Some(1), Some(1), Some(2), Some(2), Some(2)]);
    for does in [
        "DELETE FROM base_journal WHERE sequence = 3",
        "UPDATE base_journal SET at_utc_us = 1 WHERE sequence = 3",
        // It says that it is of the start before, and has not the hash of that.
        "UPDATE base_journal SET start = 1 WHERE sequence = 3",
    ] {
        let folder = whole.as_after_a_kill();
        drop(tamper(&folder, does));
        for limit in 1..=5 {
            assert_eq!(marked(&folder, limit), [1, 4], "{limit} on a page: {does}");
        }
    }
    // One in the middle takes nothing away and adds nothing.
    drop(tamper(
        &whole,
        "UPDATE base_journal SET start = 9 WHERE sequence = 4",
    ));
    for limit in 1..=5 {
        assert_eq!(marked(&whole, limit), [1, 3], "{limit} on a page");
    }
}

/// So a second mark can come for one start, and never none.
#[test]
fn an_entry_far_behind_the_last_one_with_a_start_is_marked() {
    for (between, expected) in [(63, vec![1]), (64, vec![1, 66])] {
        let mut numbers = vec![Some(1)];
        numbers.resize(between + 1, None);
        numbers.push(Some(1));
        assert_eq!(marked(&starts(&numbers), 1), expected, "{between} between");
        // The entry before is on the page here.
        assert_eq!(marked(&starts(&numbers), 100), [1]);
    }
    let folder = starts(&[Some(1), Some(1), Some(1)]);
    let far = "UPDATE base_journal SET sequence = 1000000 WHERE sequence = 3";
    drop(tamper(&folder, far));
    rewrite(&folder, 1_000_000, "start", 1);
    assert_eq!(marked(&folder, 10), [1, 1_000_000]);
}
