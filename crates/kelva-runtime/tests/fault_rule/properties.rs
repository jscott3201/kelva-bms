//! Random traces, against a model of what the rule and the host promise together.

use std::time::Duration;

use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::text::FieldText;
use kelva_runtime::frame::{Answer, Frame, NotEvaluated};
use proptest::collection::vec;
use proptest::prelude::*;

use crate::support::{COMMAND, Fan, ON_TIME, PERIOD, RESTARTED, STALE_AFTER, STATUS, TICK, is_on};

/// What a device does for one of its points before a frame.
#[derive(Clone, Copy, Debug)]
enum Device {
    Says(bool),
    SaysWithFault(bool),
    CannotRead,
    IsSilent,
}

/// What happens up to one frame.
#[derive(Clone, Copy, Debug)]
struct Event {
    /// What the device does for the command, and for the status.
    devices: [Device; 2],
    /// How long before the frame it does each of the two. When that is before the frame before it, it is just after that.
    before: [Duration; 2],
    missed: u32,
    late_by: Duration,
}

fn device() -> impl Strategy<Value = Device> {
    prop_oneof![
        20 => any::<bool>().prop_map(Device::Says),
        1 => any::<bool>().prop_map(Device::SaysWithFault),
        1 => Just(Device::CannotRead),
        4 => Just(Device::IsSilent),
    ]
}

/// Stretches of a few frames with the same inputs, so that faults have time to show.
fn events() -> impl Strategy<Value = Vec<Event>> {
    let missed = prop_oneof![20 => Just(0), 1 => 1..12_u32];
    let late_by = prop_oneof![
        20 => Just(0),
        4 => 0..=ON_TIME,
        1 => ON_TIME + 1..4 * ON_TIME,
    ];
    let before = prop::array::uniform2((0..=5 * ON_TIME).prop_map(|ticks| TICK * ticks));
    let devices = prop::array::uniform2(device());
    let stretch = (devices, missed, late_by, vec(before, 1..8)).prop_map(
        |(devices, missed, late_by, before)| {
            let mut events: Vec<_> = before
                .into_iter()
                .map(|before| Event {
                    devices,
                    before,
                    missed: 0,
                    late_by: Duration::ZERO,
                })
                .collect();
            events[0].missed = missed;
            events[0].late_by = TICK * late_by;
            events
        },
    );
    vec(stretch, 1..30).prop_map(|stretches| stretches.concat())
}

/// One frame of a trace. The times are since the first frame was due.
struct Ran {
    event: Event,
    /// The instant of the frame, in periods.
    instant: u32,
    /// When the frame ran.
    now: Duration,
    /// When the device did what it does, for each of the two points.
    came: [Duration; 2],
    frame: Frame,
}

/// Runs the events, one frame for each.
fn run(events: &[Event]) -> Vec<Ran> {
    let fault = DeviceFlags {
        fault: true,
        ..DeviceFlags::default()
    };
    let mut fan = Fan::new();
    let mut instant = 0;
    let mut last = Duration::ZERO;
    let mut records = Vec::new();
    for &event in events {
        instant += event.missed;
        let now = PERIOD * instant + event.late_by;
        let came = event
            .before
            .map(|before| now.saturating_sub(before).max(last));
        let mut in_order = [0, 1];
        in_order.sort_by_key(|point| came[*point]);
        for point in in_order {
            fan.clock.advance(came[point] - last);
            last = came[point];
            let input = [COMMAND, STATUS][point];
            match event.devices[point] {
                Device::Says(on) => fan.take(input, on),
                Device::SaysWithFault(on) => {
                    fan.answer(input, Ok(Value::Boolean(on)), Some(fault));
                }
                Device::CannotRead => fan.answer(input, Err(FieldText::new("device busy")), None),
                Device::IsSilent => {}
            }
        }
        fan.clock.advance(now - last);
        last = now;
        records.push(Ran {
            event,
            instant,
            now,
            came,
            frame: fan.step().unwrap(),
        });
        instant += 1;
    }
    records
}

/// What is known of one point.
#[derive(Default)]
struct Known {
    /// How many samples of it came.
    samples: u32,
    /// When the last one came, and its value if that may be used.
    last: Option<(Duration, Option<bool>)>,
    /// The sample that the run used last, by its number, and the time that counts for it.
    used: Option<(u32, Duration)>,
}

impl Known {
    /// The value for a frame at `now`, after the device did this at `came`.
    fn after(&mut self, device: Device, came: Duration, now: Duration) -> Option<bool> {
        let value = match device {
            Device::Says(on) => Some(on),
            Device::SaysWithFault(_) | Device::CannotRead => None,
            Device::IsSilent => {
                let (came, value) = self.last?;
                return value.filter(|_| now - came < STALE_AFTER);
            }
        };
        self.samples += 1;
        self.last = Some((came, value));
        value
    }

    /// The time that counts for the sample of a frame, which is told the time `told`: when it came, or the time of the
    /// first frame that uses it when that is earlier.
    fn counts_at(&self, told: Duration) -> Option<Duration> {
        let of_this_one = self.used.filter(|(used, _)| *used == self.samples);
        let first_use = || Some(self.last?.0.min(told));
        of_this_one.map(|(_, at)| at).or_else(first_use)
    }

    /// Whether the input was silent for longer than it may, between the sample that the run used last and this one or
    /// since this one.
    fn was_silent(&self, told: Duration) -> bool {
        let is_too_long = |from: Duration, to: Duration| to - from > STALE_AFTER;
        self.used
            .zip(self.counts_at(told))
            .is_some_and(|((_, last), at)| is_too_long(last, at) || is_too_long(at, told))
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// An answer rests on four frames in a row, each on usable values, none missed or late, and none after a silence of
    /// an input that was longer than its stale-after. It is a fault exactly when all four show the same mismatch. In
    /// every other case there is no answer.
    #[test]
    fn an_answer_rests_on_an_unbroken_run_of_the_last_15_s(events in events()) {
        let mut known = [Known::default(), Known::default()];
        // The mismatch, if any, that each frame since the last break has seen.
        let mut unbroken: Vec<Option<&str>> = Vec::new();
        let mut last_on_time = None;
        for Ran { event, instant, now, came, frame } in run(&events) {
            let mut values = [None; 2];
            for (point, known) in known.iter_mut().enumerate() {
                values[point] = known.after(event.devices[point], came[point], now);
            }
            let follows = last_on_time.is_some_and(|last| last + 1 == instant);
            let is_late = event.late_by > PERIOD / 4;
            last_on_time = (!is_late).then_some(instant);
            let [Some(command), Some(status)] = values else {
                unbroken.clear();
                prop_assert!(
                    matches!(
                        frame.answer,
                        Answer::NotEvaluated(NotEvaluated::InputHeld(_) | NotEvaluated::NotRunning(_))
                    ),
                    "{frame:?}"
                );
                prop_assert!(frame.outputs.is_empty());
                continue;
            };
            // A late frame is told when it ran, and every other one the time of its instant.
            let told = if is_late { now } else { PERIOD * instant };
            let was_silent = !unbroken.is_empty() && known.iter().any(|known| known.was_silent(told));
            if !follows || is_late || was_silent {
                unbroken.clear();
            }
            for known in &mut known {
                if unbroken.is_empty() {
                    // Nothing is known from the run before.
                    known.used = None;
                }
                known.used = known.counts_at(told).map(|at| (known.samples, at));
            }
            unbroken.push(match (command, status) {
                (true, false) => Some("yFailToStart"),
                (false, true) => Some("yUnexpectedRun"),
                _ => None,
            });
            let window = unbroken.last_chunk::<4>();
            let proven = window.and_then(|seen| seen[0].filter(|_| seen.iter().all(|it| *it == seen[0])));
            let expected = match (window, proven) {
                (None, _) => RESTARTED,
                (_, Some(_)) => Answer::Fault,
                (_, None) => Answer::Clear,
            };
            prop_assert_eq!(&frame.answer, &expected, "{:?}", frame);
            let number = unbroken.len() as u32 - 1;
            prop_assert_eq!(frame.number, u64::from(number));
            let engine_time = if is_late { event.late_by } else { PERIOD * number };
            prop_assert_eq!(frame.engine_time, engine_time);
            prop_assert_eq!(frame.continuous, !is_late);
            for output in ["yFailToStart", "yUnexpectedRun"] {
                prop_assert_eq!(is_on(&frame, output), proven == Some(output), "{:?}", frame);
            }
        }
    }

    /// The same trace gives the same records, down to the last bit of every number.
    #[test]
    fn the_same_trace_run_twice_gives_the_same_records(events in events()) {
        let records = || -> Vec<Frame> { run(&events).into_iter().map(|ran| ran.frame).collect() };
        let (first, second) = (records(), records());
        prop_assert_eq!(&first, &second);
        // The text tells apart what compares as equal, such as 0.0 and -0.0.
        prop_assert_eq!(format!("{first:?}"), format!("{second:?}"));
    }
}
