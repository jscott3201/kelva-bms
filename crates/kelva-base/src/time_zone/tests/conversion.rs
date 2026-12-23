//! From UTC to local time and back, on the days the clocks change and on every other.

use std::collections::HashSet;
use std::sync::LazyLock;

use jiff::SignedDuration;
use proptest::prelude::*;

use super::*;

/// Every zone of the bundled copy.
static ZONES: LazyLock<Vec<TimeZone>> = LazyLock::new(|| {
    let names = jiff_tzdb::available().filter(|raw| ZoneName::new(raw).is_ok());
    names.map(bundled).collect()
});

/// The local time that `text` names, such as `2026-03-08T02:30:00`.
fn local(text: &str) -> LocalDateTime {
    LocalDateTime(text.parse().unwrap())
}

/// Never shown, because of a change at `first_after`.
fn skipped(first_after: SystemTime) -> Instants {
    let last_before = first_after - Duration::from_nanos(1);
    Instants::Skipped {
        last_before,
        first_after,
    }
}

const ONE_HOUR: Duration = Duration::from_secs(3600);

/// Checks that the clocks of a zone are put forward at `change`, on `day` there: from `from` to `to`.
fn assert_forward(zone: &str, change: &str, day: &str, [from, inside, to]: [&str; 3]) {
    let (zone, change) = (bundled(zone), utc(change));
    let [from, inside, to] = [from, inside, to].map(|time| local(&format!("{day}T{time}")));
    for time in [from, inside] {
        assert_eq!(zone.instants(time), Ok(skipped(change)), "{time}");
    }
    assert_eq!(zone.instants(to), Ok(Instants::One(change)));
    assert_eq!(zone.local_time(change).unwrap().date_time, to);
    let last_before = change - Duration::from_nanos(1);
    let shown = zone.local_time(last_before).unwrap().date_time;
    assert!(shown < from);
    assert_eq!(zone.instants(shown), Ok(Instants::One(last_before)));
}

/// Checks that they are put back at `change`, on `day` there: from `from` to `to`, which is `apart` earlier.
fn assert_back(
    zone: &str,
    change: &str,
    day: &str,
    [from, inside, to]: [&str; 3],
    apart: Duration,
) {
    let (zone, change) = (bundled(zone), utc(change));
    let [from, inside, to] = [from, inside, to].map(|time| local(&format!("{day}T{time}")));
    let (first, second) = (change - apart, change);
    assert_eq!(zone.instants(to), Ok(Instants::Twice { first, second }));
    let Ok(Instants::Twice { first, second }) = zone.instants(inside) else {
        panic!("{inside} is shown twice");
    };
    assert!(first < change && change < second);
    let [before, after] = [first, second].map(|instant| zone.local_time(instant).unwrap());
    assert_eq!([before.date_time, after.date_time], [inside; 2]);
    let moved = before.offset_seconds - after.offset_seconds;
    assert_eq!(u64::try_from(moved).unwrap(), apart.as_secs());
    assert_eq!(zone.instants(from), Ok(Instants::One(change + apart)));
}

#[test]
fn a_skipped_hour_is_never_shown_and_a_repeated_one_twice() {
    // In the north the clocks go forward in March, in the south in September.
    let hour = ["02:00:00", "02:59:59", "03:00:00"];
    assert_forward(CHICAGO, "2026-03-08T08:00:00Z", "2026-03-08", hour);
    let hour = ["02:00:00", "01:59:59", "01:00:00"];
    assert_back(
        CHICAGO,
        "2026-11-01T07:00:00Z",
        "2026-11-01",
        hour,
        ONE_HOUR,
    );

    let hour = ["02:00:00", "02:00:01", "03:00:00"];
    assert_forward(
        "Pacific/Auckland",
        "2026-09-26T14:00:00Z",
        "2026-09-27",
        hour,
    );
    let hour = ["03:00:00", "02:30:00", "02:00:00"];
    assert_back(
        "Pacific/Auckland",
        "2026-04-04T14:00:00Z",
        "2026-04-05",
        hour,
        ONE_HOUR,
    );
}

#[test]
fn on_lord_howe_the_clocks_move_by_half_an_hour() {
    let half = ["02:00:00", "02:29:59", "02:30:00"];
    assert_forward(
        "Australia/Lord_Howe",
        "2026-10-03T15:30:00Z",
        "2026-10-04",
        half,
    );
    let half = ["02:00:00", "01:45:00", "01:30:00"];
    assert_back(
        "Australia/Lord_Howe",
        "2026-04-04T15:00:00Z",
        "2026-04-05",
        half,
        ONE_HOUR / 2,
    );
}

#[test]
fn samoa_skipped_a_whole_day() {
    let new_years_eve = utc("2011-12-30T10:00:00Z");
    for time in ["2011-12-30T00:00:00", "2011-12-30T23:59:59"] {
        let shown = bundled("Pacific/Apia").instants(local(time));
        assert_eq!(shown, Ok(skipped(new_years_eve)));
    }
}

/// Asks when the clocks show `local`, and checks the answer against what they show at its instants.
fn checked_instants(zone: &TimeZone, local: LocalDateTime) -> Instants {
    let found = zone.instants(local).unwrap();
    let shown = |instant| zone.local_time(instant).unwrap().date_time;
    let is_right = match found {
        Instants::One(only) => shown(only) == local,
        Instants::Twice { first, second } => {
            first < second && [first, second].map(shown) == [local; 2]
        }
        Instants::Skipped {
            last_before,
            first_after,
        } => {
            found == skipped(first_after)
                && shown(last_before) < local
                && local < shown(first_after)
        }
    };
    assert!(is_right, "{}: {local} gives {found:?}", zone.name());
    found
}

/// Asks for the local time at `instant`, and checks that `instant` is one of those at which the clocks show it.
fn assert_comes_back(zone: &TimeZone, instant: SystemTime) {
    let shown = zone.local_time(instant).unwrap().date_time;
    let found = checked_instants(zone, shown);
    let is_back = match found {
        Instants::One(only) => only == instant,
        Instants::Twice { first, second } => first == instant || second == instant,
        Instants::Skipped { .. } => false,
    };
    let name = zone.name();
    assert!(is_back, "{name}: {instant:?} shows {shown}: {found:?}");
}

/// In October 2023 Greenland was to put its clocks back and at the same moment took a new standard offset, so that they
/// just went on.
#[test]
fn the_hour_that_nuuk_would_have_repeated_was_shown_once() {
    for zone in ["America/Nuuk", "America/Godthab"].map(bundled) {
        for (shown, instant) in [
            ("2023-10-28T22:59:59", "2023-10-29T00:59:59Z"),
            ("2023-10-28T23:00:00", "2023-10-29T01:00:00Z"),
            ("2023-10-28T23:30:00", "2023-10-29T01:30:00Z"),
            ("2023-10-28T23:59:59", "2023-10-29T01:59:59Z"),
            ("2023-10-29T00:00:00", "2023-10-29T02:00:00Z"),
        ] {
            let found = zone.instants(local(shown));
            assert_eq!(found, Ok(Instants::One(utc(instant))), "{shown}");
        }
    }
}

#[test]
fn around_every_change_of_the_clocks_the_answer_is_what_they_show() {
    // The last change that a file has is in 2087, in Morocco.
    let until = "2090-01-01T00:00:00Z".parse().unwrap();
    let nanosecond = SignedDuration::from_nanos(1);
    // Many names share a file.
    let mut files = HashSet::new();
    let is_new = |zone: &&TimeZone| files.insert(bundled_file(zone.name().as_str()));
    for zone in ZONES.iter().filter(is_new) {
        let changes = zone.rules.following(Timestamp::MIN);
        for change in changes.take_while(|change| change.timestamp() < until) {
            let (at, after) = (change.timestamp(), change.offset());
            let before = zone.rules.to_offset(at - nanosecond);
            // What is skipped or repeated. Where the clocks just go on, the hour that begins then.
            let start = before.min(after).to_datetime(at);
            let moved = (after.seconds() - before.seconds()).unsigned_abs();
            let length = SignedDuration::from_secs(if moved == 0 { 3600 } else { moved.into() });
            let (half, end) = (length / 2, start + length);
            for around in [start, end] {
                for place in [-half, -nanosecond, SignedDuration::ZERO, nanosecond, half] {
                    let shown = around + place;
                    checked_instants(zone, LocalDateTime(shown));
                    for offset in [before, after] {
                        let instant = offset.to_timestamp(shown).unwrap();
                        assert_comes_back(zone, system_time(instant).unwrap());
                    }
                }
            }
        }
    }
}

/// The clocks are put back from 02:00 to 00:00, and one hour later forward from 01:00 to 03:00. No zone of the bundled
/// copy has two changes as close together as this, but a file can have them.
#[test]
fn of_two_changes_closer_together_than_they_move_the_clocks_both_count() {
    let [new_year, back, forward] = [
        "2026-01-01T00:00:00Z",
        "2026-04-10T00:00:00Z",
        "2026-04-10T01:00:00Z",
    ];
    let half_past_one = local("2026-04-10T01:30:00");
    let once_before = Instants::One(utc("2026-04-09T23:30:00Z"));
    for (changes, expected, what) in [
        (
            &[(new_year, 1), (back, 0), (forward, 1)][..],
            once_before,
            "both are recorded",
        ),
        (
            &[(new_year, 1), (back, 0)],
            once_before,
            "the second one comes from the rule",
        ),
        (
            &[(back, 0)],
            skipped(utc(forward)),
            "at the first one the clocks just went on",
        ),
        (
            &[(new_year, 1), (forward, 1)],
            once_before,
            "at the second one the clocks just went on",
        ),
    ] {
        let seconds = |text: &str| text.parse::<Timestamp>().unwrap().as_second();
        let changes = changes.iter().map(|(at, added)| (seconds(at), *added));
        let changes = changes.collect::<Vec<_>>();
        let file = made_by_hand(&changes, &[]);
        let zone = TimeZone {
            rules: Rules::tzif("by hand", &file).unwrap(),
            ..bundled("Etc/UTC")
        };
        assert_eq!(zone.instants(half_past_one), Ok(expected), "{what}");
        for minutes in (-360..360).step_by(5) {
            let place = SignedDuration::from_mins(minutes);
            checked_instants(&zone, LocalDateTime(half_past_one.0 + place));
            let instant = back.parse::<Timestamp>().unwrap() + place;
            assert_comes_back(&zone, system_time(instant).unwrap());
        }
    }
}

/// So a quarter of an hour of UTC never lies across two local hours.
#[test]
fn every_offset_from_now_on_is_a_whole_number_of_quarter_hours() {
    let written = "2026-12-01T00:00:00Z".parse().unwrap();
    let end = "2100-01-01T00:00:00Z".parse().unwrap();
    for zone in &*ZONES {
        let changes = zone.rules.following(written);
        let later = changes.take_while(|change| change.timestamp() < end);
        let offsets = std::iter::once(zone.rules.to_offset(written))
            .chain(later.map(|change| change.offset()));
        for offset in offsets {
            assert_eq!(offset.seconds() % 900, 0, "{}", zone.name());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn to_local_time_and_back_gives_the_instant_in_every_zone(
        // From 1970 to 2100.
        seconds in 0_u64..4_102_444_800,
        nanoseconds in 0_u32..1_000_000_000,
    ) {
        let instant = SystemTime::UNIX_EPOCH + Duration::new(seconds, nanoseconds);
        for zone in &*ZONES {
            assert_comes_back(zone, instant);
        }
    }
}

#[test]
fn outside_of_its_range_the_answer_is_an_error() {
    let zone = bundled(CHICAGO);
    let ends = ["-009999-01-02T01:59:59Z", "9999-12-30T22:00:00.999999999Z"];
    let [first, last] = ends.map(utc);
    for end in [first, last] {
        let shown = zone.local_time(end).unwrap().date_time;
        assert_eq!(zone.instants(shown), Ok(Instants::One(end)));
    }
    let nanosecond = Duration::from_nanos(1);
    for beyond in [first - nanosecond, last + nanosecond] {
        assert_eq!(zone.local_time(beyond), Err(OutOfRange));
    }
    // A clock that nobody has set.
    assert!(zone.local_time(SystemTime::UNIX_EPOCH - ONE_HOUR).is_ok());
    // The last evening of the last year is an instant after it.
    let last = LocalDateTime::new((9999, 12, 31), (23, 59, 59)).unwrap();
    assert_eq!(zone.instants(last), Err(OutOfRange));
}

#[test]
fn a_local_date_and_time_exists_in_the_calendar_and_on_the_clock() {
    let (date, time) = ((2028, 2, 29), (23, 59, 58));
    let leap_day = LocalDateTime::new(date, time).unwrap();
    assert_eq!((leap_day.date(), leap_day.time()), (date, time));
    assert_eq!(leap_day.to_string(), "2028-02-29T23:59:58");
    assert_eq!(local("2028-02-29T23:59:58.000000007").nanosecond(), 7);
    let refused = Err(NoSuchDateTime);
    for (month, day) in [(2, 29), (4, 31), (0, 1), (13, 1), (200, 1), (1, 0)] {
        assert_eq!(
            LocalDateTime::new((2026, month, day), time),
            refused,
            "{month}-{day}"
        );
    }
    assert_eq!(LocalDateTime::new((10_000, 1, 1), time), refused);
    for time in [(24, 0, 0), (0, 60, 0), (23, 59, 60), (0, 0, 255)] {
        assert_eq!(LocalDateTime::new(date, time), refused, "{time:?}");
    }
}
