//! Which frames become events, and what is in them.

use std::time::Duration;

use kelva_base::clock::MonotonicTime;
use kelva_base::store::StoreError;
use kelva_faults::event::{AnswerEvent, StoredStateCode};
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::frame::{Answer, HoldCause, InputRecord, Output, RunStart};
use kelva_runtime::gap::WhyUnknown;
use kelva_runtime::restart::Decision;
use kelva_runtime::snapshot::Refusal;
use rusqlite::Connection;

use crate::fan::{
    COMMAND, Fan, Folder, PERIOD, RESTARTED, STATUS, equipment, held, rule, start, warming,
};
use crate::support::{answers, events_of, record, stored};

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
    frames.extend(fan.step());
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

/// Every decision that a start can make about a stored state.
fn every_decision() -> Vec<Decision> {
    // One that the runtime learns does not compile here before somebody has added it below.
    let _ = |decision: &Decision| match decision {
        Decision::Restored { .. }
        | Decision::ClassStartsFresh
        | Decision::GapUnknown(_)
        | Decision::GapTooLong(_)
        | Decision::Refused(
            Refusal::NoSnapshot
            | Refusal::Unreadable(_)
            | Refusal::TooLong(_)
            | Refusal::Altered
            | Refusal::NotTheLastStop(_)
            | Refusal::OtherEngineVersion(_)
            | Refusal::OtherInstance
            | Refusal::RefusedByEngine(_)
            | Refusal::FailedAfterIt(_),
        ) => (),
    };
    let at = MonotonicTime::from_origin(Duration::ZERO);
    let gap = PERIOD + Duration::from_nanos(1);
    let refusals = [
        Refusal::NoSnapshot,
        Refusal::Unreadable(StoreError::Busy),
        Refusal::TooLong(1),
        Refusal::Altered,
        Refusal::NotTheLastStop(3),
        Refusal::OtherEngineVersion("0.12.0".to_owned()),
        Refusal::OtherInstance,
        Refusal::RefusedByEngine("no".to_owned()),
        Refusal::FailedAfterIt("no".to_owned()),
    ];
    let mut all = vec![
        Decision::Restored { gap, at },
        Decision::ClassStartsFresh,
        Decision::GapTooLong(PERIOD * 700),
    ];
    all.extend(WhyUnknown::ALL.map(Decision::GapUnknown));
    all.extend(refusals.map(Decision::Refused));
    all
}

/// The run that has it goes on over several events, and whoever reads only the last of them finds it there. The rule had to
/// wait for its inputs before that run, and misses a frame after it.
#[test]
fn whatever_a_start_decides_is_in_each_event_of_the_first_run_that_ran_and_in_no_other() {
    let mut fan = Fan::new();
    let mut frames = fan.trip_and_clear();
    fan.clock.advance(PERIOD);
    frames.push(fan.frame(true, true));
    for decision in every_decision() {
        for decided in frames.iter_mut().filter_map(|it| it.run.decided.as_mut()) {
            *decided = (&decision).into();
        }
        let folder = Folder::new();
        record(&folder.file(), &frames, fan.clock());

        let file = Connection::open(folder.file()).unwrap();
        let say = "SELECT concat_ws(' ', body ->> 'run_number', body ->> 'stored_state', body ->> 'stored_state_gap_ns') \
                   FROM base_journal WHERE kind = 'faults.rule.answered' ORDER BY sequence";
        let mut say = file.prepare(say).unwrap();
        let said = say.query_map([], |row| row.get(0)).unwrap();
        let said: Vec<String> = said.map(Result::unwrap).collect();
        let gap = decision.gap().map(|gap| format!(" {}", gap.as_nanos()));
        let second = format!("2 {}{}", decision.code(), gap.unwrap_or_default());
        assert_eq!(said, ["1", &second, &second, &second, &second, "3"]);

        let read = stored(&folder.file());
        let states = read.iter().map(|it| it.event.run.stored_state);
        let gaps: Vec<_> = states.map(|it| it.map(|it| it.gap)).collect();
        let second = Some(decision.gap());
        assert_eq!(gaps, [None, second, second, second, second, None]);
    }
}

/// The rule says the same on both sides of the lost frame, and nothing is new in the event but that.
#[test]
fn an_event_that_only_tells_of_a_lost_frame_says_what_the_start_decided_too() {
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    let _lost = fan.frame(false, false);
    frames.push(fan.frame(false, false));
    let events = events_of(&frames, fan.clock());
    let [.., clear, gap] = &events[..] else {
        panic!("{events:?}");
    };
    let says = |event: &AnswerEvent| (event.answer.clone(), event.run.number);
    assert_eq!((says(gap), gap.lost.frames), (says(clear), 1));
    assert!(clear.run.stored_state.is_some());
    assert_eq!(gap.run.stored_state, clear.run.stored_state);
}

/// Its first event is of the frame that it gets first, which is long after the one in which the run began.
#[test]
fn a_recorder_that_takes_over_within_the_run_says_what_the_start_decided_too() {
    let mut fan = Fan::new();
    let frames = fan.trip_and_clear();
    let folder = Folder::new();
    let (before, after) = frames.split_at(frames.len() - 1);
    record(&folder.file(), before, fan.clock());
    let events = stored(&folder.file()).len();
    record(&folder.file(), after, fan.clock());

    let read = stored(&folder.file());
    let [first] = &read[events..] else {
        panic!("{read:?}");
    };
    assert_eq!((first.event.run.number, first.event.session), (2, 2));
    assert!(first.event.frame > 1);
    let decided = first.event.run.stored_state.unwrap();
    assert_eq!(decided.code, StoredStateCode::NoSnapshot);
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

/// The entry as whoever exports the journal finds it. This is the format, and nothing in it says how bad the fault is
/// or which way round it is.
#[test]
fn a_fault_is_stored_as_this_entry() {
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut frames = fan.until_clear();
    for _ in 0..4 {
        fan.take(STATUS, false, Some(OUT_OF_SERVICE));
        frames.push(fan.frame_with_status_as_is(true));
    }
    record(&folder.file(), &frames, fan.clock());

    let file = Connection::open(folder.file()).unwrap();
    let find = "SELECT concat_ws(' ', sequence, kind, subject, actor_name, recorded_late, body) \
                FROM base_journal WHERE body ->> 'answer' = 'fault'";
    let entry: String = file.query_row(find, [], |row| row.get(0)).unwrap();
    let rule = rule();
    let program = rule.identity();
    let expected = format!(
        r#"5 faults.rule.answered {} Event recorder 0 {{
"rule":"AHU-0039",
"program_key":"{}",
"content_id":"{}",
"engine_version":"{}",
"session":1,
"answer":"fault",
"reason":null,
"not_running":null,
"held_input":null,
"held_cause":null,
"engine_message":null,
"run_number":2,
"run_cause":"inputs_back",
"stored_state":"no_snapshot",
"stored_state_gap_ns":null,
"run_offset_ms":1813,
"run_origin_ns":5000000000,
"frame_number":7,
"engine_time_ns":35000000000,
"due_ns":40000000000,
"read_utc_us":1800000040000000,
"continuous":true,
"out_of_service_input":true,
"inputs":[
{{"name":"Fan_On_Off_Status__Supply_Fan","value":"boolean:false","quality":"ok","flags":{{"in_alarm":true,"fault":false,"overridden":true,"out_of_service":true}}}},
{{"name":"Start_Stop_Command__Supply_Fan","value":"boolean:true","quality":"ok","flags":null}}],
"outputs":[
{{"name":"yFailToStart","value":"boolean:true"}},
{{"name":"yFault","value":"boolean:true"}},
{{"name":"yUnexpectedRun","value":"boolean:false"}}],
"last_evaluated_utc_us":1800000040000000,
"not_evaluated_since_utc_us":null,
"frames_refused":0,
"frames_lost":0,
"events_lost":0}}"#,
        equipment(1),
        program.key,
        program.content_id,
        program.engine_version,
    );
    assert_eq!(entry, expected.replace('\n', ""));
}
