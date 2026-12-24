//! A claim from before a restart of the machine, while the node waits for its clock and when that is over.

use kelva_base::clock::trust::{ClockState, TrustReason};
use proptest::prelude::*;

use super::*;

/// The node waits for its clock, and nobody trusts that yet.
const WAITS: ClockState = ClockState {
    reason: TrustReason::NotSynchronised,
    wait: BootWait::Waiting,
};

/// Another run of the boot clock, whose clock is not known yet.
fn waiting() -> Boot {
    Boot {
        clock: SimulatedTrust::new(WAITS).trust(),
        ..boot("second", false)
    }
}

/// The moment at which the clock of this run shows `boot_time`, and the civil clock `civil` since the start.
fn shows(boot_time: Duration, civil: Duration) -> Moment {
    let clock = SimulatedClock::starting_at(start());
    clock.advance(boot_time);
    clock.set_civil(start() + civil);
    clock.clock().now()
}

/// What `boot` says of its clock when that shows `now`.
fn read_in(boot: &Boot, now: Moment) -> Reading {
    let clock = SimulatedClock::starting_at(start());
    clock.advance(now.monotonic().since_origin());
    clock.set_civil(now.civil());
    boot.clock.read(&clock.clock())
}

fn ends_at_reading(mut claim: Claim, reading: Duration) -> Claim {
    claim.hold.as_mut().unwrap().ends = MonotonicTime::from_origin(reading);
    claim
}

/// The boot clock of the run before may have been far ahead of this one or far behind.
#[test]
fn a_time_of_another_run_ends_no_claim_and_no_lost_time_is_taken_off_it() {
    let now = shows(10 * MINUTE, Duration::ZERO);
    for ends in [Duration::ZERO, 10 * MINUTE, Duration::MAX] {
        let before = ends_at_reading(claim(1), ends);
        let mut held = resumed(before.clone(), None, &waiting(), now);
        assert!(held.is_undecided());
        assert!(!held.expire(now), "{ends:?}");
        assert_eq!(held.shorten(5 * MINUTE, now.monotonic()), []);
        let expected = Claim {
            state: ClaimState::Unconfirmed,
            ..before
        };
        assert_eq!(held.claim, expected);
        assert_eq!(held.claim.time_left(&held.boot, now.monotonic()), None);
    }
}

/// The later claim is of this run, and the one before it is not. Each has what is right for it.
#[test]
fn lost_time_comes_off_the_claim_of_this_run_and_not_off_the_undecided_one_before_it() {
    let second = waiting();
    let now = shows(10 * MINUTE, Duration::ZERO);
    let earlier = resumed(claim(1), None, &second, now).claim;
    let mut later = ends_at_reading(claim(2), 30 * MINUTE);
    later.hold.as_mut().unwrap().boot = second.id.clone();
    let mut held = Held::new(later, Some(earlier.clone()), second.id);
    assert!(held.is_undecided());
    let changed = held.shorten(5 * MINUTE, now.monotonic());
    assert_eq!(changed, from_ref(&held.claim));
    let left = held.claim.time_left(&held.boot, now.monotonic());
    assert_eq!(left, Some(15 * MINUTE));
    assert_eq!(held.earlier.as_ref(), Some(&earlier));
    // The time of the claim itself is known, so it ends by that.
    assert!(held.expire(shows(25 * MINUTE, Duration::ZERO)));
}

#[test]
fn what_was_read_in_the_slot_during_the_wait_stays_known_when_the_claim_is_judged() {
    let now = after(20 * MINUTE);
    let held = resumed(in_force(1, 21.0).claim, None, &waiting(), now);
    let shadowed = levels(&[(5, Some(1.0)), (SLOT, Some(21.0))]);
    let (held, _) = held.looked(&shadowed, now);
    let mut held = held.unwrap();
    let state = ClaimState::Shadowed { by: 5 };
    assert!(held.is_undecided() && held.claim.state == state);
    let changed = held.judge(read_in(&boot("second", true), now));
    assert_eq!(changed, from_ref(&held.claim));
    assert_eq!(held.claim.state, state);
    let left = held.claim.time_left(&held.boot, now.monotonic());
    assert_eq!(left, Some(20 * MINUTE));
    // It is decided once.
    let later = after(25 * MINUTE);
    assert_eq!(held.judge(read_in(&boot("second", false), later)), []);
}

/// It is in the ledger as over, and comes back if the later one never landed. So it is judged and stored like that.
#[test]
fn the_claim_before_is_judged_with_the_one_in_its_place_and_its_end_is_stored_once() {
    let now = after(20 * MINUTE);
    let mut earlier = in_force(1, 18.0).claim;
    let mut later = claim(2);
    later.replaces = Some(earlier.id);
    earlier = replaced(&earlier, &later);
    let id = earlier.id;
    let undecided = resumed(later, Some(earlier), &waiting(), now);

    let mut held = undecided.clone();
    let changed = held.judge(read_in(&boot("second", true), now));
    let states: Vec<_> = changed.iter().map(|claim| claim.state).collect();
    let over = ClaimState::Over(EndCause::Replaced);
    assert_eq!(states, [ClaimState::Unconfirmed, over]);
    for claim in &changed {
        let hold = claim.hold.as_ref().unwrap();
        assert_eq!(
            (&hold.boot, hold.ends),
            (&held.boot, after(40 * MINUTE).monotonic())
        );
    }
    assert!(!held.is_undecided());
    // Its end is new to the ledger when somebody decides it now.
    let (_, row) = held.end_earlier(id, person(), None, now).unwrap();
    assert_eq!(row.unwrap().ending.unwrap().cause, EndCause::Released);

    let mut held = undecided;
    let changed = held.judge(read_in(&boot("second", false), now));
    let causes = changed
        .iter()
        .map(|claim| claim.ending.as_ref().unwrap().cause);
    assert_eq!(causes.collect::<Vec<_>>(), [EndCause::Restarted; 2]);
    assert!(!held.is_undecided());
    let (_, row) = held.end_earlier(id, person(), None, now).unwrap();
    assert_eq!(row, None);
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(1024) })]

    /// Whether the node waits or not changes only when a claim is judged: the same reading gives the same answer. And it
    /// never gives more time than the claim had at the beginning. Times in seconds.
    #[test]
    fn a_claim_that_waited_is_judged_like_one_that_a_start_judges_at_once(
        starts in 0..10_000_u64,
        waits in 0..200_u64,
        civil in 0..10_000_u64,
        is_trusted in any::<bool>(),
        has_civil_end in any::<bool>(),
        ends in 0..100_000_u64,
    ) {
        let seconds = Duration::from_secs;
        let mut before = ends_at_reading(claim(1), seconds(ends));
        if !has_civil_end {
            before.hold.as_mut().unwrap().ends_at = None;
        }
        let second = boot("second", is_trusted);
        let now = shows(seconds(starts + waits), seconds(civil));
        let at_once = resumed(before.clone(), None, &second, now);
        let mut waited = resumed(before, None, &waiting(), shows(seconds(starts), Duration::ZERO));
        prop_assert!(waited.is_undecided() && !at_once.is_undecided());
        let changed = waited.judge(read_in(&second, now));
        prop_assert_eq!(&changed, from_ref(&waited.claim));
        prop_assert_eq!(&waited.claim, &at_once.claim);
        let left = waited.claim.time_left(&second.id, now.monotonic()).unwrap();
        prop_assert!(left <= 30 * MINUTE);
    }
}
