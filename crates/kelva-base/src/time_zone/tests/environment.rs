//! Nothing but the two copies says what the site's time is.

use std::env;
use std::process::Command;

use jiff::tz::{TimeZone as Rules, TimeZoneDatabase, db};

use super::*;

/// Set for the run that has another zone in its environment.
const INSIDE: &str = "KELVA_WITH_ANOTHER_ZONE";

/// A feature of `jiff` that one crate turns on is on for every crate. The gate tests the whole workspace at once, so
/// this sees one of any crate.
#[test]
fn no_feature_that_reads_the_zone_data_of_the_system_is_on() {
    let is_off = |refused: Option<jiff::Error>| refused.is_some_and(|it| it.is_crate_feature());
    let copy = MadeUpCopy::of(LATER, &[]);
    assert!(is_off(Rules::try_system().err()), "tz-system");
    assert!(
        is_off(TimeZoneDatabase::from_dir(&copy.0).err()),
        "tzdb-zoneinfo"
    );
    let file = copy.path("tzdata.zi");
    assert!(
        is_off(TimeZoneDatabase::from_concatenated_path(file).err()),
        "tzdb-concatenated"
    );
    assert!(db().is_definitively_empty(), "tzdb-bundle-always");
}

/// The test starts itself again with `TZ` and `TZDIR` set. A copy that these lead to is later than any other and has the
/// rules of Tokyo for each zone.
#[test]
fn the_environment_changes_no_zone() {
    if env::var_os(INSIDE).is_some() {
        for copy in [SystemZones::installed(), SystemZones::at("/no/such/folder")] {
            let zone = choose(&name(CHICAGO), &copy).unwrap();
            assert_eq!(winter_offset(&zone), -6 * HOUR);
            assert_eq!(winter_offset(&choose_utc(&copy)), 0);
        }
        return;
    }
    let copy = MadeUpCopy::of(LATER, &["Etc/UTC"]);
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "time_zone::tests::environment::the_environment_changes_no_zone",
        ])
        .env("TZ", "Asia/Tokyo")
        .env("TZDIR", &copy.0)
        .env(INSIDE, "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && said.contains("1 passed"),
        "{said}"
    );
}
