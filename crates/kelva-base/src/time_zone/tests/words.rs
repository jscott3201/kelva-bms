//! The codes that stand in the store, the API and the exports, and what a person reads.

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
fn the_error_of_the_system_s_copy_says_what_is_wrong_with_its_file() {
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
    let missing = format!("it has no file for this zone, and {SPELLING}");
    assert_eq!(refusal(), (Reason::FileMissing, missing));

    fs::create_dir(copy.path(PARIS)).unwrap();
    let unreadable = "its file cannot be read, or the copy was changed after the node started; in the second case a \
                      restart of the node makes it choose again";
    assert_eq!(refusal(), (Reason::Unreadable, unreadable.into()));
    let changed =
        "it was changed after the node started; a restart of the node makes it choose again";
    copy.put("tzdata.zi", "no release");
    assert_eq!(refusal(), (Reason::NoReleaseDeclared, changed.into()));
    fs::remove_dir_all(&copy.0).unwrap();
    assert_eq!(refusal(), (Reason::NoSystemFiles, changed.into()));
}

/// The zone can then be a new one that the operating system's copy has.
#[test]
fn the_error_of_the_bundled_copy_says_why_the_newer_one_is_not_in_use() {
    let copy = MadeUpCopy::of(LATER, &["Kelva/Newest"]);
    let bundled = format!("{} bundled with the node", jiff_tzdb::VERSION);
    let refusal = || {
        let zone = choose(&name(CHICAGO), &copy.zones()).unwrap();
        refusal(zone.data(), "Kelva/Newest", &bundled)
    };
    let with = |also: &str| format!("{SPELLING}; the operating system's copy is {also}");

    copy.put(CHICAGO, vec![0; usize::try_from(LONGEST_FILE).unwrap() + 1]);
    let too_long = with("newer, but its file for the site's zone is longer than any zone file");
    assert_eq!(refusal(), (Reason::FileTooLarge, too_long));
    copy.put(CHICAGO, "Chicago");
    let wrong = with("newer, but its file for the site's zone gives no right times");
    assert_eq!(refusal(), (Reason::FileDoesNotParse, wrong));
    copy.remove(CHICAGO);
    assert_eq!(refusal(), (Reason::FileMissing, SPELLING.into()));
    fs::create_dir(copy.path(CHICAGO)).unwrap();
    let unreadable =
        with("not in use, because its release or its file for the site's zone cannot be read");
    assert_eq!(refusal(), (Reason::Unreadable, unreadable));
    copy.put("tzdata.zi", format!("# version {EARLIER}"));
    assert_eq!(refusal(), (Reason::SystemIsOlder, SPELLING.into()));
}
