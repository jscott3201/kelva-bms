//! The input gate: what holds a frame, what passes with a mark, and what the record says of it.

use kelva_base::digest::Digest;
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::author::Author;
use kelva_runtime::binding::{DeviceFault, InputBinding, OutOfService};
use kelva_runtime::frame::{Answer, Frame, HoldCause, InputRecord, RunStart};
use kelva_runtime::instance::InstanceState;

use crate::support::{COMMAND, Fan, PERIOD, RESTARTED, STALE_AFTER, STATUS, held, point, warming};

/// Makes the status unusable, with the cause that the frame gives and the quality that it records.
type Unusable = (fn(&Fan), HoldCause, Quality);

/// Every way in which the status can become unusable.
const UNUSABLE: &[Unusable] = &[
    (
        |fan| fan.clock.advance(STALE_AFTER),
        HoldCause::Stale,
        Quality::Stale,
    ),
    (
        |fan| {
            fan.answer(STATUS, Err(FieldText::new("device busy")), None);
        },
        HoldCause::Bad,
        Quality::Bad,
    ),
    (
        // A number is not a status.
        |fan| fan.answer(STATUS, Ok(Value::Number(1.0)), None),
        HoldCause::Bad,
        Quality::Bad,
    ),
    (
        |fan| {
            let reason = FieldText::new("no answer");
            let down = fan.intake.mark_down(point(STATUS), reason, fan.now());
            down.unwrap();
        },
        HoldCause::Down,
        Quality::Down,
    ),
    (
        |fan| fan.set_enabled(STATUS, false),
        HoldCause::Disabled,
        Quality::Disabled,
    ),
];

/// What the frame saw of `input`.
fn seen<'a>(frame: &'a Frame, input: &str) -> &'a InputRecord {
    let mut inputs = frame.inputs.iter();
    inputs.find(|record| &*record.name == input).unwrap()
}

/// Why there is no answer, in words.
fn words(frame: &Frame) -> String {
    match &frame.answer {
        Answer::NotEvaluated(reason) => reason.to_string(),
        answer => panic!("{answer:?}"),
    }
}

#[test]
fn an_unusable_input_holds_a_running_rule_with_its_own_reason_and_never_clears() {
    for &(breaks, cause, quality) in UNUSABLE {
        let mut fan = Fan::new();
        fan.until_clear();
        fan.take(STATUS, true);
        fan.step().unwrap();
        fan.clock.advance(PERIOD);
        breaks(&fan);
        fan.take(COMMAND, true);

        let frame = fan.frame_as_is();
        assert_eq!(frame.answer, held(STATUS, cause));
        assert_eq!(frame.outputs, []);
        assert!(!frame.continuous);
        let status = seen(&frame, STATUS);
        // The last good value is not put in the place of the missing one, nor shown as if it was.
        assert_eq!((&status.value, status.quality), (&None, Some(quality)));
        let command = seen(&frame, COMMAND);
        assert_eq!(command.value, Some(Value::Boolean(true)));
        assert_eq!(command.quality, Some(Quality::Ok));

        // Once the status is back the rule needs its whole window again.
        fan.set_enabled(STATUS, true);
        fan.until_clear();
    }
}

#[test]
fn an_input_that_was_never_ok_keeps_the_rule_warming_with_its_own_reason() {
    let never_read: Unusable = (|_| {}, HoldCause::NeverRead, Quality::NeverRead);
    for (breaks, cause, quality) in UNUSABLE.iter().copied().chain([never_read]) {
        let mut fan = Fan::new();
        if cause == HoldCause::Stale {
            // It went stale before any frame saw it.
            fan.take(STATUS, true);
        }
        breaks(&fan);
        fan.take(COMMAND, true);
        let frame = fan.frame_as_is();
        assert_eq!(frame.answer, warming(STATUS, cause, false));
        assert_eq!(frame.outputs, []);
        assert_eq!(seen(&frame, STATUS).quality, Some(quality));
    }
}

#[test]
fn warming_ends_when_every_input_has_been_ok_once() {
    let mut fan = Fan::new();
    let for_the_status = warming(STATUS, HoldCause::NeverRead, false);
    assert_eq!(fan.instance.state(), InstanceState::Loading);
    assert_eq!(fan.frame_as_is().answer, for_the_status);
    assert_eq!(fan.instance.state(), InstanceState::Warming);

    // The status has been ok once, and is lost again while the command has not come yet.
    fan.take(STATUS, true);
    let for_the_command = warming(COMMAND, HoldCause::NeverRead, false);
    assert_eq!(fan.frame_as_is().answer, for_the_command);
    fan.set_enabled(STATUS, false);
    assert_eq!(fan.frame_as_is().answer, for_the_command);
    assert_eq!(fan.instance.state(), InstanceState::Warming);

    // Both have been ok once, though never in the same frame. From now on it is a hold.
    fan.take(COMMAND, true);
    assert_eq!(fan.frame_as_is().answer, held(STATUS, HoldCause::Disabled));
    assert_eq!(fan.instance.state(), InstanceState::Holding);

    fan.set_enabled(STATUS, true);
    let first = fan.frame(true, true);
    assert_eq!((first.number, first.run.cause), (0, RunStart::InputsBack));
    assert_eq!(first.answer, RESTARTED);
    assert_eq!(fan.instance.state(), InstanceState::Running);
}

#[test]
fn warming_for_five_minutes_is_reported_as_unable_to_start_and_goes_on() {
    let mut fan = Fan::new();
    for number in 0..70 {
        let overdue = number >= 60;
        let frame = fan.frame_as_is();
        let waiting = warming(STATUS, HoldCause::NeverRead, overdue);
        assert_eq!(frame.answer, waiting, "{number}");
        let words = words(&frame);
        assert_eq!(words.contains("unable to start"), overdue, "{words}");
    }
    fan.until_clear();
}

#[test]
fn when_both_inputs_are_held_the_first_of_the_program_is_the_reason() {
    let mut fan = Fan::new();
    fan.until_clear();
    for input in [COMMAND, STATUS] {
        fan.set_enabled(input, false);
    }
    let frame = fan.frame_as_is();
    assert_eq!(frame.answer, held(STATUS, HoldCause::Disabled));
    for input in [COMMAND, STATUS] {
        assert_eq!(seen(&frame, input).quality, Some(Quality::Disabled));
    }
}

#[test]
fn an_input_that_needs_a_younger_value_than_its_point_promises_holds_earlier() {
    let mut fan = Fan::with_status_bound(|binding| InputBinding {
        max_age: Some(PERIOD),
        ..binding
    });
    fan.until_clear();
    // No new status comes. The value is 5 s old, and the point is not stale before 15 s.
    fan.take(COMMAND, true);
    let frame = fan.frame_as_is();
    assert_eq!(frame.answer, held(STATUS, HoldCause::TooOld));
    assert_eq!(seen(&frame, STATUS).quality, Some(Quality::Ok));
}

const NONE_SET: DeviceFlags = DeviceFlags {
    in_alarm: false,
    fault: false,
    overridden: false,
    out_of_service: false,
};
const FAULT: DeviceFlags = DeviceFlags {
    fault: true,
    ..NONE_SET
};
const OUT_OF_SERVICE: DeviceFlags = DeviceFlags {
    out_of_service: true,
    ..NONE_SET
};

/// The frame of a rule whose answer was clear, in which the status comes with these flags.
fn with_flags(fan: &mut Fan, flags: Option<DeviceFlags>) -> Frame {
    fan.until_clear();
    fan.take(COMMAND, true);
    fan.answer(STATUS, Ok(Value::Boolean(true)), flags);
    let frame = fan.frame_as_is();
    // Whatever becomes of the frame, the record has the value, its quality and its flags. A flag does
    // not change the quality.
    let status = seen(&frame, STATUS);
    assert_eq!(status.value, Some(Value::Boolean(true)));
    assert_eq!(status.quality, Some(Quality::Ok));
    assert_eq!(status.flags, flags);
    frame
}

#[test]
fn a_fault_that_the_device_reports_holds_the_frame() {
    let frame = with_flags(&mut Fan::new(), Some(FAULT));
    assert_eq!(frame.answer, held(STATUS, HoldCause::DeviceFault));
    assert_eq!(
        words(&frame),
        "input held: Fan_On_Off_Status__Supply_Fan: device reports fault"
    );
}

/// Who approved the passes of these tests.
fn file() -> Author {
    Author::NodeFile(Digest::of(b"a node file"))
}

#[test]
fn a_fault_that_the_device_reports_passes_when_the_binding_says_so_with_a_reason() {
    let mut fan = Fan::with_status_bound(|binding| InputBinding {
        device_fault: DeviceFault::Pass {
            reason: FieldText::new("this rule judges the sensor"),
            approved_by: file(),
        },
        ..binding
    });
    let frame = with_flags(&mut fan, Some(FAULT));
    assert_eq!(frame.answer, Answer::Clear);
    assert!(frame.continuous && !frame.out_of_service_input);
}

#[test]
fn an_input_out_of_service_passes_and_marks_the_frame() {
    let mut fan = Fan::new();
    let frame = with_flags(&mut fan, Some(OUT_OF_SERVICE));
    assert_eq!(frame.answer, Answer::Clear);
    assert!(frame.continuous && frame.out_of_service_input);

    // The mark is the frame's own. The next one, on a value in service, has none.
    assert!(!fan.frame(true, true).out_of_service_input);
}

#[test]
fn a_fault_answer_keeps_the_mark_of_an_input_out_of_service() {
    let mut fan = Fan::new();
    let mut frames = Vec::new();
    for _ in 0..4 {
        fan.take(COMMAND, true);
        fan.answer(STATUS, Ok(Value::Boolean(false)), Some(OUT_OF_SERVICE));
        frames.push(fan.frame_as_is());
    }
    assert_eq!(frames[3].answer, Answer::Fault);
    assert!(frames.iter().all(|frame| frame.out_of_service_input));
}

#[test]
fn an_input_out_of_service_holds_the_frame_when_the_binding_says_so() {
    let mut fan = Fan::with_status_bound(|binding| InputBinding {
        out_of_service: OutOfService::Hold,
        ..binding
    });
    let frame = with_flags(&mut fan, Some(OUT_OF_SERVICE));
    assert_eq!(frame.answer, held(STATUS, HoldCause::OutOfService));
    // The program did not run on it.
    assert!(!frame.out_of_service_input);
}

#[test]
fn an_overridden_or_alarmed_status_runs_the_frame_and_its_flags_reach_the_record() {
    let overridden = DeviceFlags {
        overridden: true,
        ..NONE_SET
    };
    let in_alarm = DeviceFlags {
        in_alarm: true,
        ..NONE_SET
    };
    for flags in [overridden, in_alarm] {
        let frame = with_flags(&mut Fan::new(), Some(flags));
        assert_eq!(frame.answer, Answer::Clear);
        assert!(frame.continuous && !frame.out_of_service_input);
    }
}

#[test]
fn of_every_combination_of_flags_only_fault_and_out_of_service_decide_as_the_binding_says() {
    let on = |bits: u8, flag: u8| bits & (1 << flag) != 0;
    for (bits, settings) in (0..16).flat_map(|bits| (0..4).map(move |settings| (bits, settings))) {
        let flags = DeviceFlags {
            in_alarm: on(bits, 0),
            fault: on(bits, 1),
            overridden: on(bits, 2),
            out_of_service: on(bits, 3),
        };
        let (fault_passes, out_of_service_holds) = (on(settings, 0), on(settings, 1));
        let mut fan = Fan::with_status_bound(|binding| InputBinding {
            device_fault: if fault_passes {
                DeviceFault::Pass {
                    reason: FieldText::new("this rule judges the sensor"),
                    approved_by: file(),
                }
            } else {
                DeviceFault::Hold
            },
            out_of_service: if out_of_service_holds {
                OutOfService::Hold
            } else {
                OutOfService::Pass
            },
            ..binding
        });
        let frame = with_flags(&mut fan, Some(flags));

        // When both hold the frame, the fault is the reason.
        let expected = if flags.fault && !fault_passes {
            held(STATUS, HoldCause::DeviceFault)
        } else if flags.out_of_service && out_of_service_holds {
            held(STATUS, HoldCause::OutOfService)
        } else {
            Answer::Clear
        };
        let case = format!("{flags:?}, {fault_passes}, {out_of_service_holds}");
        let ran = expected == Answer::Clear;
        assert_eq!(frame.answer, expected, "{case}");
        assert_eq!(
            (frame.continuous, frame.outputs.len()),
            (ran, if ran { 3 } else { 0 })
        );
        assert_eq!(
            frame.out_of_service_input,
            ran && flags.out_of_service,
            "{case}"
        );
    }
}

#[test]
fn a_device_that_says_nothing_reports_no_fault_and_the_record_says_that_it_said_nothing() {
    let silent = with_flags(&mut Fan::new(), None);
    assert_eq!(silent.answer, Answer::Clear);
    let all_well = with_flags(&mut Fan::new(), Some(NONE_SET));
    assert_eq!(all_well.answer, Answer::Clear);
    assert_ne!(seen(&silent, STATUS).flags, seen(&all_well, STATUS).flags);
}
