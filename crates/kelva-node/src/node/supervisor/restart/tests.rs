//! The rule as a table, and under any failures at any time.

use kelva_base::clock::SimulatedClock;
use kelva_base::supervision::WINDOW;
use proptest::collection::vec;
use proptest::prelude::*;

use super::*;
use crate::node::specs;

const SECOND: Duration = Duration::from_secs(1);

/// A service without a limit, of which three threads may hang.
const NEVER_PARKED: ChildSpec = ChildSpec {
    restart_limit: None,
    hanging_limit: 3,
    ..specs::LOADER
};

fn at(seconds: u64) -> MonotonicTime {
    MonotonicTime::from_origin(Duration::from_secs(seconds))
}

/// What follows on a failure at `now`, after restarts at these seconds.
fn after(restarts: &[u64], spec: &ChildSpec, hanging: usize, now: u64) -> Next {
    let mut counted = Restarts::default();
    for restart in restarts {
        counted.count(spec, at(*restart));
    }
    counted.after_a_failure(spec, hanging, false, at(now))
}

#[test]
fn a_failure_is_followed_by_a_wait_a_park_or_the_stop_of_the_node_as_the_specification_says() {
    const LOADER: ChildSpec = specs::LOADER;
    let never = ChildSpec {
        restart_rule: RestartRule::Never,
        ..LOADER
    };
    let once = ChildSpec {
        restart_limit: Some(RestartLimit {
            restarts: 1,
            window: 5 * SECOND,
        }),
        ..LOADER
    };
    let start_at = |seconds| Next::StartAt(at(seconds));
    let too_many = Next::Park(Cause::TooManyFailures);
    let too_many_hang = Next::Park(Cause::TooManyHang);
    let rows: [(&[u64], &ChildSpec, usize, u64, Next); 18] = [
        // The wait doubles, and the fourth failure parks.
        (&[], &LOADER, 0, 100, start_at(101)),
        (&[101], &LOADER, 0, 102, start_at(104)),
        (&[101, 104], &LOADER, 0, 105, start_at(109)),
        (&[101, 104, 109], &LOADER, 0, 110, too_many),
        // The first of the three is ten minutes ago, but for a second or not.
        (&[101, 104, 109], &LOADER, 0, 700, too_many),
        (&[101, 104, 109], &LOADER, 0, 701, start_at(709)),
        // Nothing was started for ten minutes, but for a second or not.
        (&[101, 104], &LOADER, 0, 703, start_at(707)),
        (&[101, 104], &LOADER, 0, 704, start_at(705)),
        (&[101, 104, 705], &LOADER, 0, 706, start_at(708)),
        // One thread that hangs is no reason yet.
        (&[], &LOADER, 1, 100, start_at(101)),
        (&[], &LOADER, 2, 100, too_many_hang),
        (&[101, 104, 109], &LOADER, 2, 110, too_many_hang),
        // The longest wait is a minute, however often it has failed. Threads that hang do not park it.
        (&[1, 2, 3, 4, 5, 6], &NEVER_PARKED, 0, 10, start_at(70)),
        (&[1; 100], &NEVER_PARKED, 9, 10, start_at(70)),
        (&[1; 100], &NEVER_PARKED, 0, 601, start_at(602)),
        (&[], &never, 0, 100, Next::StopTheNode),
        (&[100], &once, 0, 104, too_many),
        (&[100], &once, 0, 105, start_at(106)),
    ];
    for (restarts, spec, hanging, now, expected) in rows {
        let found = after(restarts, spec, hanging, now);
        assert_eq!(found, expected, "{restarts:?} {hanging} {now}");
    }
}

/// A hold of the store: the second of the look, and how many it found.
type Hold = (u64, u64);

/// What comes after the last of these holds.
#[test]
fn a_second_hold_of_the_store_in_ten_minutes_parks_a_part_that_may_be_parked_and_one_does_not() {
    const LOADER: ChildSpec = specs::LOADER;
    let never = ChildSpec {
        restart_rule: RestartRule::Never,
        ..LOADER
    };
    let start_at = |seconds| Next::StartAt(at(seconds));
    let twice = Next::Park(Cause::HeldTheStoreTwice);
    let rows: [(&[Hold], &ChildSpec, usize, Next); 11] = [
        (&[(100, 1)], &LOADER, 0, start_at(101)),
        (&[(100, 2)], &LOADER, 0, twice),
        (&[(100, u64::MAX)], &LOADER, 0, twice),
        (&[(100, 1), (101, 1)], &LOADER, 0, twice),
        // The failure after the hold is of another kind.
        (&[(100, 1), (101, 0)], &LOADER, 0, start_at(102)),
        (&[(100, 1), (101, 0), (699, 1)], &LOADER, 0, twice),
        (&[(100, 1), (700, 1)], &LOADER, 0, start_at(701)),
        (&[(100, 1), (700, 1), (701, 1)], &LOADER, 0, twice),
        // Two threads that hang would park it as well.
        (&[(100, 2)], &LOADER, 2, twice),
        (&[(100, 1), (101, 9)], &NEVER_PARKED, 0, start_at(102)),
        (&[(100, 2)], &never, 0, Next::StopTheNode),
    ];
    for (holds, spec, hanging, expected) in rows {
        let mut counted = Restarts::default();
        let mut found = None;
        for (second, times) in holds {
            counted.has_held_the_store(*times, at(*second));
            found = Some(counted.after_a_failure(spec, hanging, false, at(*second)));
        }
        assert_eq!(found, Some(expected), "{holds:?} {hanging}");
    }
}

/// Each run falls silent after half a minute, `s` at the store and `e` elsewhere, and has ended before the next failure.
/// After a dot it falls silent when the window since its start is just over, and not after half a minute.
#[test]
fn a_hang_at_the_store_makes_the_next_wait_longer_and_never_counts_for_the_limit() {
    let follows = |failures: &str| {
        let (mut counted, mut now, mut in_a_row) = (Restarts::default(), 0, 0);
        for (count, place) in failures.chars().enumerate() {
            if place == '.' {
                now += WINDOW.as_secs() - 30;
                in_a_row = 0;
                continue;
            }
            now += 30;
            let next = counted.after_a_failure(&specs::RECORDER, 1, place == 's', at(now));
            let wait = 60.min(1 << in_a_row);
            in_a_row += 1;
            if next != Next::StartAt(at(now + wait)) {
                return (count + 1, Some(next));
            }
            now += wait;
            counted.count(&specs::RECORDER, at(now));
        }
        (failures.len(), None)
    };
    for goes_on in ["sssssssss", "eeesssss", "sesese", "ssss.ss", "eee.sss.eee"] {
        assert_eq!(follows(goes_on), (goes_on.len(), None), "{goes_on}");
    }
    let parks = Some(Next::Park(Cause::TooManyFailures));
    for parked in ["eeee", "sssseeee", "eeesse", "sesesese"] {
        assert_eq!(follows(parked), (parked.len(), parks), "{parked}");
    }
    let two_hang = Restarts::default().after_a_failure(&specs::RECORDER, 2, true, at(30));
    assert_eq!(two_hang, Next::Park(Cause::TooManyHang));
}

/// Each failure is a second, and whether a person is told then. The restart after it comes in the same second.
#[test]
fn a_person_is_told_once_that_a_part_without_a_limit_fails_more_often_than_a_service_may() {
    let told = |spec: &ChildSpec, is_the_disks: &dyn Fn(u64) -> bool, failures: &[u64]| {
        let mut counted = Restarts::default();
        let mut told = Vec::new();
        for second in failures {
            counted.after_a_failure(spec, 0, is_the_disks(*second), at(*second));
            if counted.is_too_often(spec, at(*second)) {
                told.push(*second);
            }
            counted.count(spec, at(*second));
        }
        told
    };
    let rows: [(&[u64], &[u64]); 6] = [
        (&[1, 2, 3], &[]),
        (&[1, 2, 3, 4, 5, 6, 7], &[4]),
        // The first of the three is ten minutes ago, but for a second or not.
        (&[1, 2, 3, 600], &[600]),
        (&[1, 2, 3, 601], &[]),
        // One of them is still in the ten minutes before the next failure, or none is.
        (&[1, 2, 3, 4, 603, 604, 605, 606, 607], &[4]),
        (&[1, 2, 3, 4, 604, 605, 606, 607, 608], &[4, 607]),
    ];
    for (failures, expected) in rows {
        assert_eq!(
            told(&NEVER_PARKED, &|_| false, failures),
            expected,
            "{failures:?}"
        );
        assert_eq!(
            told(&NEVER_PARKED, &|_| true, failures),
            [0; 0],
            "{failures:?}"
        );
        // One with a limit is parked for it, and that has a line of its own.
        assert_eq!(
            told(&specs::LOADER, &|_| false, failures),
            [0; 0],
            "{failures:?}"
        );
    }
    // The fourth is the disk's, and would park nobody. The fifth is not.
    let fourth = |second| second == 4;
    assert_eq!(told(&NEVER_PARKED, &fourth, &[1, 2, 3, 4, 5]), [5]);
}

/// How it goes on after a start: the next failure comes this many tenths of a second later, and a thread hangs for this
/// many seconds, or none does.
fn failures() -> impl Strategy<Value = Vec<(u32, Option<u32>)>> {
    let soon_or_late = prop_oneof![0..50_u32, 0..9000_u32];
    vec(
        (soon_or_late, proptest::option::of(0..2000_u32)),
        1..60_usize,
    )
}

/// Lives through them, with a look each second. Gives when each failure was and when each restart, and whether the part
/// was parked. No start is late by more than the threads that hang make it.
fn live(spec: &ChildSpec, failures: &[(u32, Option<u32>)]) -> (Vec<[MonotonicTime; 2]>, bool) {
    let clock = SimulatedClock::starting_at(std::time::UNIX_EPOCH);
    let now = || clock.clock().now().monotonic();
    let mut restarts = Restarts::default();
    let mut hang_until: Vec<MonotonicTime> = Vec::new();
    let mut told = Vec::new();
    for (tenths, hangs_for) in failures {
        clock.advance(SECOND / 10 * *tenths);
        let failed = now();
        hang_until.extend(hangs_for.map(|it| failed.saturating_add(SECOND * it)));
        let hanging = |now| hang_until.iter().filter(|until| **until > now).count();
        let due = match restarts.after_a_failure(spec, hanging(failed), false, failed) {
            Next::StartAt(due) => due,
            Next::Park(_) => return (told, true),
            Next::StopTheNode => panic!("it has the rule"),
        };
        while now() < due || !has_room(spec, hanging(now())) {
            clock.advance(SECOND);
        }
        restarts.count(spec, now());
        told.push([failed, now()]);
    }
    (told, false)
}

proptest! {
    #[test]
    fn no_part_is_started_before_its_wait_or_a_fourth_time_in_ten_minutes(failures in failures()) {
        let (told, _) = live(&specs::LOADER, &failures);
        let mut wait = SECOND;
        let mut last = at(0);
        for [failed, started] in &told {
            let has_rested = |until: &MonotonicTime| until.checked_duration_since(last) >= Some(WINDOW);
            if has_rested(failed) {
                wait = SECOND;
            }
            let waited = started.checked_duration_since(*failed).unwrap();
            prop_assert!(waited >= wait && waited < wait + SECOND, "{waited:?} and not {wait:?}");
            // The wait itself can be the end of ten minutes without a restart.
            wait = if has_rested(started) { 2 * SECOND } else { (wait * 2).min(60 * SECOND) };
            last = *started;
        }
        for four in told.windows(4) {
            let span = four[3][1].checked_duration_since(four[0][1]).unwrap();
            prop_assert!(span > WINDOW, "four restarts in {span:?}");
        }
    }

    /// Each failure has its restart in the end, and none comes while three threads hang.
    #[test]
    fn a_part_without_a_limit_is_always_started_again(failures in failures()) {
        let (told, is_parked) = live(&NEVER_PARKED, &failures);
        prop_assert!(!is_parked);
        prop_assert_eq!(told.len(), failures.len());
        for (at, [_, started]) in told.iter().enumerate() {
            let hang = failures[..=at].iter().zip(&told).filter(|((_, hangs_for), [failed, _])| {
                hangs_for.is_some_and(|it| failed.saturating_add(SECOND * it) > *started)
            });
            prop_assert!(hang.count() < 3);
        }
    }
}
