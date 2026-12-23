//! Which names are taken, how a release is read, and that a name is spelled as in the data on every system.

use super::*;

#[test]
fn a_text_that_cannot_name_a_zone_is_refused() {
    let too_long = "A".repeat(LONGEST_NAME + 1);
    let paths = "/ /UTC UTC/ America//Chicago . .. ../UTC America/../UTC ./UTC America/./Chicago";
    let other = [
        "",
        "UTC ",
        "UTC\n",
        "UTC\0",
        "A\\B",
        "Z\u{fc}rich",
        "CST6CDT,M3",
        &too_long,
    ];
    for raw in paths.split(' ').chain(other) {
        assert_eq!(ZoneName::new(raw), Err(NotAZoneName::Malformed), "{raw:?}");
    }
    assert!(ZoneName::new(&"A".repeat(LONGEST_NAME)).is_ok());
}

#[test]
fn what_lies_beside_the_zones_of_places_is_refused() {
    let names = "right/America/Chicago right/UTC right posix/America/Chicago posix/UTC posix \
                 posixrules localtime Factory";
    for raw in names.split(' ') {
        assert_eq!(ZoneName::new(raw), Err(NotAZoneName::NotOfASite), "{raw:?}");
    }
}

#[test]
fn every_zone_of_the_bundled_copy_can_be_chosen_by_its_name() {
    let mut refused = Vec::new();
    for raw in jiff_tzdb::available() {
        match ZoneName::new(raw) {
            Ok(_) => assert_eq!(bundled(raw).name().as_str(), raw),
            Err(_) => refused.push(raw),
        }
    }
    assert_eq!(refused, ["Factory"]);
}

#[test]
fn a_name_counts_only_when_the_data_in_use_has_it_spelled_so() {
    let newer = MadeUpCopy::of(LATER, &["Kelva/Newest"]);
    let older = MadeUpCopy::of(EARLIER, &["Kelva/Newest"]);
    let names = "america/chicago America/chicago AMERICA/CHICAGO Us/Central etc/utc utc kelva/newest \
                 factory Localtime America America/Chicago/Loop Moon/Base";
    for raw in names.split(' ') {
        for copy in [&newer, &older] {
            let missing = choose(&name(raw), &copy.zones()).unwrap_err();
            assert_eq!(missing.name().as_str(), raw);
            assert_eq!(missing.data().source(), Source::Bundled, "{raw}");
        }
    }
    let newest = name("Kelva/Newest");
    let zone = choose(&newest, &newer.zones()).unwrap();
    assert_eq!(winter_offset(&zone), TOKYO);
    // Only the copy that is not in use has it.
    let missing = choose(&newest, &older.zones()).unwrap_err();
    assert_eq!(missing.reason(), Reason::SystemIsOlder);
    let said = missing.to_string();
    assert!(said.contains(jiff_tzdb::VERSION) && said.contains("Kelva/Newest"));
}

#[test]
fn a_release_is_four_digits_and_one_or_two_letters() {
    let read = |said: &str| Some(Release::at_start_of(said.as_bytes())?.to_string());
    for said in "2026f 2026f\n 2026f-rearguard 2026f-0+deb13u1 2026f2".split(' ') {
        assert_eq!(read(said).as_deref(), Some("2026f"), "{said:?}");
    }
    for said in ["2026za", jiff_tzdb::VERSION] {
        assert_eq!(read(said).as_deref(), Some(said));
    }
    for said in "2026 026f 12026f 2026F 2026-f 2026abc v2026f unknown"
        .split(' ')
        .chain(["", " 2026f"])
    {
        assert_eq!(read(said), None, "{said:?}");
    }
}

#[test]
fn releases_are_in_the_order_in_which_they_come_out() {
    let names = "1996a 2025z 2025za 2025zb 2026a 2026f 2026g".split(' ');
    let releases = names.map(|name| Release::at_start_of(name.as_bytes()).unwrap());
    assert!(releases.is_sorted_by(|earlier, later| earlier < later));
}
