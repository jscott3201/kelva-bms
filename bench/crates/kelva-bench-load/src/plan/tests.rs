//! That a plan follows from the seed, the device and the class alone, and that its rates are those of the mix.

use std::collections::HashSet;
use std::time::Duration;

use super::{Change, Draws, Plan, mixed};
use crate::mix::{Mix, Value};

const HOUR: Duration = Duration::from_secs(3600);
const HOURS: usize = 24;
const DEVICES: u32 = 20;

fn first(count: usize, seed: u32, device: u32) -> Vec<Change> {
    let mix = Mix::shipped().unwrap();
    Plan::new(&mix, seed, device).take(count).collect()
}

/// The greatest distance from `expected` that a count of independent changes has in all but two of a million cases.
///
/// Bernstein's inequality for a Poisson count: P(|X - m| >= t) <= 2 exp(-t² / (2 (m + t / 3))), solved for t with
/// 2 / 1,000,000 on the left. Nothing in it was fitted to a run.
fn far(expected: f64) -> f64 {
    let limit = 1e6_f64.ln();
    limit / 3.0 + (limit * limit / 9.0 + 2.0 * limit * expected).sqrt()
}

/// The changes of a day, for each device, each point in the order of the mix and each hour.
fn day(mix: &Mix, seed: u32) -> Vec<Vec<[u64; HOURS]>> {
    let of_device = |device| {
        let mut counts = vec![[0; HOURS]; 50];
        let plan = Plan::new(mix, seed, device);
        // About 37,000 are due. The limit ends the test when the times do not go on.
        for change in plan
            .take(100_000)
            .take_while(|change| change.at < HOUR * HOURS as u32)
        {
            let before = mix.classes()[..change.class].iter().map(|it| it.points);
            let point = before.sum::<u32>() + change.point;
            let hour = change.at.as_secs() / HOUR.as_secs();
            counts[point as usize][hour as usize] += 1;
        }
        counts
    };
    (0..DEVICES).map(of_device).collect()
}

#[test]
fn over_a_day_every_class_changes_as_often_as_the_mix_says_in_each_hour_device_and_point() {
    let mix = Mix::shipped().unwrap();
    let day = day(&mix, 7);
    let holds = |count: u64, expected: f64, what: &str| {
        let off = (count as f64 - expected).abs();
        assert!(
            off < far(expected),
            "{what}: {count}, and the mix says {expected}"
        );
    };
    let (mut point, mut spread, mut points) = (0, 0.0, 0.0);
    for class in mix.classes() {
        let (name, of_device) = (&class.name, class.points);
        let own = point..point + of_device as usize;
        point = own.end;
        let an_hour = 3600.0 / f64::from(class.change_every_seconds);
        let a_day = an_hour * HOURS as f64;
        for hour in 0..HOURS {
            let all = day.iter().flat_map(|device| &device[own.clone()]);
            let expected = an_hour * f64::from(DEVICES * of_device);
            holds(
                all.map(|it| it[hour]).sum(),
                expected,
                &format!("{name}, hour {hour}"),
            );
        }
        for (number, device) in day.iter().enumerate() {
            let each: Vec<u64> = device[own.clone()]
                .iter()
                .map(|it| it.iter().sum())
                .collect();
            let what = format!("{name} of device {number}");
            holds(each.iter().sum(), a_day * f64::from(of_device), &what);
            for count in each {
                holds(count, a_day, &format!("a point of {what}"));
                spread += (count as f64 - a_day).powi(2) / a_day;
                points += 1.0;
            }
        }
    }
    // Changes at random times give counts whose variance is their mean, so each point adds 1 with a variance of 2 and
    // a little. Changes at set times would add next to nothing, and those that come in swarms far more.
    assert_eq!(points, 1000.0);
    assert!(
        (spread - points).abs() < 5.0 * (2.0 * points + points / 48.0).sqrt(),
        "{spread}"
    );
}

#[test]
fn the_order_in_which_devices_are_asked_changes_nothing() {
    let alone: Vec<_> = (0..DEVICES).map(|device| first(200, 7, device)).collect();
    let mut backwards: Vec<_> = (0..DEVICES)
        .rev()
        .map(|device| first(200, 7, device))
        .collect();
    backwards.reverse();
    assert_eq!(alone, backwards);

    let mix = Mix::shipped().unwrap();
    let mut plans: Vec<_> = (0..DEVICES)
        .map(|device| Plan::new(&mix, 7, device))
        .collect();
    let mut in_turn = vec![Vec::new(); plans.len()];
    for _ in 0..200 {
        for (plan, changes) in plans.iter_mut().zip(&mut in_turn) {
            changes.extend(plan.next());
        }
    }
    assert_eq!(alone, in_turn);
}

#[test]
fn another_seed_or_device_shares_no_time_and_another_class_moves_nothing() {
    let times = |changes: &[Change]| changes.iter().map(|it| it.at).collect::<HashSet<_>>();
    let here = first(500, 7, 3);
    assert!(here.is_sorted_by_key(|change| change.at));
    for (seed, device) in [(8, 3), (7, 4), (3, 7), (0, 0), (u32::MAX, u32::MAX)] {
        let there = first(500, seed, device);
        assert!(
            times(&here).intersection(&times(&there)).count() < 3,
            "{seed} {device}"
        );
    }

    // One more temperature leaves the changes of every other point as they were.
    let more = include_str!("../../mix.json").replace("\"points\": 16", "\"points\": 17");
    let more = Mix::read(more.as_bytes()).unwrap();
    let of_the_rest = |mix: &Mix| {
        let rest = Plan::new(mix, 7, 3).filter(|it| it.class != 0 || it.point < 16);
        rest.take(500).collect::<Vec<_>>()
    };
    assert_eq!(of_the_rest(&more), of_the_rest(&Mix::shipped().unwrap()));
}

/// The smallest ranges have both of their ends at every second change.
#[test]
fn every_change_moves_its_point_by_the_cov_increment_or_to_another_state() {
    let rows = [
        ("analog-input", "15", "30", "0.2"),
        ("analog-input", "-3", "-2", "0.7"),
        ("binary-input", "0", "1", "1"),
        ("multi-state-input", "1", "2", "1"),
        ("multi-state-input", "1", "4", "1"),
        ("accumulator", "4294967", "4294970", "3"),
        // Rises past what 32 bits hold.
        ("accumulator", "0", "1000000000", "1000000000"),
    ];
    let classes = rows.iter().enumerate().map(|(place, (object, low, high, change))| {
        format!(
            r#"{{"name": "c{place}", "points": 2, "object": "{object}", "change_every_seconds": 1, "low": {low},
            "high": {high}, "change": {change}, "read_by": "cov", "read_every_seconds": 1}}"#
        )
    });
    let classes: Vec<_> = classes.collect();
    let mix = Mix::read(format!(r#"{{"classes": [{}]}}"#, classes.join(",")).as_bytes()).unwrap();
    let mut plan = Plan::new(&mix, 7, 0);
    let mut now: Vec<_> = plan.values().collect();
    let mut seen = HashSet::new();
    for _ in 0..12_000 {
        let change = plan.next().unwrap();
        let point = change.class * 2 + change.point as usize;
        let class = &mix.classes()[change.class];
        match (now[point].2, change.value) {
            (Value::Analog(old), Value::Analog(new)) => {
                assert!((new - old).abs() >= class.cov_increment(), "{old} to {new}");
                assert!((-3.0..=30.0).contains(&new));
            }
            (Value::Binary(old), Value::Binary(new)) => assert_ne!(old, new),
            (Value::State(old), Value::State(new)) => {
                assert_eq!(old.abs_diff(new), 1);
                assert!((1..=4).contains(&new));
                seen.insert((change.class, new));
            }
            (Value::Total(old), Value::Total(new)) => {
                assert_eq!(new, old + rows[change.class].3.parse::<u64>().unwrap());
            }
            other => panic!("{other:?}"),
        }
        now[point].2 = change.value;
        assert_eq!(plan.values().nth(point), Some(now[point]));
    }
    assert_eq!(seen.len(), 2 + 4, "every state comes up");
}

#[test]
fn the_changes_due_by_a_time_are_counted_with_the_one_at_that_time() {
    let mix = Mix::shipped().unwrap();
    let changes = first(100, 7, 3);
    assert!(changes.is_sorted_by(|one, next| one.at < next.at));
    let due = |until| Plan::new(&mix, 7, 3).due_by(until).iter().sum::<u64>();
    let last = changes[99].at;
    assert_eq!((due(last), due(last - Duration::from_micros(1))), (100, 99));
    let first_of_class = |class| changes.iter().filter(|it| it.class == class).count() as u64;
    let each: Vec<_> = (0..5).map(first_of_class).collect();
    assert_eq!(Plan::new(&mix, 7, 3).due_by(last), each);
    assert_eq!(Plan::new(&mix, 7, 3).due_by(Duration::ZERO), [0; 5]);
}

/// Every machine makes the same changes. The digest was worked out a second time by a program in another language, with
/// exact fractions, from what this module says about itself.
#[test]
fn the_plan_is_the_same_on_every_machine() {
    // The numbers that the published SplitMix64 gives for this seed.
    let mut draws = Draws(1_234_567);
    let published = [
        6_457_827_717_110_365_317,
        3_203_168_211_198_807_973,
        9_817_491_932_198_370_423,
    ];
    assert_eq!([draws.draw(), draws.draw(), draws.draw()], published);

    let digest = first(5000, 7, 3).iter().fold(0, |digest, change| {
        let value = match change.value {
            Value::Analog(value) => u64::from(value.to_bits()),
            Value::Binary(value) => u64::from(value),
            Value::State(value) => u64::from(value),
            Value::Total(value) => value,
        };
        let place = (change.class as u64) << 32 | u64::from(change.point);
        [change.at.as_micros() as u64, place, value]
            .iter()
            .fold(digest, |digest, it| mixed(digest ^ it))
    });
    assert_eq!(digest, 2_203_428_012_712_968_133);
}
