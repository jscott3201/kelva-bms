//! From UTC to local time and back, on the days the clocks change and on every other.

use std::collections::HashSet;
use std::sync::LazyLock;

use jiff::SignedDuration;
use proptest::prelude::*;

use super::super::system::rules_in;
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

/// The clocks of a zone: from when on they have which offset. Each goes up to the next one, and the last goes on.
type Stretches = [(Timestamp, Offset)];

fn stretches(zone: &TimeZone, until: &str) -> Vec<(Timestamp, Offset)> {
    let until = until.parse().unwrap();
    let changes = zone.rules.following(Timestamp::MIN);
    let changes = changes.take_while(|change| change.timestamp() < until);
    let first = (Timestamp::MIN, zone.rules.to_offset(Timestamp::MIN));
    let later = changes.map(|change| (change.timestamp(), change.offset()));
    iter::once(first).chain(later).collect()
}

/// When the clocks show `local`, by a look at every one of the `stretches`.
fn searched(stretches: &Stretches, local: LocalDateTime) -> Instants {
    let ends = stretches.iter().skip(1).map(|(at, _)| *at);
    let with_ends = stretches.iter().zip(ends.chain([Timestamp::MAX]));
    let shown = with_ends.filter_map(|((from, offset), end)| {
        let instant = offset.to_timestamp(local.0).unwrap();
        (*from <= instant && instant < end).then(|| system_time(instant).unwrap())
    });
    match shown.collect::<Vec<_>>()[..] {
        [only] => Instants::One(only),
        [first, .., second] => Instants::Twice { first, second },
        [] => {
            let changes = stretches.iter().zip(&stretches[1..]);
            let mut over_it = changes.filter(|((_, before), (at, after))| {
                before.to_datetime(*at) <= local.0 && local.0 < after.to_datetime(*at)
            });
            skipped(system_time(over_it.next().unwrap().1.0).unwrap())
        }
    }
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
    let nanosecond = SignedDuration::from_nanos(1);
    // Many names share a file.
    let mut files = HashSet::new();
    let is_new = |zone: &&TimeZone| files.insert(bundled_file(zone.name().as_str()));
    for zone in ZONES.iter().filter(is_new) {
        // The last change that a file has is in 2087, in Morocco.
        let stretches = stretches(zone, "2090-01-01T00:00:00Z");
        let changes = stretches.iter().zip(&stretches[1..]);
        for (number, (&(_, before), &(at, after))) in changes.enumerate() {
            for (instant, offset) in [(at - nanosecond, before), (at, after)] {
                let shown = zone.local_time(system_time(instant).unwrap()).unwrap();
                assert_eq!(shown.date_time.0, offset.to_datetime(instant));
            }
            // What is skipped or repeated. Where the clocks just go on, the hour that begins then.
            let start = before.min(after).to_datetime(at);
            let moved = (after.seconds() - before.seconds()).unsigned_abs();
            let length = SignedDuration::from_secs(if moved == 0 { 3600 } else { moved.into() });
            let (half, end) = (length / 2, start + length);
            // The others are too far away to show the same time.
            let near = &stretches[number.saturating_sub(2)..stretches.len().min(number + 4)];
            for around in [start, end] {
                for place in [-half, -nanosecond, SignedDuration::ZERO, nanosecond, half] {
                    let shown = LocalDateTime(around + place);
                    let expected = searched(near, shown);
                    let found = zone.instants(shown);
                    assert_eq!(found, Ok(expected), "{}: {shown}", zone.name());
                }
            }
        }
    }
}

/// The zone of a file that is made by hand.
fn zone_by_hand(first: i32, changes: &[(i64, i32)], rule: &str) -> TimeZone {
    let file = made_by_hand(first, changes, &[], rule);
    let name = name("Kelva/ByHand");
    let rules = rules_in(&name, &file).unwrap();
    let data = bundled(CHICAGO).data;
    TimeZone { name, data, rules }
}

/// No zone of the bundled copy has two changes as close together as these, but a file can have them.
#[test]
fn of_changes_that_are_close_together_every_one_counts() {
    let one = |at| Instants::One(utc(at));
    // Back from 02:00 to 00:00, and one hour later forward from 01:00 to 03:00.
    let (back, forward) = ("2026-04-10T00:00:00Z", "2026-04-10T01:00:00Z");
    let (at_eight, half_past) = ("2027-01-15T08:00:00Z", "2027-01-15T08:30:00Z");
    let (at_midnight, at_ten) = ("2027-01-15T00:00:00Z", "2027-01-15T10:00:00Z");
    let two = 2 * HOUR;
    let largest = Offset::MAX.seconds();
    for (what, first, changes, rule, shown, expected) in [
        (
            "both are recorded",
            two,
            &[(back, 0), (forward, two)][..],
            ONE_WINTER_HOUR,
            "2026-04-10T01:30:00",
            one("2026-04-09T23:30:00Z"),
        ),
        (
            "the second one comes from the rule",
            two,
            &[(back, 0)],
            ONE_WINTER_HOUR,
            "2026-04-10T01:30:00",
            one("2026-04-09T23:30:00Z"),
        ),
        (
            "at the first one the clocks just go on",
            0,
            &[(back, 0)],
            ONE_WINTER_HOUR,
            "2026-04-10T01:30:00",
            skipped(utc(forward)),
        ),
        (
            "at the second one the clocks just go on",
            two,
            &[(forward, two)],
            ONE_WINTER_HOUR,
            "2026-04-10T01:30:00",
            one("2026-04-09T23:30:00Z"),
        ),
        (
            "back by two hours, and forward by one",
            two,
            &[(at_eight, 0), (half_past, HOUR)],
            "AAA-1",
            "2027-01-15T08:30:00",
            one("2027-01-15T06:30:00Z"),
        ),
        (
            "over the date line, and forward by one hour",
            13 * HOUR,
            &[(at_midnight, -11 * HOUR), (at_ten, -10 * HOUR)],
            "AAA10",
            "2027-01-14T23:30:00",
            one("2027-01-14T10:30:00Z"),
        ),
        (
            "back twice, so that the time is shown three times",
            3 * HOUR,
            &[(at_eight, two), (half_past, HOUR)],
            "AAA-1",
            "2027-01-15T10:15:00",
            Instants::Twice {
                first: utc("2027-01-15T07:15:00Z"),
                second: utc("2027-01-15T09:15:00Z"),
            },
        ),
        // The furthest that an instant can be from the local time, and the change is right beside it.
        (
            "up to the change by the largest offset",
            largest,
            &[(at_midnight, 0)],
            "AAA0",
            "2027-01-16T01:59:58",
            Instants::Twice {
                first: utc("2027-01-14T23:59:59Z"),
                second: utc("2027-01-16T01:59:58Z"),
            },
        ),
        (
            "from the change on by the smallest offset",
            0,
            &[(at_midnight, -largest), ("2027-02-01T00:00:00Z", 0)],
            "AAA0",
            "2027-01-13T22:00:01",
            Instants::Twice {
                first: utc("2027-01-13T22:00:01Z"),
                second: utc("2027-01-15T00:00:00Z"),
            },
        ),
    ] {
        let seconds = |at: &str| at.parse::<Timestamp>().unwrap().as_second();
        let changes = changes.iter().map(|(at, offset)| (seconds(at), *offset));
        let zone = zone_by_hand(first, &changes.collect::<Vec<_>>(), rule);
        assert_eq!(zone.instants(local(shown)), Ok(expected), "{what}");
        let stretches = stretches(&zone, "2028-01-01T00:00:00Z");
        // Three days before it and after it.
        for minutes in (-4320..4320).step_by(5) {
            let place = local(shown).0 + SignedDuration::from_mins(minutes);
            let (place, zone) = (LocalDateTime(place), &zone);
            let expected = searched(&stretches, place);
            assert_eq!(zone.instants(place), Ok(expected), "{what}: {place}");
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
        let offsets =
            iter::once(zone.rules.to_offset(written)).chain(later.map(|change| change.offset()));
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
            let shown = zone.local_time(instant).unwrap();
            let is_back = match zone.instants(shown.date_time).unwrap() {
                Instants::One(only) => only == instant,
                Instants::Twice { first, second } => first == instant || second == instant,
                Instants::Skipped { .. } => false,
            };
            prop_assert!(is_back, "{} at {shown:?}", zone.name());
        }
    }

    /// Up to five changes, each up to 40 hours after the one before it, with any offsets. All is in half hours, so that a
    /// look every half hour meets each beginning and end.
    #[test]
    fn whatever_the_changes_are_the_answer_is_what_the_clocks_show(
        first in -47_i32..=47,
        changes in proptest::collection::vec((1_i64..=80, -47_i32..=47), 1..=5),
    ) {
        let mut at = 1_800_000_000;
        let changes = changes.iter().map(|(later, offset)| {
            at += later * 1800;
            (at, offset * 1800)
        });
        let changes = changes.collect::<Vec<_>>();
        let last = changes[changes.len() - 1].1;
        // In a rule the hours to the west of Greenwich are the positive ones.
        let sign = if last > 0 { '-' } else { '+' };
        let (hours, minutes) = (last.abs() / HOUR, last.abs() % HOUR / 60);
        let zone = zone_by_hand(first * 1800, &changes, &format!("AAA{sign}{hours}:{minutes:02}"));
        let stretches = stretches(&zone, "2100-01-01T00:00:00Z");
        for half_hours in -60..=460 {
            let place = Timestamp::from_second(1_800_000_000 + half_hours * 1800).unwrap();
            let place = LocalDateTime(Offset::UTC.to_datetime(place));
            prop_assert_eq!(zone.instants(place), Ok(searched(&stretches, place)), "{}", place);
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

/// The clocks are changed on the last day of the range, or on its first one.
#[test]
fn beside_an_end_of_its_range_only_a_time_that_is_shown_outside_is_an_error() {
    let forward = zone_by_hand(0, &[], "AAA0BBB-2,J364/12,J1/2");
    let back = zone_by_hand(0, &[], "AAA0BBB-2,J1/0,J364/23");
    let first_day = zone_by_hand(0, &[], "AAA0BBB-2,J2/12,J3/2");
    let one = |at| Ok(Instants::One(utc(at)));
    for (zone, shown, expected) in [
        (&forward, "9999-12-30T11:00:00", one("9999-12-30T11:00:00Z")),
        (
            &forward,
            "9999-12-30T13:00:00",
            Ok(skipped(utc("9999-12-30T12:00:00Z"))),
        ),
        (&forward, "9999-12-30T23:00:00", one("9999-12-30T21:00:00Z")),
        (&forward, "9999-12-31T00:30:00", Err(OutOfRange)),
        (&back, "9999-12-30T20:30:00", one("9999-12-30T18:30:00Z")),
        // Once inside, and once more half an hour after the end.
        (&back, "9999-12-30T22:30:00", Err(OutOfRange)),
        (&first_day, "-009999-01-02T01:00:00", Err(OutOfRange)),
        (
            &first_day,
            "-009999-01-02T03:00:00",
            one("-009999-01-02T03:00:00Z"),
        ),
        (
            &first_day,
            "-009999-01-02T13:00:00",
            Ok(skipped(utc("-009999-01-02T12:00:00Z"))),
        ),
    ] {
        assert_eq!(zone.instants(local(shown)), expected, "{shown}");
    }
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
