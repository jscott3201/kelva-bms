//! What stands in the place of a zone file, or of one that says the release, may be anything. None of it makes the
//! node panic, wait or read more than the bound, and none of it makes the site's zone UTC.

use std::fs::File;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use proptest::prelude::*;

use super::super::system::LONGEST_FILE;
use super::*;

/// Puts at `path` what is no file, one thing after the other, and calls `check` with each.
fn with_each_that_is_no_file(path: &Path, check: impl Fn(&str)) {
    let made = Command::new("mkfifo").arg(path).status().unwrap();
    assert!(made.success());
    check("a pipe");
    fs::remove_file(path).unwrap();
    for (target, what) in [
        (path, "a link in a circle"),
        (Path::new("/dev/zero"), "a device"),
    ] {
        symlink(target, path).unwrap();
        check(what);
        fs::remove_file(path).unwrap();
    }
    fs::create_dir(path).unwrap();
    check("a folder");
    fs::remove_dir(path).unwrap();
}

#[test]
fn what_is_no_file_is_not_opened_as_a_zone_file() {
    let copy = MadeUpCopy::of(LATER, &[]);
    copy.remove(CHICAGO);
    with_each_that_is_no_file(&copy.path(CHICAGO), |what| {
        assert_eq!(reason_for(&copy), Reason::Unreadable, "{what}");
    });
    symlink("/no/such/file", copy.path(CHICAGO)).unwrap();
    assert_eq!(reason_for(&copy), Reason::FileMissing);
}

#[test]
fn what_is_no_file_is_not_opened_for_the_release() {
    let copy = MadeUpCopy::of(LATER, &[]);
    copy.remove("tzdata.zi");
    with_each_that_is_no_file(&copy.path("tzdata.zi"), |what| {
        assert_eq!(reason_for(&copy), Reason::Unreadable, "{what}");
        // The other file can still say it.
        copy.put("+VERSION", LATER);
        assert_eq!(reason_for(&copy), Reason::SystemIsNewer, "{what}");
        copy.remove("+VERSION");
    });
    with_each_that_is_no_file(&copy.path("+VERSION"), |what| {
        assert_eq!(reason_for(&copy), Reason::Unreadable, "{what}");
    });
}

#[test]
fn a_link_in_a_circle_in_the_place_of_the_folder_is_no_copy() {
    let copy = MadeUpCopy::empty();
    let folder = copy.path("zoneinfo");
    symlink(&folder, &folder).unwrap();
    let zone = choose(&name(CHICAGO), &SystemZones::at(folder)).unwrap();
    assert_eq!(zone.data().reason(), Reason::Unreadable);
}

#[test]
fn a_zone_file_cut_off_anywhere_does_not_parse() {
    let copy = MadeUpCopy::of(LATER, &[]);
    let whole = bundled_file(CHICAGO);
    for length in 0..whole.len() {
        copy.put(CHICAGO, &whole[..length]);
        let reason = reason_for(&copy);
        assert_eq!(reason, Reason::FileDoesNotParse, "{length} bytes");
    }
}

#[test]
fn a_release_cut_off_anywhere_is_none() {
    let copy = MadeUpCopy::of(LATER, &[]);
    for (file, whole) in [("tzdata.zi", "# version 9999a"), ("+VERSION", "9999a")] {
        for length in 0..whole.len() {
            copy.put(file, &whole[..length]);
            let reason = reason_for(&copy);
            assert_eq!(reason, Reason::NoReleaseDeclared, "{file}: {length} bytes");
        }
    }
}

#[test]
fn a_header_that_promises_more_than_there_is_does_not_parse() {
    let copy = MadeUpCopy::of(LATER, &[]);
    let whole = bundled_file(CHICAGO);
    // The six counts of a header, four bytes each, in the first header and in the second one.
    let second = whole.windows(4).rposition(|four| four == b"TZif").unwrap();
    for header in [0, second] {
        for count in 0..6 {
            let mut bytes = whole.to_vec();
            bytes[header + 20 + 4 * count..][..4].fill(0xff);
            copy.put(CHICAGO, bytes);
            let reason = reason_for(&copy);
            assert_eq!(reason, Reason::FileDoesNotParse, "{header}, {count}");
        }
    }
}

/// Today's files begin with a block in the first version of the format, which says UTC and is there to be passed over.
#[test]
fn a_zone_file_of_the_first_version_is_not_taken_for_utc() {
    let copy = MadeUpCopy::of(LATER, &[]);
    let mut bytes = bundled_file(CHICAGO).to_vec();
    bytes[4] = 0;
    let utc = Rules::tzif(CHICAGO, &bytes).unwrap();
    assert_eq!(utc.to_offset(Timestamp::UNIX_EPOCH), Offset::UTC);
    copy.put(CHICAGO, bytes);
    assert_eq!(reason_for(&copy), Reason::FileDoesNotParse);
}

#[test]
fn a_file_is_read_up_to_the_bound_and_no_further() {
    let copy = MadeUpCopy::of(LATER, &[]);
    // What stands behind the rules is of no account.
    let mut bytes = bundled_file("Asia/Tokyo").to_vec();
    bytes.resize(usize::try_from(LONGEST_FILE).unwrap(), 0);
    copy.put(CHICAGO, &bytes);
    assert_eq!(reason_for(&copy), Reason::SystemIsNewer);
    bytes.push(0);
    copy.put(CHICAGO, &bytes);
    assert_eq!(reason_for(&copy), Reason::FileTooLarge);
}

#[test]
fn of_a_longer_file_no_more_is_read_than_shows_that_it_is_too_long() {
    let copy = MadeUpCopy::of(LATER, &[]);
    let file = File::create(copy.path(CHICAGO)).unwrap();
    file.set_len(4 * LONGEST_FILE).unwrap();
    let read = copy.zones().zone_file(&name(CHICAGO)).unwrap().unwrap();
    assert_eq!(read.len() as u64, LONGEST_FILE + 1);
}

/// Asks a zone for times all over its years, and more often from 1970 to 2100.
fn ask(zone: &TimeZone) {
    let years = (Timestamp::MIN.as_second()..Timestamp::MAX.as_second()).step_by(2_000_000_011);
    for second in years.chain((0..4_102_444_800).step_by(20_000_003)) {
        let instant = Timestamp::from_second(second).unwrap();
        zone.local_time(system_time(instant).unwrap()).unwrap();
        let _ = zone.instants(LocalDateTime(Offset::UTC.to_datetime(instant)));
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn random_bytes_are_no_zone_file(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let copy = MadeUpCopy::of(LATER, &[]);
        copy.put(CHICAGO, &bytes);
        assert_eq!(reason_for(&copy), Reason::FileDoesNotParse);
        copy.put("tzdata.zi", &bytes);
        copy.put("+VERSION", &bytes);
        reason_for(&copy);
    }

    /// Some of these parse. What they then say is wrong, and nobody can see that, but nothing panics.
    #[test]
    fn a_zone_file_with_other_bytes_in_it_makes_nothing_panic(
        file in proptest::sample::select(vec![CHICAGO, "Australia/Lord_Howe", "Africa/Casablanca", "Asia/Tokyo"]),
        changes in proptest::collection::vec((any::<proptest::sample::Index>(), any::<u8>()), 1..6),
    ) {
        let copy = MadeUpCopy::of(LATER, &[]);
        let mut bytes = bundled_file(file).to_vec();
        for (place, byte) in changes {
            let place = place.index(bytes.len());
            bytes[place] = byte;
        }
        copy.put(CHICAGO, &bytes);
        ask(&choose(&name(CHICAGO), &copy.zones()).unwrap());
    }
}
