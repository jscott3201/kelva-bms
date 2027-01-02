//! A real rule that is stopped after a frame and asked about again, against a model that knows the true times.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use kelva_base::id::{EquipmentId, PointId};
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Value, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::TestRunner;

use super::*;
use crate::binding::InputBinding;
use crate::instance::Instance;
use crate::offset::Offset;
use crate::rule::FaultRule;
use crate::snapshot::{InstanceName, ThisStart};
use crate::tests::made_up_rule::{MIXED_AIR, mixed_air, with_a_basis};

/// Of each input its age limit, and how much of that its reading had left in the last frame.
type Inputs = [(Duration, Duration); 3];

/// The rule for each period.
static RULES: LazyLock<BTreeMap<u64, FaultRule>> = LazyLock::new(|| {
    let periods = Period::FOR_FAULT_RULES.iter();
    periods.map(|&period| (period, mixed_air(period))).collect()
});

const fn micros(count: u64) -> Duration {
    Duration::from_micros(count)
}

/// Runs one frame of a rule with this period on such readings, stops the rule after it, and gives what the next start finds.
/// The clock goes on from there. It has to be a new one.
fn stopped(period: u64, inputs: Inputs, was_trusted: bool, clock: &SimulatedClock) -> LastFrame {
    let trust = if was_trusted {
        SimulatedTrust::trusted()
    } else {
        SimulatedTrust::untrusted()
    };
    let place = [0, 1, 2];
    let point = |input: usize| PointId::mint(UNIX_EPOCH, [input as u8; 10]).unwrap();
    let points = place.map(|input| Point {
        id: point(input),
        name: FieldText::new(MIXED_AIR[input]),
        accepts: Accepts::Number {
            unit: None,
            unit_is_stated: false,
            range: None,
        },
        stale_after: inputs[input].0,
        enabled: true,
    });
    let intake = Intake::new(points, clock.clock(), 1).unwrap();
    let latest = intake.latest_values();
    let bindings = place.map(|input| InputBinding::new(MIXED_AIR[input], point(input)));
    let rule = with_a_basis(RULES[&period].bind(bindings, &latest).unwrap());

    let since_start = || clock.clock().now().monotonic().since_origin();
    let mut oldest_first = place.map(|input| (inputs[input].0 - inputs[input].1, input));
    oldest_first.sort_by_key(|(age, _)| Reverse(*age));
    for (age, input) in oldest_first {
        clock.advance(HOUR - age - since_start());
        let observation = Observation {
            value: Ok(Value::Number(20.0)),
            unit_stated: false,
            flags: None,
            via: Via::Poll,
            arrived: clock.clock().now(),
        };
        intake.take(point(input), observation).unwrap();
    }
    clock.advance(HOUR - since_start());
    let now = clock.clock().now();
    let mut instance = Instance::start_due(rule.clone(), now);
    let reads = || trust.trust().read(&clock.clock());
    let frame = instance.step(reads, &latest).unwrap();
    assert!(!frame.outputs.is_empty(), "{:?}", frame.answer);

    let start = |number| ThisStart {
        number,
        boot: BootId::new("one").unwrap(),
        build: "0.1.0".to_owned(),
    };
    let snapshot = instance.capture(&start(1), || clock.clock().now()).unwrap();
    let offset = Offset::due_at(now.monotonic(), rule.grid.period());
    let equipment = EquipmentId::mint(UNIX_EPOCH, [1; 10]).unwrap();
    let name = InstanceName::with(&rule, equipment, offset);
    snapshot
        .passes(&name, &start(2))
        .unwrap()
        .last_frame()
        .clone()
}

fn silence_left(period: u64, inputs: Inputs) -> Option<Duration> {
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    stopped(period, inputs, true, &clock).silence_left
}

/// The limits and what is left are in seconds, and the rule runs once a minute.
#[test]
fn the_silence_that_is_left_is_the_least_over_the_inputs_that_may_be_silent_for_longer_than_a_period()
 {
    for (inputs, least) in [
        ([(900, 900), (600, 100), (300, 200)], Some(100)),
        ([(300, 200), (900, 900), (600, 100)], Some(100)),
        // Each frame asks for a new reading of an input that is stale after a period, or sooner.
        ([(60, 1), (600, 100), (59, 2)], Some(100)),
        ([(61, 1), (600, 100), (60, 60)], Some(1)),
        ([(60, 1), (30, 20), (60, 60)], None),
        // No node file gives such a limit. What is stored is what the next start can read.
        ([(1200, 1200), (1200, 1100), (60, 1)], Some(900)),
    ] {
        let of = inputs.map(|(limit, left)| (seconds(limit), seconds(left)));
        assert_eq!(silence_left(60, of), least.map(seconds), "{inputs:?}");
    }
}

/// What happens from the last frame to the question, in microseconds.
#[derive(Clone, Copy, Debug)]
struct Case {
    class: RestartClass,
    period: u64,
    inputs: Inputs,
    has_rebooted: bool,
    trusted: (bool, bool),
    /// The true time that has passed. In the same boot the clock did not count two parts of it: one that is confirmed, and
    /// one that nobody has told of.
    passed: i64,
    confirmed: i64,
    not_told: i64,
    /// How far somebody has set the time of day ahead of the true one since then.
    set_by: i64,
    /// Below zero for a frame that is late.
    due_in: i64,
}

const TWO_SECONDS: i64 = 2_000_000;

fn case() -> impl Strategy<Value = Case> {
    let classes = prop_oneof![
        8 => Just(RestartClass::DelayAndWindow),
        1 => Just(RestartClass::Daily),
        1 => Just(RestartClass::Counter),
    ];
    let rule = (classes, select(Period::FOR_FAULT_RULES.to_vec()));
    let a_little = || -2..3_i64;
    // Mostly none, and often about as much as counts.
    let step = move || {
        prop_oneof![
            10 => Just(0),
            1 => a_little().prop_map(|more| TWO_SECONDS + more),
            1 => 0..2 * TWO_SECONDS,
        ]
    };
    let trusted = prop::bool::weighted(0.95);
    rule.prop_flat_map(move |(class, period)| {
        let whole = period as i64 * 1_000_000;
        let limit = prop_oneof![
            a_little().prop_map(move |more| whole + more),
            whole..1_200_000_000,
        ];
        let left = prop_oneof![1 => 1..2 * whole, 2 => whole..2 * whole];
        let input = (limit, left).prop_map(|(limit, left)| (limit, left.min(limit)));
        let inputs = [input.clone(), input.clone(), input];
        // The gap that it is about: at one of the limits, or anywhere.
        let gap = (any::<Index>(), a_little(), 0..2 * whole);
        let due_in = prop_oneof![2 => Just(0), 2 => 0..whole, 2 => -whole / 4..0, 1 => -whole..0];
        let clocks = (any::<bool>(), trusted, trusted);
        let lost = (step(), step(), (step(), any::<bool>()));
        (inputs, gap, due_in, clocks, lost).prop_map(
            move |(inputs, gap, due_in, clocks, (confirmed, not_told, (set, is_back)))| {
                let limits = [
                    whole / 4 * 3,
                    whole,
                    whole / 4 * 5,
                    inputs[0].1,
                    inputs[1].1,
                    inputs[2].1,
                    // After such a one the next instant is inside the limit.
                    whole / 4,
                    gap.2 / 8,
                    gap.2,
                ];
                let gap = (gap.0.get(&limits) + gap.1).max(0);
                let due_in = due_in.min(gap);
                let has_rebooted = clocks.0;
                let confirmed = confirmed.min(gap - due_in.max(0));
                let not_told = if has_rebooted { 0 } else { not_told };
                Case {
                    class,
                    period,
                    inputs: inputs.map(|(limit, left)| (micros(limit as u64), micros(left as u64))),
                    has_rebooted,
                    trusted: (clocks.1, clocks.2),
                    passed: gap - due_in.max(0) + not_told,
                    confirmed,
                    not_told,
                    set_by: if is_back { -set } else { set },
                    due_in,
                }
            },
        )
    })
}

impl Case {
    fn decides(&self) -> (Decision, MonotonicTime) {
        let clock = SimulatedClock::starting_at(UNIX_EPOCH + HOUR * 24);
        let last = stopped(self.period, self.inputs, self.trusted.0, &clock);
        let time = |micros: i64| Duration::from_micros(micros.try_into().unwrap());
        let civil = clock.clock().now().civil() + time(self.passed);
        let civil = if self.set_by < 0 {
            civil - time(-self.set_by)
        } else {
            civil + time(self.set_by)
        };
        let (boot, on_boot_clock) = if self.has_rebooted {
            ("two", HOUR)
        } else {
            let counted = self.passed - self.confirmed - self.not_told;
            ("one", HOUR + time(counted))
        };
        let now = reading(on_boot_clock, civil, self.trusted.1);
        let due = if self.due_in < 0 {
            on_boot_clock - time(-self.due_in)
        } else {
            on_boot_clock + time(self.due_in)
        };
        let due = MonotonicTime::from_origin(due);
        let next = NextFrame {
            period: Period::for_fault_rule(self.period as f64).unwrap(),
            due,
            boot: &BootId::new(boot).unwrap(),
            now,
            lost: LostTime {
                confirmed: time(self.confirmed),
                possible: Duration::ZERO,
            },
        };
        (decide(self.class, Ok(&last), &next), due)
    }

    /// The instants that are left out and the gap to the next one, when the rule goes on.
    fn goes_on(&self) -> Option<(u32, i64)> {
        let measured = if self.has_rebooted {
            let is_measured = self.trusted == (true, true) && self.passed + self.set_by >= 0;
            is_measured.then_some(self.passed + self.set_by)?
        } else {
            let is_seen = self.not_told + self.set_by > TWO_SECONDS;
            (!is_seen).then_some(self.passed - self.not_told)?
        };
        let whole = self.period as i64 * 1_000_000;
        let instant = |left_out: u32| measured + self.due_in + i64::from(left_out) * whole;
        let left_out = (0..).find(|left_out| instant(*left_out) * 4 >= whole * 3)?;
        let gap = instant(left_out).max(measured);
        let is_silent = |(limit, left): &(Duration, Duration)| {
            limit.as_micros() as i64 > whole && gap > left.as_micros() as i64
        };
        let is_too_long = gap * 4 > whole * 5 || self.inputs.iter().any(is_silent);
        (self.class == RestartClass::DelayAndWindow && !is_too_long).then_some((left_out, gap))
    }
}

#[test]
fn a_rule_goes_on_exactly_when_its_class_and_a_measured_gap_allow_it_and_no_input_was_silent_for_too_long()
 {
    let config = ProptestConfig {
        cases: 1500,
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    // How many went on, how many of them after an instant that was left out, and how many started fresh.
    let seen = [const { Cell::new(0_u32) }; 3];
    let result = TestRunner::new(config).run(&case(), |case| {
        let count = |which: usize| seen[which].set(seen[which].get() + 1);
        let (decision, due) = case.decides();
        let expected = case.goes_on();
        let Decision::Restored { gap, at } = decision else {
            prop_assert_eq!(expected, None, "{:?}", decision);
            count(2);
            return Ok(());
        };
        let whole = seconds(case.period);
        let went_on = expected.map(|(left_out, gap)| {
            count(usize::from(left_out > 0));
            (due.saturating_add(whole * left_out), micros(gap as u64))
        });
        prop_assert_eq!(went_on, Some((at, gap)));

        // The same without the model, for clocks that nobody has set.
        prop_assert_eq!(case.class, RestartClass::DelayAndWindow);
        prop_assert!(gap <= whole * 5 / 4, "{:?}", gap);
        if case.set_by == 0 {
            // A loss of up to 2 s that nobody has told of cannot be seen.
            let true_gap = gap + micros(case.not_told as u64);
            prop_assert!(case.not_told <= TWO_SECONDS);
            for (limit, left) in case.inputs {
                let apart = limit - left + true_gap;
                let unseen = micros(case.not_told as u64);
                prop_assert!(limit <= whole || apart <= limit + unseen, "{:?}", apart);
            }
        }
        Ok(())
    });
    if let Err(failure) = result {
        panic!("{failure}");
    }
    // About 230, 80 and 1190.
    let seen = seen.map(Cell::into_inner);
    assert!(seen.iter().all(|count| *count > 30), "{seen:?}");
}
