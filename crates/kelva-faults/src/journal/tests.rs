//! What goes into the journal comes out of it, and what the node did not write is refused.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use kelva_base::journal::{Body, Mark, Outcome, StoredEntry, Subject as Journalled, entry_of_kind};
use kelva_base::redacted::Personal;
use proptest::prelude::*;

use super::*;
use crate::tests::events::{by_hand, event, every_answer, read_after};
use crate::tests::fan::{Folder, held, recorder_id};

/// What a start can decide with this code. A gap has a length where one counts.
fn stored_state(code: StoredStateCode) -> StoredState {
    let gap = Some(Duration::from_nanos(6_250_000_001));
    StoredState::new(code, gap).unwrap_or_else(|| StoredState::new(code, None).unwrap())
}

/// The events as they are in a file that was closed and opened again.
fn there_and_back(events: &[AnswerEvent]) -> Vec<AnswerEvent> {
    let folder = Folder::new();
    drop(by_hand(&folder, events));
    let read = read_after(&folder.file(), 0).unwrap();
    let numbers = read.iter().map(|stored| stored.sequence);
    assert!(numbers.eq(1..=events.len() as u64));
    read.into_iter().map(|stored| stored.event).collect()
}

#[test]
fn every_answer_comes_back_as_it_was() {
    let answers = every_answer(HoldCause::ALL).into_iter();
    let events: Vec<_> = answers.map(event).collect();
    assert_eq!(there_and_back(&events), events);
}

#[test]
fn every_start_of_a_run_and_of_the_node_and_every_quality_comes_back_as_it_was() {
    let mut events = Vec::new();
    for &code in StoredStateCode::ALL {
        let mut event = event(Answer::Clear);
        event.run.stored_state = Some(stored_state(code));
        events.push(event);
    }
    for &cause in RunStart::ALL {
        let mut event = event(Answer::Clear);
        event.run.cause = cause;
        events.push(event);
    }
    for &quality in Quality::ALL {
        let mut event = event(Answer::Clear);
        event.inputs = vec![InputRecord {
            name: "x".into(),
            value: None,
            quality: Some(quality),
            flags: None,
        }];
        events.push(event);
    }
    assert_eq!(there_and_back(&events), events);
}

#[test]
fn a_word_stands_for_one_case_and_another_word_for_none() {
    fn check<T: Code + PartialEq + std::fmt::Debug>() {
        for (number, case) in T::ALL.iter().enumerate() {
            assert_eq!(T::from_code(case.code()).as_ref(), Some(case));
            let others = &T::ALL[number + 1..];
            assert!(others.iter().all(|other| other.code() != case.code()));
        }
        for word in ["", "OK", "ok ", "Stale", "unknown"] {
            assert_eq!(T::from_code(word), None, "{word}");
        }
    }
    check::<Quality>();
    check::<HoldCause>();
    check::<RunStart>();
    check::<StoredStateCode>();
    check::<Said>();
    check::<Reason>();
    check::<Halt>();
}

/// They are in the journal of every node, so none of them may come to stand for another case. Other tests hold those of the
/// types that are not here.
#[test]
fn the_stored_words_are_these() {
    fn words<T: Code + PartialEq + std::fmt::Debug>(expected: &[(T, &str)]) {
        let all: Vec<_> = T::ALL.iter().map(|case| (*case, case.code())).collect();
        assert_eq!(all, expected);
    }
    words(&[
        (Halt::Loading, "loading"),
        (Halt::Warming, "warming"),
        (Halt::UnableToStart, "unable_to_start"),
        (Halt::ClockOutOfRange, "clock_out_of_range"),
        (Halt::Panicked, "panicked"),
        (Halt::EngineNotBuilt, "engine_not_built"),
        (Halt::EngineBuildStalled, "engine_build_stalled"),
        (Halt::ProgramUnreadable, "program_unreadable"),
    ]);
    words(&[
        (Quality::Ok, "ok"),
        (Quality::Stale, "stale"),
        (Quality::Bad, "bad"),
        (Quality::Down, "down"),
        (Quality::Disabled, "disabled"),
        (Quality::NeverRead, "never_read"),
    ]);
    words(&[
        (RunStart::Load, "load"),
        (RunStart::Restored, "restored"),
        (RunStart::InputsBack, "inputs_back"),
        (RunStart::FrameMissed, "frame_missed"),
        (RunStart::FrameLate, "frame_late"),
        (RunStart::ClockStep, "clock_step"),
        (RunStart::InputGap, "input_gap"),
        (RunStart::Panicked, "panicked"),
        (RunStart::NotContinuous, "not_continuous"),
    ]);
    words(&[
        (StoredStateCode::Restored, "restored"),
        (StoredStateCode::ClassStartsFresh, "class_starts_fresh"),
        (StoredStateCode::NoSnapshot, "no_snapshot"),
        (StoredStateCode::Damaged, "damaged"),
        (StoredStateCode::NotTheLastStop, "not_the_last_stop"),
        (StoredStateCode::OtherEngineVersion, "other_engine_version"),
        (StoredStateCode::OtherInstance, "other_instance"),
        (StoredStateCode::RefusedByEngine, "refused_by_engine"),
        (StoredStateCode::GapUnknown, "gap_unknown"),
        (StoredStateCode::GapTooLong, "gap_too_long"),
    ]);
}

#[test]
fn a_number_that_is_none_comes_back_as_it_was_and_not_as_a_missing_value() {
    let numbers = [f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    let mut event = event(held("x", HoldCause::NotFinite));
    event.inputs = numbers.map(number_input).to_vec();
    let read = there_and_back(&[event]).pop().unwrap();
    let read: Vec<f64> = read.inputs.iter().map(number_of).collect();
    assert_eq!(read[..2], numbers[..2]);
    assert_eq!(read[2].to_bits(), numbers[2].to_bits());
}

fn number_input(number: f64) -> InputRecord {
    InputRecord {
        name: "x".into(),
        value: Some(Value::Number(number)),
        quality: Some(Quality::Ok),
        flags: Some(DeviceFlags::default()),
    }
}

fn number_of(input: &InputRecord) -> f64 {
    match input.value {
        Some(Value::Number(number)) => number,
        ref other => panic!("{other:?}"),
    }
}

pub(super) fn any_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        // Any bits, but for those that are no number, which are equal to nothing.
        any::<f64>()
            .prop_filter("not a number", |number| !number.is_nan())
            .prop_map(Value::Number),
        any::<bool>().prop_map(Value::Boolean),
        any::<u64>().prop_map(Value::Multistate),
        ".{0,40}".prop_map(|text| Value::Text(FieldText::new(&text))),
    ]
}

fn any_input() -> impl Strategy<Value = InputRecord> {
    let quality = prop::option::of(prop::sample::select(Quality::ALL));
    let flags = prop::option::of(any_flags());
    (".{0,40}", prop::option::of(any_value()), quality, flags).prop_map(
        |(name, value, quality, flags)| InputRecord {
            name: name.into(),
            value,
            quality,
            flags,
        },
    )
}

pub(super) fn any_flags() -> impl Strategy<Value = DeviceFlags> {
    any::<[bool; 4]>().prop_map(
        |[in_alarm, fault, overridden, out_of_service]| DeviceFlags {
            in_alarm,
            fault,
            overridden,
            out_of_service,
        },
    )
}

fn any_output() -> impl Strategy<Value = Output> {
    (".{0,40}", any_value()).prop_map(|(name, value)| Output {
        name: name.into(),
        value,
    })
}

/// From 1900 to 2100, to the microsecond.
fn any_time() -> impl Strategy<Value = SystemTime> {
    let micros = -2_208_988_800_000_000..4_102_444_800_000_000_i64;
    micros.prop_map(|micros| time_from_micros(micros).unwrap())
}

prop_compose! {
    pub(super) fn any_event()(
        answer in prop::sample::select(every_answer(HoldCause::ALL)),
        cause in prop::sample::select(RunStart::ALL),
        stored_state in prop::option::of(prop::sample::select(StoredStateCode::ALL)),
        [session, number, frame, refused, frames, events] in prop::array::uniform6(any::<u64>()),
        offset in any::<u64>().prop_map(Duration::from_millis),
        // As much as the store has a number for.
        [origin, engine_time, due] in prop::array::uniform3(
            (0..=i64::MAX.unsigned_abs()).prop_map(Duration::from_nanos)
        ),
        read_at in any_time(),
        (last, not_since) in (prop::option::of(any_time()), prop::option::of(any_time())),
        (continuous, out_of_service_input) in any::<(bool, bool)>(),
        inputs in prop::collection::vec(any_input(), 0..4),
        outputs in prop::collection::vec(any_output(), 0..4),
    ) -> AnswerEvent {
        AnswerEvent {
            session: session.max(1),
            run: RunRecord { number, cause, stored_state: stored_state.map(self::stored_state), offset, origin },
            frame,
            engine_time,
            due,
            read_at,
            continuous,
            out_of_service_input,
            inputs,
            outputs,
            evaluated: Evaluated { last, not_since },
            refused,
            lost: Lost { frames, events },
            ..event(answer)
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn whatever_is_stored_comes_back_as_it_was(events in prop::collection::vec(any_event(), 1..4)) {
        let sessions = (1..).zip(events);
        let events: Vec<_> = sessions.map(|(session, event)| AnswerEvent { session, ..event }).collect();
        prop_assert_eq!(there_and_back(&events), events);
    }

    #[test]
    fn a_time_is_rounded_down_to_the_microsecond_on_both_sides_of_1970(
        nanos in -4_000_000_000_000_000_000..4_000_000_000_000_000_000_i64,
    ) {
        let distance = Duration::from_nanos(nanos.unsigned_abs());
        let time = if nanos < 0 { UNIX_EPOCH - distance } else { UNIX_EPOCH + distance };
        let rounded = to_the_microsecond(time);
        prop_assert!(rounded <= time);
        prop_assert!(time.duration_since(rounded).unwrap() < Duration::from_micros(1));
        prop_assert_eq!(to_the_microsecond(rounded), rounded);
    }
}

/// The entry of an event with an input and an output that says that the rule was not evaluated.
fn entry() -> StoredEntry {
    let mut event = event(held("x", HoldCause::Stale));
    event.due = Duration::from_secs(40);
    event.run.stored_state = StoredState::new(StoredStateCode::Restored, Some(event.due / 8));
    event.inputs = vec![number_input(21.5)];
    event.outputs = vec![Output {
        name: "yFault".into(),
        value: Value::Boolean(false),
    }];
    let folder = Folder::new();
    let mut file = by_hand(&folder, &[event]);
    let moment = file.transaction().unwrap();
    entry_of_kind(&moment, RuleAnswered::KIND.name(), 1).unwrap()
}

/// Whoever can write to the file can also work out a hash, so the body is not trusted because of that.
#[test]
fn a_body_that_says_two_things_or_nothing_is_an_error_and_never_an_answer() {
    let held = r#""answer":"not_evaluated","reason":"input_held","not_running":null,"held_input":"x","held_cause":"stale","engine_message":null"#;
    let says = |answer: &str| (held.to_owned(), answer.to_owned());
    let to = |from: &str, to: &str| (from.to_owned(), to.to_owned());
    let whole = entry();
    assert!(whole.body.contains(held), "{}", whole.body);
    assert!(read(&whole).is_ok());
    for (from, to) in [
        // Without the reason it would be clear.
        to("not_evaluated\"", "clear\""),
        to("not_evaluated\"", "fault\""),
        to("not_evaluated\"", "Clear\""),
        to("not_evaluated\"", "\""),
        says(
            r#""answer":"clear","reason":null,"not_running":null,"held_input":"x","held_cause":"stale","engine_message":null"#,
        ),
        says(
            r#""answer":"clear","reason":null,"not_running":null,"held_input":null,"held_cause":"stale","engine_message":null"#,
        ),
        says(
            r#""answer":"clear","reason":null,"not_running":null,"held_input":null,"held_cause":null,"engine_message":"""#,
        ),
        says(
            r#""answer":"clear","reason":null,"not_running":"warming","held_input":null,"held_cause":null,"engine_message":null"#,
        ),
        // A field that is not there at all, and one that is there twice.
        says(r#""answer":"clear""#),
        says(&format!(r#""answer":"clear",{held}"#)),
        to(r#""reason":"input_held""#, r#""reason":null"#),
        to(r#""reason":"input_held""#, r#""reason":"restarted""#),
        to(r#""reason":"input_held""#, r#""reason":"not_running""#),
        to(r#""reason":"input_held""#, r#""reason":"engine_refused""#),
        to(r#""reason":"input_held""#, r#""reason":"other""#),
        to(r#""not_running":null"#, r#""not_running":"loading""#),
        to(r#""held_cause":"stale""#, r#""held_cause":"other""#),
        to(r#""held_cause":"stale""#, r#""held_cause":null"#),
        to(r#""held_input":"x""#, r#""held_input":null"#),
        to(r#""engine_message":null"#, r#""engine_message":"no""#),
        to(r#""session":1"#, r#""session":0"#),
        to(r#""session":1"#, r#""session":-1"#),
        to(r#""session":1"#, r#""session":1.0"#),
        to(r#""session":1"#, r#""session":01"#),
        to(r#""session":1"#, r#""session":18446744073709551616"#),
        to(r#""due_ns":"#, r#""due_ns":1844674407370955"#),
        // One more than an integer of the store holds, which the row of state has for it.
        to(":40000000000", ":9223372036854775808"),
        to(r#""run_cause":"inputs_back""#, r#""run_cause":"other""#),
        // One that a later build has, and a gap where none counts or none where it does.
        to(r#""stored_state":"restored""#, r#""stored_state":"other""#),
        to(
            r#""stored_state":"restored""#,
            r#""stored_state":"no_snapshot""#,
        ),
        to(r#""stored_state":"restored""#, r#""stored_state":null"#),
        to(r#""stored_state":"restored","#, ""),
        to(
            r#""stored_state_gap_ns":5000000000"#,
            r#""stored_state_gap_ns":null"#,
        ),
        to(r#""stored_state_gap_ns":5000000000,"#, ""),
        to(
            r#""stored_state_gap_ns":5000000000"#,
            r#""stored_state_gap_ns":9223372036854775808"#,
        ),
        to(r#""continuous":true"#, r#""continuous":1"#),
        to(r#""program_key":""#, r#""program_key":"0"#),
        to(r#""value":"number:21.5""#, r#""value":"number:21.50""#),
        to(r#""value":"number:21.5""#, r#""value":"21.5""#),
        to(r#""value":"number:21.5""#, r#""value":"number:NaN""#),
        to(r#""value":"number:21.5""#, r#""value":21.5"#),
        to(r#""value":"boolean:false""#, r#""value":null"#),
        to(r#""value":"boolean:false""#, r#""value":"text:\u0007""#),
        to(r#""quality":"ok""#, r#""quality":"fine""#),
        to(r#""in_alarm":false"#, r#""in_alarm":false,"also":1"#),
        to(r#""frames_lost":0"#, r#""frames_lost":0,"also":1"#),
        to("{", " {"),
        to(&whole.body, ""),
        to(&whole.body, "null"),
        to(&whole.body, "{}"),
    ] {
        let mut entry = whole.clone();
        entry.body = whole.body.replacen(&from, &to, 1).into();
        assert_ne!(entry.body, whole.body, "{from}");
        assert_eq!(read(&entry), Err("body"), "{from} to {to}");
    }
}

#[test]
fn an_entry_about_something_that_is_no_equipment_is_an_error() {
    let mut entry = entry();
    entry.subject = Journalled::of(recorder_id());
    assert_eq!(read(&entry), Err("subject"));
}

#[test]
fn an_entry_that_the_recorder_cannot_have_written_is_an_error_whatever_its_body_says() {
    let changes: [fn(&mut StoredEntry); 9] = [
        |entry| entry.start = None,
        |entry| entry.source = Some(entry.civil),
        |entry| entry.operation = Some("points.command".into()),
        |entry| entry.others = vec![entry.subject.clone()],
        |entry| entry.outcome = Some(Outcome::Applied),
        |entry| entry.actor.session = Some(Mark::new("s").unwrap()),
        |entry| entry.actor.origin = Some(Personal::new(Mark::new("o").unwrap())),
        |entry| entry.actor = Who::AtTheDevice.into(),
        |entry| {
            let service = NodeService::Node;
            let id = recorder_id();
            entry.actor = Who::Service { service, id }.into();
        },
    ];
    for change in changes {
        let mut entry = entry();
        change(&mut entry);
        assert_eq!(read(&entry), Err("entry"), "{entry:?}");
    }
}
