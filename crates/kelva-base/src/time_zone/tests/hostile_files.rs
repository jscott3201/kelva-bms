//! What stands in the place of a zone file, or of one that says the release, may be anything. None of it makes the
//! node panic, wait or read more than the bound, and none of it makes the site's zone UTC.

use std::fs::File;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use proptest::prelude::*;

use super::super::system::{has_entry, rules_in};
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

/// `jiff` takes each of these files, so that nobody would see what is wrong.
#[test]
fn a_zone_file_that_would_give_wrong_times_is_not_used() {
    let chicago = bundled_file(CHICAGO);
    // Today's files begin with a block in the first version of the format, which says UTC and is there to be passed over.
    let mut of_the_first_version = chicago.to_vec();
    of_the_first_version[4] = 0;
    let without_its_end = chicago.strip_suffix(b"\n").unwrap();
    let rule_at = without_its_end.iter().rposition(|byte| *byte == b'\n');
    let without_a_rule = [&chicago[..rule_at.unwrap()], b"\n\n"].concat();
    let by_hand_at = |[first, second]: [i64; 2]| {
        made_by_hand(
            2 * HOUR,
            &[(first, 0), (second, 2 * HOUR)],
            &[],
            ONE_WINTER_HOUR,
        )
    };
    let copy = MadeUpCopy::of(LATER, &[]);
    for (file, offset, what) in [
        (of_the_first_version, 0, "of the first version"),
        // Summer time since the last change that is recorded, in 2007.
        (without_a_rule, -5 * HOUR, "without a rule"),
        // Every change of the clocks is late by them.
        (
            made_by_hand(0, &[], &[78_796_800], ONE_WINTER_HOUR),
            2 * HOUR,
            "with leap seconds",
        ),
        (by_hand_at([200, 100]), 2 * HOUR, "not in order"),
        (by_hand_at([200, 200]), 2 * HOUR, "two at once"),
    ] {
        let january = "2026-01-15T12:00:00Z".parse().unwrap();
        let rules = Rules::tzif(CHICAGO, &file).unwrap();
        assert_eq!(rules.to_offset(january).seconds(), offset, "{what}");
        copy.put(CHICAGO, file);
        assert_eq!(reason_for(&copy), Reason::FileDoesNotParse, "{what}");
    }
}

#[test]
fn a_zone_file_that_gives_right_times_is_used() {
    let is_used = |file: &[u8]| rules_in(&name(CHICAGO), file).is_some();
    for raw in jiff_tzdb::available() {
        assert!(is_used(bundled_file(raw)), "{raw}");
    }
    let changes = [(-1, 0), (0, 2 * HOUR)];
    assert!(is_used(&made_by_hand(0, &changes, &[], ONE_WINTER_HOUR)));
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

#[test]
fn of_a_file_that_says_the_release_only_the_beginning_is_read() {
    let copy = MadeUpCopy::empty();
    for file in ["tzdata.zi", "+VERSION"] {
        for (length, expected) in [(63, 63), (64, 64), (65, 64)] {
            copy.put(file, vec![b'#'; length]);
            let read = copy.zones().beginning(file).unwrap();
            assert_eq!(read.len(), expected, "{file}");
        }
    }
}

#[test]
fn in_a_folder_no_more_names_are_looked_at_than_the_bound() {
    let copy = MadeUpCopy::empty();
    let names = ["Chicago", "Denver", "Phoenix"];
    for name in names {
        copy.put(name, "");
    }
    let is_found = |name: &&str, most| has_entry(&copy.0, name, most).unwrap();
    let found = |most| names.iter().filter(|name| is_found(name, most)).count();
    assert_eq!([0, 1, 2, 3, 4].map(found), [0, 1, 2, 3, 3]);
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
