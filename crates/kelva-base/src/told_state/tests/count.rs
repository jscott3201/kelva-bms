//! How many changes an entry has: each one is in one entry, and none in two.

use super::*;

#[test]
fn a_number_that_falls_begins_anew_and_loses_nothing_that_was_counted_before() -> Result<(), Failure>
{
    let ten_seconds = || after(10 * SECOND);
    case(
        Online,
        [
            at_once().set(is(Online)).set(counts(7)).expect_nothing(),
            ten_seconds()
                .set(is(Offline))
                .set(counts(9))
                .expect_nothing(),
            // Within the first minute: 9 before it, and 3 that are new.
            ten_seconds().set(counts(3)).expect_nothing(),
            after(40 * SECOND).expect(Tells(Offline, 10, 12)),
            ten_seconds()
                .set(is(Online))
                .set(counts(4))
                .expect_nothing(),
            // Within the ten minutes: 1 before it, and 2 that are new.
            ten_seconds().set(counts(2)).expect_nothing(),
            // While the state is not known: 1 more.
            ten_seconds()
                .set(goes_unknown)
                .set(counts(1))
                .expect_nothing(),
            // And 5 more at the look that knows it again.
            ten_seconds()
                .set(is(Online))
                .set(counts(6))
                .expect_nothing(),
            after(TEN_MINUTES).expect(Tells(Online, 100, 9)),
        ],
    )
}

#[test]
fn a_caller_without_a_count_tells_none() -> Result<(), Failure> {
    case(
        Online,
        [
            at_once().set(is(Online)).expect_nothing(),
            after(MINUTE).set(is(Offline)).expect(Tells(Offline, 60, 0)),
            after(MINUTE).set(is(Online)).expect_nothing(),
            after(TEN_MINUTES).expect(Tells(Online, 120, 0)),
        ],
    )
}

#[test]
fn what_was_counted_before_the_start_is_not_told() -> Result<(), Failure> {
    let rows = [
        at_once().set(is(Online)).set(counts(500)).expect_nothing(),
        after(SECOND).set(goes(Offline)).expect_nothing(),
        after(59 * SECOND).expect(Tells(Offline, 1, 1)),
    ];
    case_with(DAMPING, Online, 500, rows)
}

#[test]
fn an_end_by_the_caller_that_tells_nothing_drops_what_was_counted_and_counts_on()
-> Result<(), Failure> {
    let spells = [
        (0, Some(Online)),
        (10, Some(Slow)),
        (20, Some(Online)),
        (30, Some(Slow)),
        (40, Some(Online)),
        (100, Some(Slow)),
        (105, Some(Offline)),
    ];
    let before = looks(&spells, (0..50, 1), &[]);
    let end = after(SECOND).set(ends).expect_nothing();
    // The first minute begins at second 51. The two changes since then are the fifth and the sixth.
    let since = looks(&spells, (51..800, 1), &[(111, Tells(Offline, 105, 2))]);
    case(Online, before.into_iter().chain([end]).chain(since))
}

#[test]
fn a_day_of_coming_and_going_every_thirty_seconds_is_told_once_and_its_end_once()
-> Result<(), Failure> {
    let state = |spell| if spell % 2 == 0 { Offline } else { Online };
    let spells: Vec<_> = (0..2_880)
        .map(|spell| (30 * spell, Some(state(spell))))
        .collect();
    let told = [
        // The second change is at this look.
        (60, Tells(Offline, 60, 2)),
        // The last one, the 2,879th, was at 86,370, and it stays online.
        (86_970, Tells(Online, 86_370, 2_877)),
    ];
    case(Online, looks(&spells, (0..90_000, 1), &told))
}

#[test]
fn a_count_stops_at_the_largest_number_and_begins_at_nothing_after_it() -> Result<(), Failure> {
    let most = u64::MAX;
    case_with(
        DAMPING,
        Online,
        most,
        [
            at_once()
                .set(is(Offline))
                .set(counts(most))
                .expect_nothing(),
            after(MINUTE).expect(Tells(Offline, 0, 0)),
        ],
    )?;
    case(
        Online,
        [
            at_once()
                .set(is(Offline))
                .set(counts(most))
                .expect_nothing(),
            after(SECOND).set(counts(3)).expect_nothing(),
            after(MINUTE).expect(Tells(Offline, 0, most)),
            after(SECOND).set(goes(Online)).expect_nothing(),
            after(TEN_MINUTES).expect(Tells(Online, 62, 1)),
        ],
    )
}
