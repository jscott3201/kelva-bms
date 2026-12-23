//! Which frames become events, and what is in them.

use std::time::Duration;

use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::frame::{Answer, HoldCause, InputRecord, Output, RunStart};
use rusqlite::Connection;
use rusqlite::types::Value as Cell;

use crate::fan::{
    COMMAND, Fan, Folder, PERIOD, RESTARTED, STATUS, equipment, held, rule, start, warming,
};
use crate::support::{answers, events_of, record};

const FAULT: DeviceFlags = DeviceFlags {
    in_alarm: false,
    fault: true,
    overridden: false,
    out_of_service: false,
};

const OUT_OF_SERVICE: DeviceFlags = DeviceFlags {
    in_alarm: true,
    fault: false,
    overridden: true,
    out_of_service: true,
};

fn output(name: &str, on: bool) -> Output {
    Output {
        name: name.into(),
        value: Value::Boolean(on),
    }
}

#[test]
fn a_fan_that_trips_and_clears_gives_each_change_once_and_in_order() {
    let mut fan = Fan::new();
    let frames = fan.trip_and_clear();
    let events = events_of(&frames, fan.clock());
    assert_eq!(
        answers(&events),
        [
            warming(STATUS, HoldCause::NeverRead),
            RESTARTED,
            Answer::Clear,
            Answer::Fault,
            Answer::Clear,
        ]
    );

    let at = |seconds| Duration::from_secs(seconds);
    let times: Vec<_> = events
        .iter()
        .map(|event| (event.run.number, event.frame, event.engine_time, event.due))
        .collect();
    assert_eq!(
        times,
        [
            (1, 0, at(0), at(0)),
            (2, 0, at(0), at(5)),
            (2, 3, at(15), at(20)),
            // Told to run from 25 s on.
            (2, 7, at(35), at(40)),
            (2, 9, at(45), at(50)),
        ]
    );
    for event in &events {
        assert_eq!(event.read_at, start() + event.due);
        assert_eq!(event.subject.rule, "AHU-0039");
        assert_eq!(&event.subject.program, rule().identity());
        assert_eq!((event.session, event.lost), (1, Default::default()));
    }

    let fault = &events[3];
    assert!(fault.continuous && !fault.out_of_service_input);
    let mut outputs = fault.outputs.clone();
    outputs.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(
        outputs,
        [
            output("yFailToStart", true),
            output("yFault", true),
            output("yUnexpectedRun", false),
        ]
    );
    for (input, on) in [(COMMAND, true), (STATUS, false)] {
        let expected = InputRecord {
            name: input.into(),
            value: Some(Value::Boolean(on)),
            quality: Some(Quality::Ok),
            flags: None,
        };
        assert!(fault.inputs.contains(&expected), "{:?}", fault.inputs);
    }
}

#[test]
fn a_rule_that_stays_clear_for_a_day_is_one_event() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    frames.extend(fan.frames(4000, false, false));
    frames.extend(fan.frames(900, true, true));
    assert_eq!(events_of(&frames, fan.clock()).len(), 3);
}

#[test]
fn an_input_that_is_held_is_an_event_with_its_cause_and_so_is_the_fresh_run_after_it() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    // The sensor breaks, and then its device stops answering.
    for _ in 0..3 {
        fan.take(STATUS, false, Some(FAULT));
        frames.push(fan.frame_with_status_as_is(false));
    }
    let reason = FieldText::new("no answer");
    let now = fan.clock().now();
    let status = crate::fan::point(STATUS);
    fan.intake.mark_down(status, reason, now).unwrap();
    frames.extend([
        fan.frame_with_status_as_is(false),
        fan.frame_with_status_as_is(false),
    ]);
    frames.extend(fan.frames(6, false, false));

    let events = events_of(&frames, fan.clock());
    assert_eq!(
        answers(&events[2..]),
        [
            Answer::Clear,
            held(STATUS, HoldCause::DeviceFault),
            held(STATUS, HoldCause::Down),
            RESTARTED,
            Answer::Clear,
        ]
    );
    // What the device said is there, with the value that did not go into the program.
    let broken = &events[3];
    let status = broken.inputs.iter().find(|input| &*input.name == STATUS);
    let expected = InputRecord {
        name: STATUS.into(),
        value: Some(Value::Boolean(false)),
        quality: Some(Quality::Ok),
        flags: Some(FAULT),
    };
    assert_eq!(status, Some(&expected));
    assert_eq!((&broken.outputs[..], broken.continuous), (&[][..], false));
    assert_eq!(events[4].inputs.len(), 2);

    let restarted = &events[5];
    assert_eq!(restarted.run.cause, RunStart::InputsBack);
    assert_eq!((restarted.run.number, restarted.frame), (3, 0));
    assert_eq!(restarted.run.origin, restarted.due);
}

#[test]
fn a_fresh_run_while_the_rule_is_still_restarted_is_an_event_with_its_cause() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    // One frame is missed, and one frame later another.
    for _ in 0..2 {
        fan.clock.advance(PERIOD);
        frames.extend(fan.frames(2, false, false));
    }
    // One frame is late, so it runs by itself and the next one starts fresh as well. One is missed after it.
    fan.clock.advance(PERIOD / 2);
    frames.push(fan.frame(false, false));
    fan.clock.advance(PERIOD / 2);
    frames.extend(fan.frames(4, false, false));
    // Another is late, and none is missed after it. So it is the late one that the next starts fresh for.
    fan.clock.advance(PERIOD / 2);
    fan.take(COMMAND, false, None);
    fan.take(STATUS, false, None);
    frames.extend(fan.instance.step(|| fan.clock.clock().now(), &fan.latest));
    fan.clock.advance(PERIOD / 2);
    frames.extend(fan.frames(4, false, false));

    let events = events_of(&frames, fan.clock());
    let runs: Vec<_> = events[2..]
        .iter()
        .map(|event| (event.answer.clone(), event.run.number, event.run.cause))
        .collect();
    let missed = RunStart::FrameMissed;
    let late = RunStart::FrameLate;
    assert_eq!(
        runs,
        [
            (Answer::Clear, 2, RunStart::InputsBack),
            (RESTARTED, 3, missed),
            (RESTARTED, 4, missed),
            (RESTARTED, 5, late),
            (RESTARTED, 6, missed),
            (Answer::Clear, 6, missed),
            (RESTARTED, 7, late),
            (RESTARTED, 8, late),
            (Answer::Clear, 8, late),
        ]
    );
    // The late frame was told when it really ran.
    assert_eq!(events[5].engine_time, PERIOD / 2);
    // A frame that was missed is none that was lost on the way here.
    assert!(events.iter().all(|event| event.lost.frames == 0));
}

#[test]
fn a_fault_found_on_a_value_that_is_out_of_service_keeps_the_mark() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    for _ in 0..5 {
        fan.take(STATUS, false, Some(OUT_OF_SERVICE));
        frames.push(fan.frame_with_status_as_is(true));
    }
    let events = events_of(&frames, fan.clock());
    let fault = events.last().unwrap();
    assert_eq!(fault.answer, Answer::Fault);
    assert!(fault.out_of_service_input);
    let status = fault.inputs.iter().find(|input| &*input.name == STATUS);
    assert_eq!(status.unwrap().flags, Some(OUT_OF_SERVICE));
    assert_eq!(status.unwrap().quality, Some(Quality::Ok));
    // The frame that became clear had measured values.
    assert!(!events[2].out_of_service_input);
}

/// A value that was set by hand can make a fault go away, or hold it.
#[test]
fn an_answer_that_begins_or_ends_to_rest_on_an_out_of_service_value_is_an_event() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    for _ in 0..3 {
        fan.take(STATUS, false, Some(OUT_OF_SERVICE));
        frames.push(fan.frame_with_status_as_is(false));
    }
    frames.extend(fan.frames(3, false, false));
    let events = events_of(&frames, fan.clock());
    let told: Vec<_> = events[2..]
        .iter()
        .map(|event| {
            let mark = event.out_of_service_input;
            (event.answer.clone(), mark, event.run.number, event.frame)
        })
        .collect();
    assert_eq!(
        told,
        [
            (Answer::Clear, false, 2, 3),
            (Answer::Clear, true, 2, 4),
            (Answer::Clear, false, 2, 7),
        ]
    );
}

#[test]
fn setting_the_clock_back_moves_the_label_and_not_the_order() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    let year = Duration::from_secs(365 * 24 * 3600);
    fan.clock.set_civil(start() - year);
    frames.extend(fan.frames(5, true, false));

    let events = events_of(&frames, fan.clock());
    let [clear, fault] = &events[2..] else {
        panic!("{events:?}");
    };
    assert_eq!(fault.answer, Answer::Fault);
    assert_eq!(fault.read_at, start() - year + Duration::from_secs(15));
    assert_eq!(fault.due - clear.due, Duration::from_secs(20));
    assert_eq!(fault.run, clear.run);
}

#[test]
fn the_same_frames_give_the_same_events() {
    let mut fan = Fan::new();
    let frames = fan.trip_and_clear();
    let first = events_of(&frames, fan.clock());
    fan.clock.advance(Duration::from_secs(1234));
    assert_eq!(events_of(&frames, fan.clock()), first);
}

/// The row as a person finds it in the file. This is the format, and nothing in it says how bad the fault is
/// or which way round it is.
#[test]
fn a_fault_is_stored_as_this_row() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    for _ in 0..4 {
        fan.take(STATUS, false, Some(OUT_OF_SERVICE));
        frames.push(fan.frame_with_status_as_is(true));
    }
    record(&folder.file(), &frames, fan.clock());

    let file = Connection::open(folder.file()).unwrap();
    let mut statement = file
        .prepare("SELECT * FROM faults_event WHERE answer = 'fault'")
        .unwrap();
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let row = statement
        .query_row([], |row| {
            let cell = |(at, name): (usize, &String)| {
                let cell = match row.get(at)? {
                    Cell::Null => "null".to_owned(),
                    Cell::Integer(number) => number.to_string(),
                    Cell::Real(number) => format!("{number:?}"),
                    Cell::Text(text) => text,
                    Cell::Blob(bytes) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
                };
                Ok(format!("{name}: {cell}"))
            };
            names
                .iter()
                .enumerate()
                .map(cell)
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    let rule = rule();
    let program = rule.identity();
    let expected = format!(
        r#"sequence: 5
session: 1
rule: AHU-0039
equipment: {}
program_key: {}
content_id: {}
engine_version: {}
answer: fault
reason: null
not_running: null
held_input: null
held_cause: null
engine_message: null
run_number: 2
run_cause: inputs_back
run_offset_ms: 1813
run_origin_ns: 5000000000
frame_number: 7
engine_time_ns: 35000000000
due_ns: 40000000000
read_utc_us: 1800000040000000
continuous: 1
out_of_service_input: 1
inputs: [{{"name":"Fan_On_Off_Status__Supply_Fan","value":{{"boolean":false}},"quality":"ok","flags":{{"in_alarm":true,"fault":false,"overridden":true,"out_of_service":true}}}},{{"name":"Start_Stop_Command__Supply_Fan","value":{{"boolean":true}},"quality":"ok","flags":null}}]
outputs: [{{"name":"yFailToStart","value":{{"boolean":true}}}},{{"name":"yFault","value":{{"boolean":true}}}},{{"name":"yUnexpectedRun","value":{{"boolean":false}}}}]
last_evaluated_utc_us: 1800000040000000
not_evaluated_since_utc_us: null
frames_refused: 0
frames_lost: 0
events_lost: 0"#,
        equipment(1),
        program.key,
        program.content_id,
        program.engine_version,
    );
    assert_eq!(row.join("\n"), expected);
}
