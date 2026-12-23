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
