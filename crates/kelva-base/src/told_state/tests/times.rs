//! Which look tells a change, and which time it has.

use super::*;

const NANOSECOND: Duration = Duration::from_nanos(1);

/// Two states, as a condition of the node itself has them, where nothing is held back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Condition {
    Fine,
    Bad,
}
use Condition::{Bad, Fine};

impl Ranked for Condition {
    const BEST: Self = Fine;
}

impl Set for Condition {
    const ALL: &'static [Self] = &[Fine, Bad];
}

/// After a start, and after the state was not known for five minutes.
#[test]
fn both_times_are_over_at_their_last_nanosecond_and_not_before_it() -> Result<(), Failure> {
    for (told, now, time) in [
        (Online, Offline, MINUTE),
        (Slow, Offline, MINUTE),
        (Offline, Online, TEN_MINUTES),
        (Offline, Slow, TEN_MINUTES),
    ] {
        case(
            told,
            [
                at_once().set(is(now)).expect_nothing(),
                after(time - NANOSECOND).expect_nothing(),
                after(NANOSECOND).expect(Tells(now, 0, 0)),
            ],
        )?;
        case(
            told,
            [
                at_once().set(is(now)).expect_nothing(),
                after(time - NANOSECOND).set(goes_unknown).expect_nothing(),
                after(5 * MINUTE).set(goes(now)).expect_nothing(),
                after(time - NANOSECOND).expect_nothing(),
                after(NANOSECOND).expect(Tells(now, time.as_secs() as i64 + 299, 2)),
            ],
        )?;
    }
    Ok(())
}

#[test]
fn the_first_minute_tells_the_state_at_its_end_and_not_the_worst_of_it() -> Result<(), Failure> {
    let spells = [
        (0, Some(Online)),
        (10, Some(Offline)),
        (50, Some(Slow)),
        (70, Some(Online)),
    ];
    let a_second = (0..800, 1);
    let slow = (60, Tells(Slow, 50, 2));
    case(Online, looks(&spells[..3], a_second.clone(), &[slow]))?;
    // Slow until second 70, and ten minutes more.
    let online = (670, Tells(Online, 70, 1));
    case(Online, looks(&spells, a_second.clone(), &[slow, online]))?;
    let spells = [(0, Some(Online)), (10, Some(Offline)), (50, Some(Online))];
    case(Online, looks(&spells, a_second, &[]))
}

/// The time is the beginning without a break: slow from second 10 to 20 counts for nothing.
#[test]
fn a_state_that_was_there_before_within_the_first_minute_began_when_it_came_back()
-> Result<(), Failure> {
    let spells = [
        (0, Some(Online)),
        (10, Some(Slow)),
        (20, Some(Online)),
        (50, Some(Slow)),
    ];
    case(
        Online,
        looks(&spells, (0..800, 1), &[(60, Tells(Slow, 50, 3))]),
    )
}

#[test]
fn the_first_look_after_the_first_minute_counts_when_none_falls_on_its_end() -> Result<(), Failure>
{
    case(
        Online,
        [
            at_once().set(is(Online)).expect_nothing(),
            after(45 * SECOND).set(goes(Slow)).expect_nothing(),
            after(30 * SECOND)
                .set(goes(Offline))
                .expect(Tells(Offline, 75, 2)),
        ],
    )
}

#[test]
fn a_worse_state_is_told_at_the_first_look_when_nothing_is_held_back() -> Result<(), Failure> {
    let damping = Damping {
        hold_back: Duration::ZERO,
        ..DAMPING
    };
    let case = |rows| case_with(damping, Fine, 0, rows);
    let spells = [(0, Some(Bad)), (30, Some(Fine))];
    let told = [(0, Tells(Bad, 0, 0)), (630, Tells(Fine, 30, 1))];
    case(looks(&spells, (0..800, 1), &told))?;
    // It comes back a second before its end would be told, and again after "not known".
    let spells = [
        (0, Some(Fine)),
        (30, Some(Bad)),
        (40, Some(Fine)),
        (639, Some(Bad)),
        (640, None),
        (700, Some(Fine)),
        (1_300, Some(Bad)),
    ];
    // At 639 it has been fine for 599 s. At 1,300 it would be told well, and is bad again.
    let told = [(30, Tells(Bad, 30, 1))];
    case(looks(&spells, (0..1_400, 1), &told))
}

/// Puts the question after each look.
fn and_asks<S: Set>(
    looks: Vec<Line<S>>,
    better_since: impl Fn(u64) -> Option<i64>,
) -> impl Iterator<Item = Line<S>> {
    let rows = looks.into_iter().zip(0..);
    rows.flat_map(move |(look, second)| {
        let asks = at_once().set(asks);
        let answer = match better_since(second) {
            Some(since) => asks.expect(IsBetterSince(since)),
            None => asks.expect_nothing(),
        };
        [look, answer]
    })
}

const OFFLINE_SLOW_ONLINE: [(u64, Option<Device>); 3] =
    [(0, Some(Offline)), (100, Some(Slow)), (300, Some(Online))];

#[test]
fn a_trouble_that_eases_is_told_step_by_step_and_the_question_says_since_when()
-> Result<(), Failure> {
    let told = [
        (60, Tells(Offline, 0, 0)),
        (700, Tells(Slow, 100, 2)),
        (900, Tells(Online, 300, 0)),
    ];
    let looks = looks(&OFFLINE_SLOW_ONLINE, (0..1_000, 1), &told);
    let better_since = |second| match second {
        100..700 => Some(100),
        700..900 => Some(300),
        _ => None,
    };
    case(Online, and_asks(looks, better_since))
}

#[test]
fn looks_that_are_further_apart_tell_no_end_earlier() -> Result<(), Failure> {
    let told_with = |every, slow, online| {
        let looks = looks(&OFFLINE_SLOW_ONLINE, (0..1_500, every), &[slow, online]);
        case(Offline, looks)
    };
    told_with(1, (700, Tells(Slow, 100, 2)), (900, Tells(Online, 300, 0)))?;
    told_with(
        120,
        (720, Tells(Slow, 120, 2)),
        (960, Tells(Online, 360, 0)),
    )?;
    told_with(
        180,
        (900, Tells(Slow, 180, 2)),
        (1_080, Tells(Online, 360, 0)),
    )?;
    // It is slow for 200 s, so each of these sees it.
    for every in 1..=200 {
        let first_look_from = |second: u64| second.next_multiple_of(every);
        let (slow, online) = (first_look_from(100), first_look_from(300));
        let ends = (first_look_from(slow + 600), first_look_from(online + 600));
        assert!(ends.0 >= 700 && ends.1 >= 900);
        told_with(
            every as usize,
            (ends.0, Tells(Slow, slow as i64, 2)),
            (ends.1, Tells(Online, online as i64, 0)),
        )?;
    }
    Ok(())
}

#[test]
fn a_bad_spell_within_the_ten_minutes_is_told_or_begins_them_again() -> Result<(), Failure> {
    // Less bad than what is told: it is the worst of the ten minutes after offline, and has ten minutes of its own.
    let spells = [
        (0, Some(Offline)),
        (100, Some(Online)),
        (300, Some(Slow)),
        (350, Some(Online)),
    ];
    let told = [
        (60, Tells(Offline, 0, 0)),
        (700, Tells(Slow, 100, 3)),
        (950, Tells(Online, 350, 0)),
    ];
    case(Online, looks(&spells, (0..1_100, 1), &told))?;
    // Worse than what is told, but within the first minute, so nobody was told of it.
    let spells = [(0, Some(Slow)), (10, Some(NoRoute)), (30, Some(Online))];
    let told = [(630, Tells(Online, 30, 2))];
    case(Slow, looks(&spells, (0..1_100, 1), &told))
}

/// The worst pattern: every state that is over still counts, until ten minutes after its own end.
#[test]
fn a_thing_that_improves_through_every_state_is_told_each_of_them_in_its_turn()
-> Result<(), Failure> {
    let spells = [
        (0, Some(Replaced)),
        (60, Some(NoRoute)),
        (120, Some(Offline)),
        (180, Some(Moved)),
        (240, Some(Changed)),
        (300, Some(NotConfirmed)),
        (360, Some(Slow)),
        (420, Some(Online)),
        (480, Some(Slow)),
        (540, Some(Online)),
    ];
    let told = [
        (660, Tells(NoRoute, 60, 9)),
        (720, Tells(Offline, 120, 0)),
        (780, Tells(Moved, 180, 0)),
        (840, Tells(Changed, 240, 0)),
        (900, Tells(NotConfirmed, 300, 0)),
        (960, Tells(Slow, 360, 0)),
        // Slow came back at 480 and ended at 540.
        (1_140, Tells(Online, 540, 0)),
    ];
    case(Replaced, looks(&spells, (0..1_500, 1), &told))
}

#[test]
fn an_end_that_nobody_saw_has_the_time_of_the_first_look_and_not_that_of_the_state_of_now()
-> Result<(), Failure> {
    // Less bad from the first look on, and worse again than at that look when it is told.
    let spells = [(0, Some(Slow)), (100, Some(Offline)), (200, Some(Online))];
    let offline = (600, Tells(Offline, 0, 1));
    case(Replaced, looks(&spells[..2], (0..1_500, 1), &[offline]))?;
    let told = [(600, Tells(Offline, 0, 2)), (800, Tells(Online, 200, 0))];
    case(Replaced, looks(&spells, (0..1_500, 1), &told))
}

#[test]
fn while_the_state_is_not_known_nothing_is_told_and_both_times_begin_anew_after_it()
-> Result<(), Failure> {
    // Within the first minute, and from the start on.
    let spells = [(0, Some(Offline)), (30, None), (40, Some(Offline))];
    let told = [(100, Tells(Offline, 40, 2))];
    case(Online, looks(&spells, (0..800, 1), &told))?;
    let spells = [(0, None), (500, Some(Online)), (530, Some(Slow))];
    let told = [(560, Tells(Slow, 530, 2))];
    case(Online, looks(&spells, (0..1_200, 1), &told))?;
    // Within the ten minutes, for one look and for an hour.
    let spells = [(0, Some(Online)), (300, None), (301, Some(Online))];
    let told = [(901, Tells(Online, 301, 2))];
    case(Offline, looks(&spells, (0..1_000, 1), &told))?;
    let spells = [(0, Some(Online)), (599, None), (4_199, Some(Online))];
    let told = [(4_799, Tells(Online, 4_199, 2))];
    let better_since = |second| match second {
        0..599 => Some(0),
        4_199..4_799 => Some(4_199),
        _ => None,
    };
    let looks = looks(&spells, (0..5_000, 1), &told);
    case(Offline, and_asks(looks, better_since))
}

/// The times are those that a person reads, so they are the ones that the clock showed at their looks.
#[test]
fn a_clock_that_is_set_forward_or_back_changes_nothing_that_is_told() -> Result<(), Failure> {
    case(
        Online,
        [
            at_once().set(is(Online)).expect_nothing(),
            after(10 * SECOND)
                .set_civil(noon() + 2 * HOUR)
                .set(goes(Offline))
                .expect_nothing(),
            after(49 * SECOND).expect_nothing(),
            after(SECOND)
                .set_civil(noon() - 2 * HOUR)
                .expect(Tells(Offline, 7_200, 1)),
            after(40 * SECOND)
                .set_civil(noon() - HOUR)
                .set(goes(Online))
                .expect_nothing(),
            after(300 * SECOND)
                .set_civil(noon() + 24 * HOUR)
                .expect_nothing(),
            after(299 * SECOND)
                .set_civil(noon() - 24 * HOUR)
                .expect_nothing(),
            after(SECOND).expect(Tells(Online, -3_600, 1)),
        ],
    )
}

#[test]
fn a_look_at_the_instant_of_the_one_before_has_its_own_time_of_day() -> Result<(), Failure> {
    case(
        Online,
        [
            at_once().set(is(Online)).expect_nothing(),
            at_once()
                .set_civil(noon() + HOUR)
                .set(goes(Offline))
                .expect_nothing(),
            after(MINUTE).expect(Tells(Offline, 3_600, 1)),
        ],
    )
}

#[test]
fn a_look_with_an_earlier_time_counts_as_made_at_the_time_of_the_call_before() -> Result<(), Failure>
{
    // Within the first minute: one that shows nothing new, and one that is the first to show the trouble.
    case(
        Online,
        [
            at_once().set(is(Online)).expect_nothing(),
            after(20 * SECOND).expect_nothing(),
            after(10 * SECOND)
                .set(goes(Offline))
                .set(has_the_time_of(2))
                .expect_nothing(),
            after(20 * SECOND).set(has_the_time_of(3)).expect_nothing(),
            after(9 * SECOND).expect_nothing(),
            after(SECOND).expect(Tells(Offline, 20, 1)),
        ],
    )?;
    // After looks that did not know the state.
    case(
        Online,
        [
            at_once().expect_nothing(),
            after(30 * SECOND).expect_nothing(),
            after(5 * SECOND)
                .set(is(Offline))
                .set(has_the_time_of(2))
                .expect_nothing(),
            after(54 * SECOND).expect_nothing(),
            after(SECOND).expect(Tells(Offline, 30, 0)),
        ],
    )?;
    // The first one that shows something better, one in the ten minutes, and one that comes when they are over.
    case(
        Offline,
        [
            at_once().set(is(Offline)).expect_nothing(),
            after(50 * SECOND).expect_nothing(),
            after(50 * SECOND)
                .set(goes(Online))
                .set(has_the_time_of(2))
                .expect_nothing(),
            after(200 * SECOND).set(has_the_time_of(3)).expect_nothing(),
            after(349 * SECOND).expect_nothing(),
            after(SECOND).set(has_the_time_of(1)).expect_nothing(),
            at_once().expect(Tells(Online, 50, 1)),
        ],
    )
}

#[test]
fn an_end_by_the_caller_is_told_at_once_whatever_the_thing_does() -> Result<(), Failure> {
    let is_told_well = |second| after(SECOND).set(ends).expect(Tells(Online, second, 0));
    // Before the first look, while the state is not known, and within the first minute.
    case(Offline, [is_told_well(1), after(HOUR).expect_nothing()])?;
    case(Offline, [at_once().expect_nothing(), is_told_well(1)])?;
    for state in [Online, Slow, Offline, NoRoute] {
        case(
            Offline,
            [at_once().set(is(state)).expect_nothing(), is_told_well(1)],
        )?;
    }
    // While the ten minutes run, which are forgotten with it.
    let spells = [(0, Some(Offline)), (100, Some(Online))];
    let mut rows = looks(&spells, (0..400, 1), &[(60, Tells(Offline, 0, 0))]);
    rows.extend([
        after(SECOND).set(ends).expect(Tells(Online, 400, 1)),
        after(SECOND).expect_nothing(),
        at_once().set(asks).expect_nothing(),
        after(HOUR).expect_nothing(),
    ]);
    case(Online, rows)?;
    // With the time of second 105, when the last look was at 110. The next look has that of second 106.
    let mut rows = looks(&spells[..1], (0..111, 1), &[(60, Tells(Offline, 0, 0))]);
    rows.extend([
        after(5 * SECOND)
            .set(ends)
            .set(has_the_time_of(6))
            .expect(Tells(Online, 110, 0)),
        after(SECOND).set(has_the_time_of(6)).expect_nothing(),
        after(53 * SECOND).expect_nothing(),
        after(SECOND).expect(Tells(Offline, 110, 0)),
    ]);
    case(Online, rows)
}

#[test]
fn times_of_zero_and_without_an_end_are_taken_as_they_are() -> Result<(), Failure> {
    const A_HUNDRED_YEARS: Duration = Duration::from_secs(3_155_760_000);
    let nothing_is_damped = Damping {
        hold_back: Duration::ZERO,
        better_for: Duration::ZERO,
    };
    case_with(
        nothing_is_damped,
        Online,
        0,
        [
            at_once().set(is(Offline)).expect(Tells(Offline, 0, 0)),
            after(SECOND).set(goes(Slow)).expect(Tells(Slow, 1, 1)),
            at_once().set(goes(Online)).expect(Tells(Online, 1, 1)),
            at_once().set(goes(Moved)).expect(Tells(Moved, 1, 1)),
            after(SECOND).expect_nothing(),
        ],
    )?;
    let worse_is_never_told = Damping {
        hold_back: Duration::MAX,
        ..DAMPING
    };
    case_with(
        worse_is_never_told,
        Slow,
        0,
        [
            at_once().set(is(Offline)).expect_nothing(),
            after(A_HUNDRED_YEARS).expect_nothing(),
            after(SECOND).set(goes(Online)).expect_nothing(),
            after(TEN_MINUTES).expect(Tells(Online, 3_155_760_001, 1)),
        ],
    )?;
    let an_end_is_never_told = Damping {
        better_for: Duration::MAX,
        ..DAMPING
    };
    case_with(
        an_end_is_never_told,
        Offline,
        0,
        [
            at_once().set(is(Online)).expect_nothing(),
            after(A_HUNDRED_YEARS).expect_nothing(),
            at_once().set(asks).expect(IsBetterSince(0)),
            after(SECOND)
                .set(goes(NoRoute))
                .expect(Tells(NoRoute, 3_155_760_001, 1)),
        ],
    )
}
