//! Each row of the rule's table, for every pair of a better and a worse state.

use super::*;

/// Goes through the table with a thing that is told `bad` and is so, for a minute or after an hour in which it was `good`
/// and `bad` for 30 s each.
fn holds_for<S: Set>(good: S, bad: S, has_flapped: bool) -> Result<(), Failure> {
    // The second of the last look, and the changes that are not told yet.
    let (at, open) = if has_flapped { (3_590, 116) } else { (60, 0) };
    let then = |rows: Vec<Line<S>>| {
        let before = if has_flapped {
            let state = |spell| if spell % 2 == 0 { good } else { bad };
            let spells: Vec<_> = (0..120)
                .map(|spell| (30 * spell, Some(state(spell))))
                .collect();
            // Good at the end of the first minute. The third change is the first one after it to bad.
            looks(&spells, (0..3_600, 10), &[(90, Tells(bad, 90, 3))])
        } else {
            vec![
                at_once().set(is(bad)).expect_nothing(),
                after(MINUTE).expect(Tells(bad, 0, 0)),
            ]
        };
        case(good, before.into_iter().chain(rows))
    };

    for worse in S::ALL.iter().filter(|state| **state > bad) {
        then(vec![after(SECOND).set(goes(*worse)).expect(Tells(
            *worse,
            at + 1,
            open + 1,
        ))])?;
    }
    // The same.
    then(vec![
        after(SECOND).expect_nothing(),
        after(HOUR).expect_nothing(),
    ])?;
    // Better.
    then(vec![
        after(SECOND).set(goes(good)).expect_nothing(),
        after(TEN_MINUTES - SECOND).expect_nothing(),
        after(SECOND).expect(Tells(good, at + 1, open + 1)),
        after(HOUR).expect_nothing(),
    ])?;
    // Not known, and then better.
    then(vec![
        after(SECOND).set(goes(good)).expect_nothing(),
        after(SECOND).set(goes_unknown).expect_nothing(),
        after(HOUR).expect_nothing(),
        after(SECOND).set(goes(good)).expect_nothing(),
        after(TEN_MINUTES - SECOND).expect_nothing(),
        after(SECOND).expect(Tells(good, at + 3_603, open + 3)),
    ])?;
    // No longer in the site, or disabled. Then it is back, or enabled again, and is a new one.
    then(vec![
        after(SECOND).set(ends).expect(Tells(S::BEST, at + 1, open)),
        after(SECOND)
            .set(ends)
            .expect_nothing()
            .because("nothing worse is told any more"),
        after(SECOND).expect_nothing(),
        after(MINUTE - SECOND).expect_nothing(),
        after(SECOND).expect(Tells(bad, at + 3, 0)),
    ])
}

fn holds_for_every_pair<S: Set>(has_flapped: bool) {
    for (number, bad) in S::ALL.iter().enumerate() {
        for good in &S::ALL[..number] {
            if let Err(failure) = holds_for(*good, *bad, has_flapped) {
                panic!("{good:?} and {bad:?}: {failure}");
            }
        }
    }
}

#[test]
fn a_trouble_is_told_when_it_begins_grows_and_is_over_and_never_in_between() {
    holds_for_every_pair::<Device>(false);
    holds_for_every_pair::<Network>(false);
}

#[test]
fn a_thing_that_has_flapped_for_an_hour_is_told_like_any_other() {
    holds_for_every_pair::<Device>(true);
    holds_for_every_pair::<Network>(true);
}

/// One that is well, one that never answers, and one that is gone within the first minute.
fn a_new_one_of<S: Set>() -> Result<(), Failure> {
    case(
        S::BEST,
        [
            at_once().set(is(S::BEST)).expect_nothing(),
            after(HOUR).expect_nothing(),
            after(SECOND).set(ends).expect_nothing(),
        ],
    )?;
    for bad in &S::ALL[1..] {
        case(
            S::BEST,
            [
                at_once().set(is(*bad)).expect_nothing(),
                after(MINUTE - SECOND).expect_nothing(),
                after(SECOND).expect(Tells(*bad, 0, 0)),
            ],
        )?;
        case(
            S::BEST,
            [
                at_once().set(goes(*bad)).expect_nothing(),
                after(MINUTE - SECOND).set(ends).expect_nothing(),
                after(SECOND).expect_nothing(),
                after(MINUTE - SECOND).expect_nothing(),
                after(SECOND).expect(Tells(*bad, 60, 0)),
            ],
        )?;
    }
    Ok(())
}

#[test]
fn a_new_thing_is_told_only_when_it_is_not_well_after_the_first_minute() -> Result<(), Failure> {
    a_new_one_of::<Device>()?;
    a_new_one_of::<Network>()
}

/// A start from each state, at a thing in each state, after the program or the machine was down for 30 s.
fn a_start_of<S: Set>() -> Result<(), Failure> {
    for told in S::ALL {
        for now in S::ALL {
            for has_lost_power in [false, true] {
                let down = after(30 * SECOND);
                let starts = if has_lost_power {
                    down.power_returns()
                } else {
                    down.restart()
                };
                let (waits, says) = match now.cmp(told) {
                    std::cmp::Ordering::Less => (TEN_MINUTES, Some(Tells(*now, 60, 0))),
                    std::cmp::Ordering::Equal => (TEN_MINUTES, None),
                    std::cmp::Ordering::Greater => (MINUTE, Some(Tells(*now, 60, 0))),
                };
                let at_the_end = after(SECOND);
                let rows = [
                    at_once().set(is(*told)).expect_nothing(),
                    // Neither time is over when the program goes down, and both begin anew.
                    after(30 * SECOND).set(goes(*now)).expect_nothing(),
                    starts.set(counts(0)).expect_nothing(),
                    after(waits - SECOND).expect_nothing(),
                    match says {
                        Some(says) => at_the_end.expect(says),
                        None => at_the_end.expect_nothing(),
                    },
                    after(HOUR).expect_nothing(),
                ];
                case(*told, rows)?;
            }
        }
    }
    Ok(())
}

#[test]
fn a_start_tells_nothing_again_and_what_changed_meanwhile_after_the_whole_time()
-> Result<(), Failure> {
    a_start_of::<Device>()?;
    a_start_of::<Network>()
}
