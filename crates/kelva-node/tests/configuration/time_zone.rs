//! The site's time zone: which names the file may have, and what the check says of the others.

use kelva_base::time_zone::{Reason, Source, SystemZones, ZoneName, choose};
use kelva_node::configuration::{Configuration, Problem, check};

use crate::fixture::{
    Folder, accepted, assert_found, assert_found_at, edit, good, line_of, place_of, set,
};
use crate::made_up_zones::{EARLIER, LATER, MadeUpZones, none};

/// The good file for a site in this zone, which is written as TOML.
fn site_in(zone: &str) -> String {
    set("[site]", "time_zone", &format!("time_zone = {zone}"))
}

/// Asserts that the name is the one finding of the file, at its line and by its key. Gives what it is.
#[track_caller]
fn problem_of(zone: &str, zones: &SystemZones) -> Problem {
    let text = site_in(&format!("\"{zone}\""));
    let mut refused = check(text.as_bytes(), zones).err().unwrap();
    assert_eq!((refused.findings.len(), refused.more), (1, 0), "{refused}");
    let found = refused.findings.remove(0);
    let place = place_of(&found);
    assert_eq!(
        (place.line, &*place.key),
        (line_of(&text, "time_zone = "), "site.time_zone"),
        "{zone}"
    );
    found.problem
}

/// The name, the copy that the rules come from, and why it is that one.
fn chosen(configuration: &Configuration) -> (&str, Source, Reason) {
    let zone = configuration.zone_of_the_check();
    let data = zone.data();
    (zone.name().as_str(), data.source(), data.reason())
}

#[test]
fn a_text_that_names_no_place_is_refused_whatever_the_zone_data_has() {
    let folder = Folder::new();
    let not_of_a_site = [
        "right/America/Chicago",
        "posix/America/Chicago",
        "posixrules",
        "localtime",
        "Factory",
    ];
    // The copy has a file for each of them, as that of an operating system can.
    let copy = MadeUpZones::at(folder.at("zones"), LATER, &not_of_a_site);
    let long = "a".repeat(65);
    let malformed = [
        "",
        " ",
        "America/Chicago ",
        "America//Chicago",
        "/etc/localtime",
        "../../../etc/localtime",
        ":America/Chicago",
        "CST6CDT,M3.2.0,M11.1.0",
        "Am\u{e9}rica/Chicago",
        "America/Chicago\\n\\u001b[2J",
        &long,
    ];
    for name in not_of_a_site.into_iter().chain(malformed) {
        for zones in [copy.zones(), none()] {
            let problem = problem_of(name, &zones);
            assert!(matches!(problem, Problem::NotAZoneName(_)), "{problem:?}");
        }
    }
}

/// The finding says which data that is, because another machine can have other data.
#[test]
fn a_name_that_the_zone_data_in_use_does_not_have_is_a_finding_that_names_that_data() {
    let folder = Folder::new();
    let older = MadeUpZones::at(folder.at("older"), EARLIER, &["Kelva/Old"]);
    let newer = MadeUpZones::at(folder.at("newer"), LATER, &["America/Chicago"]);
    newer.put("Kelva/Long", &vec![0; 64 * 1024 + 1]);
    newer.put("Kelva/Text", b"no zone file");
    for (name, zones, reason) in [
        ("America/Chikago", none(), Reason::NoSystemFiles),
        ("america/chicago", none(), Reason::NoSystemFiles),
        ("US/CENTRAL", none(), Reason::NoSystemFiles),
        // Only the copy that is not in use has it.
        ("Kelva/Old", older.zones(), Reason::SystemIsOlder),
        ("america/chicago", newer.zones(), Reason::FileMissing),
        ("Kelva/Long", newer.zones(), Reason::FileTooLarge),
        ("Kelva/Text", newer.zones(), Reason::FileDoesNotParse),
    ] {
        let problem = problem_of(name, &zones);
        let Problem::NoSuchZone(error) = &problem else {
            panic!("{problem:?}");
        };
        assert_eq!((error.name().as_str(), error.reason()), (name, reason));
        assert_eq!(error.data().source(), Source::Bundled, "{name}");
        let begins = format!(
            "the zone data in use, release {} bundled with the node, gives no time zone {name:?}: a name is spelled \
             exactly as there, capitals too",
            error.data().release()
        );
        let words = problem.to_string();
        let also = words.strip_prefix(&begins).expect(&words);
        let is_of_its_file = matches!(reason, Reason::FileTooLarge | Reason::FileDoesNotParse);
        assert_eq!(
            also.contains("its file for the site's zone"),
            is_of_its_file,
            "{words}"
        );
    }
}

/// A name may be longer than what a finding shows of the file, and a name may be a word of the sentence around it.
#[test]
fn a_finding_shows_no_more_of_a_name_than_of_any_other_text() {
    let long = "abcd".repeat(16);
    ZoneName::new(&long).unwrap();
    let words = problem_of(&long, &none()).to_string();
    let cut = format!("gives no time zone \"{}\" (cut): ", &long[..60]);
    assert!(words.contains(&cut) && !words.contains(&long), "{words}");
    for name in ["zone", "the", "in", "release", "node", "a"] {
        let words = problem_of(name, &none()).to_string();
        let whole = format!("bundled with the node, gives no time zone \"{name}\": a name is ");
        assert!(
            words.starts_with("the zone data in use, release "),
            "{words}"
        );
        assert!(words.contains(&whole), "{words}");
    }
}

#[test]
fn a_name_that_the_zone_data_has_is_kept_as_written_with_the_data_it_was_found_in() {
    let folder = Folder::new();
    let copy = MadeUpZones::at(folder.at("zones"), LATER, &["America/Chicago"]);
    // An old name, whose file is in a package of its own on some systems.
    let text = site_in("\"US/Central\"");
    let bundled = check(text.as_bytes(), &copy.zones()).unwrap();
    let expected = ("US/Central", Source::Bundled, Reason::FileMissing);
    assert_eq!(chosen(&bundled), expected);
    let newer = check(good().as_bytes(), &copy.zones()).unwrap();
    let expected = ("America/Chicago", Source::System, Reason::SystemIsNewer);
    assert_eq!(chosen(&newer), expected);
    assert_eq!(newer.zone_of_the_check().data().release().as_str(), LATER);
    // Another zone is looked for in the same files.
    let again = choose(newer.site().time_zone().unwrap(), newer.zones()).unwrap();
    assert_eq!(again.data().release().as_str(), LATER);
}

#[test]
fn a_file_without_a_time_zone_gives_utc_and_lists_that_as_a_default() {
    let empty_table = set("[site]", "time_zone", "");
    let no_table = edit(&empty_table, "[site]\n", "");
    for (text, line) in [
        (&empty_table, line_of(&empty_table, "[site]")),
        (&no_table, 1),
    ] {
        let configuration = accepted(text);
        let expected = ("Etc/UTC", Source::Bundled, Reason::NoSystemFiles);
        assert_eq!(chosen(&configuration), expected);
        let first = &configuration.defaults()[0];
        let listed = (first.place.line, &*first.place.key, &*first.value);
        assert_eq!(listed, (line, "site.time_zone", "\"Etc/UTC\""));
        // The file does not say that the site is in UTC.
        assert_eq!(configuration.site().time_zone(), None);
    }
    let named = accepted(&good());
    let zone = named.site().time_zone().unwrap();
    assert_eq!(zone.as_str(), "America/Chicago");
    let keys = named
        .defaults()
        .iter()
        .map(|it| it.place.key.clone())
        .collect::<Vec<_>>();
    assert!(!keys.contains(&"site.time_zone".to_owned()), "{keys:?}");
}

#[test]
fn a_time_zone_that_is_no_text_and_a_site_that_is_no_table_are_refused() {
    for value in [
        "-6",
        "true",
        "2026-12-24",
        "[\"America/Chicago\"]",
        "{ name = \"UTC\" }",
    ] {
        let text = site_in(value);
        assert_found(&text, &[("time_zone = ", "site.time_zone", "WrongType")]);
    }
    let table = "[site]\ntime_zone = \"America/Chicago\"\n";
    for (site, line) in [
        ("site = \"UTC\"\n", 2),
        ("[[site]]\ntime_zone = \"UTC\"\n", 2),
    ] {
        let text = edit(&good(), table, site);
        assert_found_at(&text, &[(line, "site", "WrongType")]);
    }
}
