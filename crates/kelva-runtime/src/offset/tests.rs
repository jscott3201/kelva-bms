//! That instances are spread, that each keeps its place, and where its first instant is.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::time::UNIX_EPOCH;

use proptest::prelude::*;

use super::*;

const MS: Duration = Duration::from_millis(1);
const NANO: Duration = Duration::from_nanos(1);

fn period(seconds: u64) -> Period {
    Period::for_fault_rule(seconds as f64).unwrap()
}

/// A piece of equipment that was put into the site model `number` milliseconds after the first. The ids of a whole
/// site can be as much alike as these are.
fn equipment(number: u64) -> EquipmentId {
    EquipmentId::mint(UNIX_EPOCH + Duration::from_millis(number), [1; 10]).unwrap()
}

fn at(since_boot: Duration) -> MonotonicTime {
    MonotonicTime::from_origin(since_boot)
}

/// The offset of so many milliseconds.
fn offset(millis: u64, seconds: u64) -> Offset {
    Offset::due_at(at(Duration::from_millis(millis)), period(seconds))
}

/// Gives 40 rules on 25 pieces of equipment an offset each, and says how many of the thousand are in the fullest
/// tenth of the period.
fn in_the_fullest_tenth(period: Period, offset: impl Fn(&str, EquipmentId) -> Duration) -> usize {
    let mut tenths = [0; 10];
    for rule in 1..=40 {
        for number in 0..25 {
            let offset = offset(&format!("AHU-{rule:04}"), equipment(number));
            let tenth = offset.as_nanos() * 10 / Duration::from_secs(period.seconds()).as_nanos();
            tenths[usize::try_from(tenth).unwrap()] += 1;
        }
    }
    tenths.into_iter().max().unwrap()
}

/// With an even spread each tenth has about 100 of them.
#[test]
fn a_thousand_instances_are_spread_over_each_period_and_a_poor_hash_would_not_spread_them() {
    const MOST: usize = 150;
    for &seconds in Period::FOR_FAULT_RULES {
        let period = period(seconds);
        let fullest = in_the_fullest_tenth(period, |rule, equipment| {
            Offset::of(rule, equipment, period).as_duration()
        });
        assert!(fullest <= MOST, "{fullest} in a tenth of {seconds} s");

        // The sum of the characters.
        let poor = in_the_fullest_tenth(period, |rule, equipment| {
            let text = format!("{rule}\n{equipment}");
            let sum: u64 = text.bytes().map(u64::from).sum();
            MS * u32::try_from(sum % (seconds * 1000)).unwrap()
        });
        assert!(
            poor > MOST,
            "only {poor} in a tenth of {seconds} s, by a sum"
        );
    }
}

/// The figures come from another program: the first 8 bytes of the SHA-256 of the two ids with a line break
/// between them, as a number, and what is left of it after whole periods. When this test fails, the instances of
/// every site would change their places with this build.
#[test]
fn an_offset_is_the_same_in_every_start_and_every_build() {
    let equipment: EquipmentId = "eq_0000000000040g2081040g2081".parse().unwrap();
    for (seconds, millis) in [(5, 1_813), (300, 136_813)] {
        let offset = Offset::of("AHU-0039", equipment, period(seconds));
        assert_eq!(offset.as_duration(), MS * millis);
    }
}

#[test]
fn another_rule_and_another_piece_of_equipment_have_offsets_of_their_own() {
    let of = |rule, number| Offset::of(rule, equipment(number), period(300));
    assert_ne!(of("AHU-0039", 1), of("AHU-0040", 1));
    assert_ne!(of("AHU-0039", 1), of("AHU-0039", 2));
    assert_eq!(of("AHU-0039", 1), of("AHU-0039", 1));
}

#[test]
fn the_first_instant_is_the_next_one_of_the_offset_and_now_when_it_is_one() {
    let s = Duration::from_secs;
    let year = s(366 * 86_400);
    for (millis, seconds, now, wait) in [
        // On the instant, a nanosecond after it and a nanosecond before it.
        (1_813, 5, s(5) + MS * 1_813, Duration::ZERO),
        (1_813, 5, s(5) + MS * 1_813 + NANO, s(5) - NANO),
        (1_813, 5, s(5) + MS * 1_813 - NANO, NANO),
        // An offset of zero.
        (0, 5, s(10), Duration::ZERO),
        (0, 5, s(10) + NANO, s(5) - NANO),
        // The machine has just started, before and after the first instant of its clock.
        (0, 300, Duration::ZERO, Duration::ZERO),
        (299_999, 300, Duration::ZERO, MS * 299_999),
        (7, 300, NANO, MS * 7 - NANO),
        (7, 300, MS * 8, s(300) - MS),
        // The shortest period.
        (999, 1, MS * 1_999, Duration::ZERO),
        (999, 1, MS * 1_999 + NANO, s(1) - NANO),
        (0, 1, MS * 1_999, MS),
        // A machine that runs for ten years.
        (1, 300, year * 10, MS),
    ] {
        let first = offset(millis, seconds).first_instant(at(now));
        let expected = at(now + wait);
        assert_eq!(first, expected, "{millis} ms in {seconds} s, at {now:?}");
    }
}

/// No clock gets there, but nothing may panic on a scan thread.
#[test]
fn at_the_end_of_the_clock_the_first_instant_is_the_end() {
    let end = at(Duration::MAX);
    assert_eq!(offset(1_813, 5).first_instant(end), end);
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn whenever_an_instance_starts_its_instants_are_the_same(
        seconds in prop::sample::select(Period::FOR_FAULT_RULES),
        millis in 0..300_000_u64,
        since_boot in 0..1_000_000_000_000_000_000_u64,
    ) {
        let (offset, now) = (offset(millis, seconds), Duration::from_nanos(since_boot));
        let first = offset.first_instant(at(now)).since_origin();
        let period = Duration::from_secs(seconds);
        prop_assert!(first >= now && first - now < period);
        prop_assert_eq!(first.as_nanos() % period.as_nanos(), offset.as_duration().as_nanos());
        prop_assert!(offset.as_duration() < period);
    }
}
