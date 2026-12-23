//! The codes that stand in the store, the API and the exports, and what a person reads.

use super::super::system::LONGEST_FILE;
use super::*;

/// Checks the code of every variant. One that has no row here does not compile.
macro_rules! assert_codes {
    ($kind:ident { $($variant:ident => $code:literal,)+ }) => {
        let has_a_row = |value| match value {
            $($kind::$variant => true,)+
        };
        for (value, code) in [$(($kind::$variant, $code)),+] {
            assert!(has_a_row(value));
            assert_eq!(value.code(), code, "{value:?}");
        }
    };
}

#[test]
fn every_source_and_every_reason_has_its_code() {
    assert_codes!(Source {
        System => "system",
        Bundled => "bundled",
    });
    assert_codes!(Reason {
        SystemIsNewer => "system_is_newer",
        SameRelease => "same_release",
        SystemIsOlder => "system_is_older",
        NoReleaseDeclared => "no_release_declared",
        NoSystemFiles => "no_system_files",
        FileMissing => "file_missing",
        FileTooLarge => "file_too_large",
        FileDoesNotParse => "file_does_not_parse",
        Unreadable => "unreadable",
    });
}

/// What the error for a zone that `data` does not give says after the name of the zone, and its reason.
fn refusal(data: &ZoneData, zone: &str, copy: &str) -> (Reason, String) {
    let missing = data.zone(&name(zone)).unwrap_err();
    let said = missing.to_string();
    let beginning = format!("the zone data in use, release {copy}, gives no time zone {zone}: ");
    let why = said.strip_prefix(&beginning);
    (missing.reason(), why.expect(&said).to_owned())
}

const SPELLING: &str = "a name is spelled exactly as there, capitals too";

#[test]
fn the_error_for_a_missing_zone_names_the_copy_in_use_and_what_is_wrong_with_it() {
    let copy = MadeUpCopy::of(LATER, &[]);
    let zone = choose(&name(CHICAGO), &copy.zones()).unwrap();
    let refusal = || refusal(zone.data(), PARIS, "9999a of the operating system");

    copy.put(PARIS, vec![0; usize::try_from(LONGEST_FILE).unwrap() + 1]);
    let too_long = "its file is longer than any zone file";
    assert_eq!(refusal(), (Reason::FileTooLarge, too_long.into()));
    copy.put(PARIS, "Paris");
    let wrong = "its file is no zone file that gives right times";
    assert_eq!(refusal(), (Reason::FileDoesNotParse, wrong.into()));
    copy.remove(PARIS);
    assert_eq!(refusal(), (Reason::FileMissing, SPELLING.into()));

    let changed = "its file cannot be read, or the zone data was changed after the node started";
    fs::create_dir(copy.path(PARIS)).unwrap();
    assert_eq!(refusal(), (Reason::Unreadable, changed.into()));
    fs::remove_dir_all(&copy.0).unwrap();
    assert_eq!(refusal(), (Reason::NoSystemFiles, changed.into()));
}

/// The reason is then why the bundled copy is in use, which has nothing to do with the name.
#[test]
fn when_the_bundled_copy_is_in_use_only_the_name_can_be_wrong() {
    let copy = MadeUpCopy::of(LATER, &[]);
    copy.put(CHICAGO, "Chicago");
    let zone = choose(&name(CHICAGO), &copy.zones()).unwrap();
    let bundled = format!("{} bundled with the node", jiff_tzdb::VERSION);
    let refusal = refusal(zone.data(), "Europe/paris", &bundled);
    assert_eq!(refusal, (Reason::FileDoesNotParse, SPELLING.into()));
}
