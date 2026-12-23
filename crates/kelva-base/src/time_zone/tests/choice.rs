//! Which of the two copies answers, and that it answers for every zone.

use super::super::data::{choose_by, settled};
use super::*;

#[test]
fn the_copy_of_the_later_release_answers_for_every_zone() {
    let reason = reason_for(&MadeUpCopy::of(LATER, &[]));
    assert_eq!(reason, Reason::SystemIsNewer);
    let reason = reason_for(&MadeUpCopy::of(EARLIER, &[]));
    assert_eq!(reason, Reason::SystemIsOlder);
}

#[test]
fn of_one_release_in_both_the_bundled_copy_answers() {
    let same = format!("{}-rearguard", jiff_tzdb::VERSION);
    assert_eq!(reason_for(&MadeUpCopy::of(&same, &[])), Reason::SameRelease);
}

#[test]
fn a_copy_that_declares_no_release_counts_as_older() {
    let copy = MadeUpCopy::of("unknown", &[]);
    assert_eq!(reason_for(&copy), Reason::NoReleaseDeclared);
    copy.remove("tzdata.zi");
    assert_eq!(reason_for(&copy), Reason::NoReleaseDeclared);
}

#[test]
fn a_mac_says_the_release_in_a_file_of_its_own() {
    let copy = MadeUpCopy::of("unknown", &[]);
    copy.put("+VERSION", format!("{LATER}\n"));
    assert_eq!(reason_for(&copy), Reason::SystemIsNewer);
    copy.remove("tzdata.zi");
    assert_eq!(reason_for(&copy), Reason::SystemIsNewer);
}

#[test]
fn without_zone_files_the_bundled_copy_answers() {
    let copy = MadeUpCopy::empty();
    assert_eq!(reason_for(&copy), Reason::NoSystemFiles);
    fs::remove_dir(&copy.0).unwrap();
    assert_eq!(reason_for(&copy), Reason::NoSystemFiles);
    fs::write(&copy.0, "a file in the place of the folder").unwrap();
    assert_eq!(reason_for(&copy), Reason::NoSystemFiles);
    fs::remove_file(&copy.0).unwrap();
}

#[test]
fn a_name_that_is_only_listed_has_no_file_and_the_bundled_copy_answers() {
    let copy = MadeUpCopy::of(LATER, &[]);
    copy.remove(CHICAGO);
    let list = format!("# version {LATER}\nZ {CHICAGO} -6 - CST\nL {CHICAGO} US/Central\n");
    copy.put("tzdata.zi", list);
    assert_eq!(reason_for(&copy), Reason::FileMissing);
    let old_name = choose(&name("US/Central"), &copy.zones()).unwrap();
    assert_eq!(old_name.data().reason(), Reason::FileMissing);
    assert_eq!(old_name.name().as_str(), "US/Central");
    assert_eq!(winter_offset(&old_name), -6 * HOUR);
}

#[test]
fn a_zone_that_the_newer_copy_lacks_is_not_taken_from_the_bundled_one() {
    let copy = MadeUpCopy::of(LATER, &[]);
    copy.remove(PARIS);
    let zone = choose(&name(CHICAGO), &copy.zones()).unwrap();
    let missing = zone.data().zone(&name(PARIS)).unwrap_err();
    assert_eq!(missing.data().source(), Source::System);
    assert_eq!(missing.reason(), Reason::FileMissing);
}

#[test]
fn after_an_update_no_zone_is_read_from_the_files_of_the_other_release() {
    let copy = MadeUpCopy::of(LATER, &[]);
    let zone = choose(&name(CHICAGO), &copy.zones()).unwrap();
    copy.put("tzdata.zi", "# version 9999b");
    let missing = zone.data().zone(&name(PARIS)).unwrap_err();
    assert_eq!(missing.reason(), Reason::Unreadable);
    assert_eq!(winter_offset(&zone), TOKYO);
}

#[test]
fn a_site_that_names_no_zone_is_in_utc_by_the_data_that_is_chosen() {
    let copy = MadeUpCopy::of(LATER, &[]);
    copy.put("Etc/UTC", bundled_file("Etc/UTC"));
    let nothing = MadeUpCopy::empty();
    for (copy, reason) in [
        (&copy, Reason::SystemIsNewer),
        (&nothing, Reason::NoSystemFiles),
    ] {
        let zone = choose_utc(&copy.zones());
        assert_eq!(zone.data().reason(), reason);
        assert_eq!((zone.name().as_str(), winter_offset(&zone)), ("Etc/UTC", 0));
    }
    // It is looked up in the copy, like any other.
    copy.remove("Etc/UTC");
    let zone = choose_utc(&copy.zones());
    assert_eq!(zone.data().reason(), Reason::FileMissing);
}

#[test]
fn an_update_that_runs_meanwhile_makes_both_be_read_once_more() {
    let absent = Err(Reason::NoReleaseDeclared);
    // What is read as the release each time, and the release that counts with the number of the read of the file.
    let cases: [(&[_], _); 5] = [
        (&[Ok(1), Ok(1)], Ok((1, 1))),
        (&[Ok(1), Ok(2), Ok(2), Ok(2)], Ok((2, 2))),
        (&[Ok(1), absent, Ok(2), Ok(2)], Ok((2, 2))),
        (&[Ok(1), absent, absent], Err(Reason::NoReleaseDeclared)),
        (&[Ok(1), Ok(2), Ok(2), Ok(3)], Err(Reason::Unreadable)),
    ];
    for (releases, expected) in cases {
        let (mut releases, mut files) = (releases.iter(), 1..);
        let found = settled(|| *releases.next().unwrap(), || Ok(files.next().unwrap()));
        assert_eq!(found, expected);
    }
}

/// What is read each time: the release, and the rules by the zone of the bundled copy that they are of.
#[test]
fn an_update_that_runs_meanwhile_never_gives_rules_by_the_name_of_another_release() {
    let system = SystemZones::at("/no/such/folder");
    let release = |said: &str| Ok(Release::at_start_of(said.as_bytes()).unwrap());
    let mut releases = ["9999a", "9999b", "9999b", "9999b"]
        .map(release)
        .into_iter();
    let mut files = [PARIS, "Asia/Tokyo"].map(bundled).into_iter();
    let zone = choose_by(
        &name(CHICAGO),
        &system,
        || releases.next().unwrap(),
        || Ok(files.next().unwrap().rules),
    )
    .unwrap();
    assert_eq!(zone.data().release().as_str(), "9999b");
    assert_eq!(winter_offset(&zone), TOKYO);

    // The same for another zone, when the one in use is 9999b.
    let mut releases = ["9999b", "9999c", "9999c"].map(release).into_iter();
    let found = zone
        .data()
        .rules_by(|| releases.next().unwrap(), || Ok(bundled(PARIS).rules));
    assert_eq!(found.unwrap_err(), Reason::Unreadable);
}

#[test]
fn a_file_that_is_missing_only_during_the_update_is_found_after_it() {
    let mut releases = [1, 2, 2, 2].into_iter();
    let mut files = [Err(Reason::FileMissing), Ok("rules")].into_iter();
    let found = settled(|| Ok(releases.next().unwrap()), || files.next().unwrap());
    assert_eq!(found, Ok((2, "rules")));
}
