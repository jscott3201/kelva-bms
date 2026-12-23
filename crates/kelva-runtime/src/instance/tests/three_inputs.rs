//! A rule with three inputs that report by change of value, so that no frame is ever on a new reading of each. No rule of
//! the library that this host runs has more than two inputs.

use kelva_points::point::{Accepts, Point};
use kelva_points::sample::{Observation, Via};
use kelva_points::table::Intake;
use kelva_points::text::FieldText;

use super::*;
use crate::binding::InputBinding;
use crate::tests::made_up_rule::{load, program_on, start as start_of_the_clock};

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

/// Each input has a reading every 15 minutes, five minutes after the one before it, and is stale after 20. In each row one
/// frame is missed. In all but the first an input is stale after that, because one reading of it never came.
#[test]
fn after_a_missed_frame_a_run_begins_at_the_first_on_which_all_three_are_current_and_goes_on() {
    // The input, the minute of the frame that is missed, and that of the first one of the next run.
    for (silent, missed, begins, cause) in [
        (None, 47, 48, RunStart::FrameMissed),
        (Some(0), 50, 61, RunStart::InputsBack),
        (Some(1), 55, 66, RunStart::InputsBack),
        (Some(2), 60, 71, RunStart::InputsBack),
    ] {
        let clock = kelva_base::clock::SimulatedClock::starting_at(start_of_the_clock());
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
        let mut instance = Instance::start_due(bound(&latest), clock.clock().now());
        let take = |input| {
            let observation = Observation {
                value: Ok(Value::Number(20.0)),
                flags: None,
                via: Via::Notification,
                arrived: clock.clock().now(),
            };
            intake.take(point_of(input), observation).unwrap();
        };
        (0..3).for_each(take);
        for minute in 0..6 * 60_u64 {
            if minute != missed {
                let frame = instance.step(|| clock.clock().now(), &latest).unwrap();
                let row = format!("{silent:?}, {minute}");
                let (number, run) = match minute.checked_sub(begins) {
                    None => (minute, (1, RunStart::Load)),
                    Some(number) => (number, (2, cause)),
                };
                if (missed..begins).contains(&minute) {
                    let is_held = matches!(
                        frame.answer,
                        Answer::NotEvaluated(NotEvaluated::InputHeld(_))
                    );
                    assert!(is_held, "{row}");
                } else {
                    let of_the_run = (frame.run.number, frame.run.cause);
                    assert_eq!((frame.number, of_the_run), (number, run), "{row}");
                    let answer = match number {
                        0..15 => Answer::NotEvaluated(NotEvaluated::Restarted),
                        _ => Answer::Clear,
                    };
                    assert_eq!(frame.answer, answer, "{row}");
                }
            }
            // Ten seconds after a frame.
            clock.advance(Duration::from_secs(10));
            for (input, first) in [(0, 0), (1, 5), (2, 10)] {
                let never_came = silent == Some(input) && minute == first + 45;
                if minute % 15 == first && !never_came {
                    take(input);
                }
            }
            clock.advance(MINUTE - Duration::from_secs(10));
        }
    }
}
