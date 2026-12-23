//! Random traces, against a model of what the rule and the host promise together.

use std::time::Duration;

use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::text::FieldText;
use kelva_runtime::frame::{Answer, Frame, NotEvaluated};
use proptest::collection::vec;
use proptest::prelude::*;

use crate::support::{COMMAND, Fan, PERIOD, RESTARTED, STALE_AFTER, STATUS, is_on};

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
    command: Device,
    status: Device,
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
        4 => 0..=1250_u64,
        1 => 1251..5000_u64,
    ];
    let stretch = (device(), device(), missed, late_by, 1..8_usize).prop_map(
        |(command, status, missed, late_by, frames)| {
            let then = Event {
                command,
                status,
                missed: 0,
                late_by: Duration::ZERO,
            };
            let mut events = vec![then; frames];
            events[0].missed = missed;
            events[0].late_by = Duration::from_millis(late_by);
            events
        },
    );
    vec(stretch, 1..30).prop_map(|stretches| stretches.concat())
}

/// Runs the events and gives each with the instant of its frame, in periods, and the frame.
fn run(events: &[Event]) -> Vec<(Event, u32, Frame)> {
    let fault = DeviceFlags {
        fault: true,
        ..DeviceFlags::default()
    };
    let mut fan = Fan::new();
    let mut instant = 0;
    let mut records = Vec::new();
    for &event in events {
        instant += event.missed;
        fan.clock.advance(PERIOD * event.missed + event.late_by);
        for (input, device) in [(COMMAND, event.command), (STATUS, event.status)] {
            match device {
                Device::Says(on) => fan.take(input, on),
                Device::SaysWithFault(on) => {
                    fan.answer(input, Ok(Value::Boolean(on)), Some(fault));
                }
                Device::CannotRead => fan.answer(input, Err(FieldText::new("device busy")), None),
                Device::IsSilent => {}
            }
        }
        records.push((event, instant, fan.step().unwrap()));
        fan.clock.advance(PERIOD - event.late_by);
        instant += 1;
    }
    records
}

/// What is known of one point: when its last sample came, and its value if that may be used.
#[derive(Default)]
struct Known(Option<(Duration, Option<bool>)>);

impl Known {
    /// The value for a frame at `now`, after the device did this.
    fn after(&mut self, device: Device, now: Duration) -> Option<bool> {
        match device {
            Device::Says(on) => self.0 = Some((now, Some(on))),
            Device::SaysWithFault(_) | Device::CannotRead => self.0 = Some((now, None)),
            Device::IsSilent => {}
        }
        let (came, value) = self.0?;
        value.filter(|_| now - came < STALE_AFTER)
    }
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// An answer rests on four frames in a row, each on usable values, none missed or late, and none after a silence of
    /// an input that was longer than its stale-after. It is a fault exactly when all four show the same mismatch. In
    /// every other case there is no answer.
    #[test]
    fn an_answer_rests_on_an_unbroken_run_of_the_last_15_s(events in events()) {
        let (mut command, mut status) = (Known::default(), Known::default());
        // The mismatch, if any, that each frame since the last break has seen.
        let mut unbroken: Vec<Option<&str>> = Vec::new();
        let mut last_on_time = None;
        // For each input the instant of the frame since the last break that first used the sample it has, and that sample.
        let mut used = [None; 2];
        for (event, instant, frame) in run(&events) {
            let now = PERIOD * instant + event.late_by;
            let values = (command.after(event.command, now), status.after(event.status, now));
            let came = [&command, &status].map(|known| known.0.map(|(came, _)| came));
            let follows = last_on_time.is_some_and(|last| last + 1 == instant);
            let is_late = event.late_by > PERIOD / 4;
            last_on_time = (!is_late).then_some(instant);
            let (Some(command), Some(status)) = values else {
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
            let is_too_long = |(first, _)| PERIOD * (instant - first) > STALE_AFTER;
            let was_silent = used.iter().flatten().copied().any(is_too_long);
            if !follows || is_late || was_silent {
                unbroken.clear();
            }
            for (used, came) in used.iter_mut().zip(came) {
                if unbroken.is_empty() || used.is_none_or(|(_, last)| Some(last) != came) {
                    *used = came.map(|came| (instant, came));
                }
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
        let records = || -> Vec<Frame> { run(&events).into_iter().map(|(.., frame)| frame).collect() };
        let (first, second) = (records(), records());
        prop_assert_eq!(&first, &second);
        // The text tells apart what compares as equal, such as 0.0 and -0.0.
        prop_assert_eq!(format!("{first:?}"), format!("{second:?}"));
    }
}
