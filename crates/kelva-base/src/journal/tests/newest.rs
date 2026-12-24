//! That the newest entry is the one with the highest number, whatever its times say.

use super::*;

/// An entry with the number that a test stores it with, made in the boot `boot` at `civil` seconds after 1970.
fn of_boot(boot: &str, civil: u64) -> Entry {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH + Duration::from_secs(civil));
    let stamps = Stamps::new(
        clock.clock(),
        untrusted(),
        BootId::new(boot).unwrap(),
        Some(1),
    );
    Entry::of(act(&stamps.unwrap(), json!({}))).unwrap()
}

/// What `find` gives for the journal in this folder.
fn find<T>(folder: &Folder, find: impl FnOnce(&Transaction<'_>) -> T) -> T {
    let mut reader = read(folder);
    find(&reader.transaction().unwrap())
}

/// The number of the newest entry that another boot than `now` has left.
fn before_now(folder: &Folder) -> Result<Option<u64>, NoEntry> {
    let boot = BootId::new("now").unwrap();
    let entry = find(folder, |moment| newest_of_another_boot(moment, &boot))?;
    Ok(entry.map(|entry| entry.sequence))
}

#[test]
fn the_newest_entry_of_another_boot_goes_by_its_number_and_never_by_its_time() {
    assert_eq!(before_now(&stored(&[])), Ok(None));
    assert_eq!(before_now(&stored(&[of_boot("now", 5)])), Ok(None));
    let folder = stored(&[
        of_boot("first", 9000),
        of_boot("second", 100),
        of_boot("now", 8000),
        of_boot("now", 8000),
    ]);
    assert_eq!(before_now(&folder), Ok(Some(2)));
    let alter = "UPDATE base_journal SET at_utc_us = 7 WHERE sequence = 2";
    other(&folder, alter);
    let altered = NoEntry::Damaged(Broken {
        sequence: 2,
        how: Damage::Altered,
    });
    assert_eq!(before_now(&folder), Err(altered), "and no older one");
}

#[test]
fn the_search_for_another_boot_has_an_end_and_says_that_it_did_not_look_further() {
    let mut entries = vec![of_boot("first", 1)];
    entries.extend((0..999).map(|_| of_boot("now", 2)));
    assert_eq!(before_now(&stored(&entries)), Ok(Some(1)));
    entries.push(of_boot("now", 2));
    assert_eq!(before_now(&stored(&entries)), Err(NoEntry::TooFarBack));
    // Every one of the last thousand is of this boot, and there is no other.
    assert_eq!(before_now(&stored(&entries[1..])), Ok(None));
}

/// The text of the last one goes on over other pages, and those are damaged. So whoever loads it gets an error of the store:
/// somebody can have made it longer than the memory.
#[test]
fn an_entry_whose_boot_is_no_name_of_one_is_damaged_and_is_neither_loaded_nor_passed_over() {
    for boot in [
        "''",
        "'now '",
        "CAST(x'6eff77' AS TEXT)",
        "replace(hex(zeroblob(10000)), '0', 'n')",
    ] {
        let folder = stored(&[of_boot("first", 1), of_boot("now", 2), of_boot("now", 3)]);
        let set = format!("UPDATE base_journal SET boot = {boot} WHERE sequence = 2");
        drop(other(&folder, &set));
        let mut file = fs::read(folder.file()).unwrap();
        for page in file.chunks_mut(4096) {
            if page[4..].starts_with(&[b'n'; 100]) {
                // The number of the page on which the text goes on.
                page[..4].fill(0xff);
            }
        }
        fs::write(folder.file(), file).unwrap();
        let found = before_now(&folder);
        let is_named = matches!(&found, Err(NoEntry::Damaged(broken)) if broken.sequence == 2);
        assert!(is_named, "{boot}: {found:?}");
    }
}

/// One byte of the index by the kinds is not what was written there.
#[test]
fn an_index_that_leads_to_an_entry_of_another_kind_gives_an_error_and_not_that_entry() {
    let folder = stored(&[of_kind(1, 1), of_kind(0, 2), of_kind(1, 3)]).as_after_a_kill();
    let mut file = fs::read(folder.file()).unwrap();
    // The record has the number that the index is sorted by, and then that of the row.
    let record = [KINDS[0].as_bytes(), &[2, 2]].concat();
    let is_there = |at: &usize| file[*at..].starts_with(&record);
    let places: Vec<usize> = (0..file.len()).filter(is_there).collect();
    let [place] = places[..] else {
        panic!("{places:?}")
    };
    file[place + record.len() - 1] = 3;
    fs::write(folder.file(), file).unwrap();
    let found = find(&folder, |moment| newest_entry(moment, KINDS[0]));
    let is_named = matches!(&found, Err(NoEntry::Damaged(broken)) if broken.sequence == 3);
    assert!(is_named, "{found:?}");
}

/// The one before it says how things stood before, and nobody may take it for the newest.
#[test]
fn a_newest_entry_that_was_altered_is_an_error_and_no_older_one_takes_its_place() {
    let folder = stored(&[of_kind(0, 1), of_kind(1, 2), of_kind(0, 3), of_kind(1, 4)]);
    let newest = |kind| find(&folder, |moment| newest_entry(moment, kind));
    assert_eq!(newest(KINDS[0]).unwrap().unwrap().sequence, 3);
    assert_eq!(newest(KINDS[2]), Ok(None));
    other(
        &folder,
        "UPDATE base_journal SET at_utc_us = 7 WHERE sequence = 3",
    );
    let altered = NoEntry::Damaged(Broken {
        sequence: 3,
        how: Damage::Altered,
    });
    assert_eq!(newest(KINDS[0]), Err(altered));
    assert_eq!(newest(KINDS[1]).unwrap().unwrap().sequence, 4);
}
