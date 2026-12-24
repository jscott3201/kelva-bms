//! Rules whose inputs have a new reading less often than they run. One has three inputs that report by change of value, so
//! that no frame is ever on a new reading of each: no rule of the library that this host runs has more than two.

use kelva_base::clock::SimulatedClock;
use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;

use super::*;
use crate::binding::InputBinding;
use crate::tests::made_up_rule::{load, program_on, read, start as start_of_the_clock};

const MINUTE: Duration = Duration::from_secs(60);

const INPUTS: [&str; 3] = ["outside", "return", "mixed"];

/// It reports a mixed air that has been warmer than both others for a quarter of an hour, and runs once a minute.
fn bound(latest: &LatestValues) -> BoundRule {
    let blocks = [
        ("above_outside", "Reals.Greater", &[][..]),
        ("above_return", "Reals.Greater", &[]),
        ("both", "Logical.And", &[]),
        ("held", "Logical.TrueDelay", &[("delayTime", 900.0)]),
    ];
    let wires = [
        ("mixed", "above_outside.u1"),
        ("outside", "above_outside.u2"),
        ("mixed", "above_return.u1"),
        ("return", "above_return.u2"),
        ("above_outside.y", "both.u1"),
        ("above_return.y", "both.u2"),
        ("both.y", "held.u"),
        ("held.y", "yFault"),
    ];
    let card = "---
severity: 3
params:
  proof_time:
    default: 900.0
    unit: s
    cxf: held.delayTime
---
";
    let graph = program_on(&INPUTS, &blocks, &wires);
    let rule = load(&graph, r#"{"clock": {"step_s": 60}}"#, card, &[]).unwrap();
    let bindings = INPUTS.iter().zip(0..);
    let bindings = bindings.map(|(input, place)| InputBinding::new(*input, point_of(place)));
    rule.bind(bindings, latest).unwrap()
}

fn point_of(input: u8) -> PointId {
    PointId::mint(start_of_the_clock(), [input; 10]).unwrap()
}

/// The rule on three points that are stale after 20 minutes, and the clock.
struct MixingBox {
    clock: SimulatedClock,
    intake: Intake,
    latest: LatestValues,
    book: OrderBook,
    instance: Instance,
}

impl MixingBox {
    /// Its first frame is due now, and its engine is not made yet.
    fn new() -> Self {
        let clock = SimulatedClock::starting_at(start_of_the_clock());
        let points = [0, 1, 2].map(|input| Point {
            id: point_of(input),
            name: FieldText::new(INPUTS[usize::from(input)]),
            accepts: Accepts::Number {
                unit: None,
                range: None,
            },
            stale_after: MINUTE * 20,
            enabled: true,
        });
        let intake = Intake::new(points, clock.clock(), 1).unwrap();
        let latest = intake.latest_values();
        let book = OrderBook::default();
        let instance = Instance::start_due_in(&book, bound(&latest), clock.clock().now());
        Self {
            clock,
            intake,
            latest,
            book,
            instance,
        }
    }

    fn take(&self, input: u8) {
        let observation = Observation {
            value: Ok(Value::Number(20.0)),
            flags: None,
            via: Via::Notification,
            arrived: self.clock.clock().now(),
        };
        self.intake.take(point_of(input), observation).unwrap();
    }

    fn frame(&mut self) -> Frame {
        let now = || read(&self.clock);
        self.instance.step(now, &self.latest).unwrap()
    }

    /// Lets the minute after a frame pass. Ten seconds into it the inputs report whose turn it is: each of them every 15
    /// minutes, and five minutes after the one before it. `comes` says whether the report of an input is there.
    fn pass(&self, minute: u64, comes: impl Fn(u8) -> bool) {
        let ten_seconds = Duration::from_secs(10);
        self.clock.advance(ten_seconds);
        for (input, first) in [(0, 0), (1, 5), (2, 10)] {
            if minute % 15 == first && comes(input) {
                self.take(input);
            }
        }
        self.clock.advance(MINUTE - ten_seconds);
    }
}

/// The frame is this one of a run that began because of `cause`, and nothing was lost before it.
#[track_caller]
fn assert_goes_on(frame: &Frame, run: u64, number: u64, cause: RunStart) {
    let place = (frame.run.number, frame.number, frame.run.cause);
    assert_eq!((place, frame.continuous), ((run, number, cause), true));
    let answer = match number {
        0..15 => Answer::NotEvaluated(NotEvaluated::Restarted),
        _ => Answer::Clear,
    };
    assert_eq!(frame.answer, answer);
}

/// In each row one frame is missed. In all but the first an input is stale after that, because one reading of it never
/// came.
#[test]
fn after_a_missed_frame_a_run_begins_at_the_first_on_which_all_three_are_current_and_goes_on() {
    // The input, the minute of the frame that is missed, and that of the first one of the next run.
    for (silent, missed, begins, cause) in [
        (None, 47, 48, RunStart::FrameMissed),
        (Some(0), 50, 61, RunStart::InputsBack),
        (Some(1), 55, 66, RunStart::InputsBack),
        (Some(2), 60, 71, RunStart::InputsBack),
    ] {
        let mut mixing_box = MixingBox::new();
        mixing_box.book.work_off();
        (0..3).for_each(|input| mixing_box.take(input));
        for minute in 0..6 * 60_u64 {
            if minute < missed {
                assert_goes_on(&mixing_box.frame(), 1, minute, RunStart::Load);
            } else if minute >= begins {
                assert_goes_on(&mixing_box.frame(), 2, minute - begins, cause);
            } else if minute > missed {
                let waits = mixing_box.frame().answer;
                let is_held = matches!(waits, Answer::NotEvaluated(NotEvaluated::InputHeld(_)));
                assert!(is_held, "{silent:?}, {minute}");
            }
            mixing_box.pass(minute, |input| {
                silent != Some(input) || minute != 45 + 5 * u64::from(input)
            });
        }
    }
}

/// A silence counts from the first frame of a run at the earliest, and not from when the instance or its engine was there.
/// Each row: the frame before which the engine is made, the first one that anybody runs, and the first one with an engine
/// and a reading. The input may be silent for 15 s, and its first reading comes after 100 s.
#[test]
fn after_a_long_time_without_a_reading_one_run_begins_with_the_first_and_goes_on() {
    for (made, first, begins) in [(0, 0, 21), (18, 0, 21), (30, 0, 30), (0, 21, 21)] {
        let table = Table::new();
        let book = OrderBook::default();
        let mut instance = start_in(&book, &table);
        for due in 0..60_u64 {
            if due == made {
                book.work_off();
            }
            if due >= first {
                let frame = instance.step(|| table.reads(), &table.latest).unwrap();
                let row = format!("{made}, {first}: {due}");
                if due < begins {
                    assert!(frame.outputs.is_empty(), "{row}");
                } else {
                    let place = (frame.run.number, frame.number, frame.continuous);
                    assert_eq!(place, (2, due - begins, true), "{row}");
                    assert_ne!(frame.run.cause, RunStart::InputGap, "{row}");
                }
            }
            // Every other frame is on a new reading.
            let a_second = Duration::from_secs(1);
            table.clock.advance(a_second);
            if due >= 20 && due % 2 == 0 {
                table.take(HIGH, None);
            }
            table.clock.advance(PERIOD - a_second);
        }
    }
}

/// The same for three inputs that may be silent for 20 minutes. The times are in minutes.
#[test]
fn after_hours_without_a_reading_one_run_begins_with_the_last_of_the_three_and_goes_on() {
    for (made, first, begins) in [(0, 0, 191), (185, 0, 191), (200, 0, 200), (0, 191, 191)] {
        let mut mixing_box = MixingBox::new();
        for minute in 0..9 * 60_u64 {
            if minute == made {
                mixing_box.book.work_off();
            }
            if minute >= first {
                let frame = mixing_box.frame();
                if minute < begins {
                    assert!(frame.outputs.is_empty(), "{minute}");
                } else {
                    let (run, number, cause) = (2, minute - begins, frame.run.cause);
                    assert_ne!(cause, RunStart::InputGap);
                    assert_goes_on(&frame, run, number, cause);
                }
            }
            // The first one comes at 3 hours.
            mixing_box.pass(minute, |_| minute >= 180);
        }
    }
}
