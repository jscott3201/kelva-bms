//! What goes into the file comes out of it, and what the node did not write is refused.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::store::Done;
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, Parked, RunStart,
};
use proptest::prelude::*;
use rusqlite::ErrorCode;

use super::code::Code;
use super::*;
use crate::event::{AnswerEvent, Evaluated, Lost, RunRecord, StoredEvent, Subject};
use crate::reader::EventReader;
use crate::tests::fan::{Folder, equipment, held, rule, start};

/// Each is due at a time of its own, as in the node. Else it would be there already.
fn event(answer: Answer) -> AnswerEvent {
    static MADE: AtomicU64 = AtomicU64::new(0);
    AnswerEvent {
        subject: Subject {
            rule: "AHU-0039".to_owned(),
            program: rule().identity().clone(),
            equipment: equipment(1),
        },
        session: 1,
        answer,
        run: RunRecord {
            number: 2,
            cause: RunStart::InputsBack,
            offset: Duration::from_millis(2500),
            origin: Duration::from_secs(5),
        },
        frame: 7,
        engine_time: Duration::from_secs(35),
        due: Duration::from_secs(40 + MADE.fetch_add(1, Ordering::Relaxed)),
        read_at: start(),
        continuous: true,
        out_of_service_input: false,
        inputs: Vec::new(),
        outputs: Vec::new(),
        evaluated: Evaluated::default(),
        refused: 0,
        lost: Lost::default(),
    }
}

/// Stores the events as the node does, and gives a connection to do what the node never does.
fn by_hand(folder: &Folder, events: &[AnswerEvent]) -> Connection {
    let mut writer = open_to_record(&folder.store()).unwrap();
    for (number, event) in (1..).zip(events) {
        let stored = writer.change(&insertion(event).unwrap());
        assert_eq!(stored, Ok(Done::Stored(Some(number))));
    }
    Connection::open(folder.file()).unwrap()
}

/// The events as they are in a file that was closed and opened again.
fn there_and_back(events: &[AnswerEvent]) -> Vec<AnswerEvent> {
    let folder = Folder::new();
    drop(by_hand(&folder, events));
    let read = read_all(&folder.file()).unwrap();
    let numbers = read.iter().map(|stored| stored.sequence);
    assert!(numbers.eq(1..=events.len() as u64));
    read.into_iter().map(|stored| stored.event).collect()
}

fn read_all(file: &Path) -> Result<Vec<StoredEvent>, StoreError> {
    let reader = EventReader::open(file)?;
    Ok(reader.after(0, NonZeroUsize::MAX)?.events)
}

fn every_answer() -> Vec<Answer> {
    let not_running = |reason| Answer::NotEvaluated(NotEvaluated::NotRunning(reason));
    let mut answers = vec![
        Answer::Fault,
        Answer::Clear,
        Answer::NotEvaluated(NotEvaluated::Restarted),
        Answer::NotEvaluated(NotEvaluated::EngineRefused("too big".to_owned())),
        not_running(NotRunning::Loading),
        not_running(NotRunning::Parked(Parked::ClockOutOfRange(
            "too late".to_owned(),
        ))),
        not_running(NotRunning::Parked(Parked::Panicked)),
        not_running(NotRunning::Parked(Parked::EngineNotBuilt(
            "no such block".to_owned(),
        ))),
        not_running(NotRunning::Parked(Parked::EngineBuildStalled)),
    ];
    for &cause in HoldCause::ALL {
        answers.push(held("x", cause));
        for overdue in [false, true] {
            let waiting_for = HeldInput {
                input: "x".into(),
                cause,
            };
            answers.push(not_running(NotRunning::Warming {
                waiting_for,
                overdue,
            }));
        }
    }
    answers
}

#[test]
fn every_answer_comes_back_as_it_was() {
    let events: Vec<_> = every_answer().into_iter().map(event).collect();
    assert_eq!(there_and_back(&events), events);
}

/// The column had no list of its words then, and nothing else was different.
#[test]
fn a_store_of_a_build_that_parked_no_rule_is_refused_and_left_as_it_is() {
    let folder = Folder::new();
    let connection = by_hand(&folder, &[event(Answer::Clear)]);
    let (before, list) = TABLE.split_once("    not_running TEXT CHECK").unwrap();
    let (_, after) = list.split_once(")),\n").unwrap();
    let old = format!("{before}    not_running TEXT,\n{after}");
    let rows = "SELECT count(*) FROM faults_event";
    connection
        .execute_batch(&format!(
            "ALTER TABLE faults_event RENAME TO moved; DROP INDEX faults_event_by_subject; {old}; {INDEX};
             INSERT INTO faults_event SELECT * FROM moved; DROP TABLE moved"
        ))
        .unwrap();
    let other = Some(StoreError::OtherShape("faults_event"));
    assert_eq!(open_to_record(&folder.store()).err(), other);
    assert_eq!(read_all(&folder.file()).err(), other);
    let kept: i64 = connection.query_row(rows, [], |row| row.get(0)).unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn every_start_of_a_run_and_every_quality_comes_back_as_it_was() {
    let mut events = Vec::new();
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
}

/// They are in the file of every node, so none of them may change by accident.
#[test]
fn the_stored_words_are_these() {
    fn words<T: Code>() -> Vec<&'static str> {
        T::ALL.iter().map(Code::code).collect()
    }
    let qualities = [
        (Quality::Ok, "ok"),
        (Quality::Stale, "stale"),
        (Quality::Bad, "bad"),
        (Quality::Down, "down"),
        (Quality::Disabled, "disabled"),
        (Quality::NeverRead, "never_read"),
    ];
    let holds = [
        (HoldCause::NoSuchPoint, "no_such_point"),
        (HoldCause::Disabled, "disabled"),
        (HoldCause::Down, "down"),
        (HoldCause::NeverRead, "never_read"),
        (HoldCause::Stale, "stale"),
        (HoldCause::Bad, "bad"),
        (HoldCause::TooOld, "too_old"),
        (HoldCause::DeviceFault, "device_fault"),
        (HoldCause::OutOfService, "out_of_service"),
        (HoldCause::WrongKind, "wrong_kind"),
        (HoldCause::WrongUnit, "wrong_unit"),
        (HoldCause::NotFinite, "not_finite"),
        (HoldCause::OutOfRange, "out_of_range"),
    ];
    let starts = [
        (RunStart::Load, "load"),
        (RunStart::InputsBack, "inputs_back"),
        (RunStart::FrameMissed, "frame_missed"),
        (RunStart::FrameLate, "frame_late"),
        (RunStart::ClockStep, "clock_step"),
        (RunStart::InputGap, "input_gap"),
        (RunStart::Panicked, "panicked"),
        (RunStart::NotContinuous, "not_continuous"),
    ];
    assert!(qualities.iter().all(|(case, word)| case.code() == *word));
    assert!(holds.iter().all(|(case, word)| case.code() == *word));
    assert!(starts.iter().all(|(case, word)| case.code() == *word));
    // None is left out here.
    assert_eq!(words::<Quality>(), qualities.map(|(_, word)| word));
    assert_eq!(words::<HoldCause>(), holds.map(|(_, word)| word));
    assert_eq!(words::<RunStart>(), starts.map(|(_, word)| word));
}

#[test]
fn a_number_that_is_none_comes_back_as_it_was_and_not_as_a_missing_value() {
    let numbers = [f64::INFINITY, f64::NEG_INFINITY, f64::NAN];
    let mut event = event(held("x", HoldCause::NotFinite));
    event.inputs = numbers.map(number_input).to_vec();
    let read = there_and_back(&[event]).pop().unwrap();
    let read: Vec<f64> = read.inputs.iter().map(number_of).collect();
    assert_eq!(read[..2], numbers[..2]);
    assert!(read[2].is_nan());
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

fn any_value() -> impl Strategy<Value = Value> {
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
    let flags = prop::option::of(any::<[bool; 4]>().prop_map(
        |[in_alarm, fault, overridden, out_of_service]| DeviceFlags {
            in_alarm,
            fault,
            overridden,
            out_of_service,
        },
    ));
    let quality = prop::option::of(prop::sample::select(Quality::ALL));
    (".{0,40}", prop::option::of(any_value()), quality, flags).prop_map(
        |(name, value, quality, flags)| InputRecord {
            name: name.into(),
            value,
            quality,
            flags,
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

/// A count or a number of nanoseconds that the table can hold.
fn any_count() -> impl Strategy<Value = u64> {
    0..=i64::MAX.unsigned_abs()
}

prop_compose! {
    fn any_event()(
        answer in prop::sample::select(every_answer()),
        cause in prop::sample::select(RunStart::ALL),
        [session, number, frame, refused, frames, events] in prop::array::uniform6(any_count()),
        offset in any_count().prop_map(Duration::from_millis),
        [origin, engine_time, due] in prop::array::uniform3(any_count().prop_map(Duration::from_nanos)),
        read_at in any_time(),
        (last, not_since) in (prop::option::of(any_time()), prop::option::of(any_time())),
        (continuous, out_of_service_input) in any::<(bool, bool)>(),
        inputs in prop::collection::vec(any_input(), 0..4),
        outputs in prop::collection::vec(any_output(), 0..4),
    ) -> AnswerEvent {
        AnswerEvent {
            session: session.max(1),
            run: RunRecord { number, cause, offset, origin },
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

/// A file with one event that says that the rule was not evaluated, after `change` was done to it behind
/// the node's back.
fn tampered(change: &str) -> Result<Vec<StoredEvent>, StoreError> {
    let folder = Folder::new();
    let connection = by_hand(&folder, &[event(held("x", HoldCause::Stale))]);
    connection
        .execute_batch("PRAGMA ignore_check_constraints = ON")
        .unwrap();
    assert!(connection.execute(change, []).unwrap() > 0);
    drop(connection);
    read_all(&folder.file())
}

#[test]
fn a_row_that_says_two_things_or_nothing_is_an_error_and_never_an_answer() {
    for (change, column) in [
        // Without the reason it would be clear.
        ("answer = 'clear'", "answer"),
        ("answer = 'fault'", "answer"),
        ("answer = 'clear', reason = NULL", "reason"),
        (
            "answer = 'clear', reason = NULL, held_input = NULL",
            "held_cause",
        ),
        (
            "answer = 'clear', reason = NULL, held_input = NULL, held_cause = NULL, engine_message = ''",
            "reason",
        ),
        (
            "answer = 'clear', reason = NULL, held_input = NULL, held_cause = NULL, not_running = 'warming'",
            "reason",
        ),
        (
            "answer = 'Clear', reason = NULL, held_input = NULL, held_cause = NULL",
            "answer",
        ),
        ("answer = ''", "answer"),
        ("reason = NULL", "reason"),
        (
            "reason = NULL, held_input = NULL, held_cause = NULL",
            "answer",
        ),
        ("reason = 'restarted'", "reason"),
        ("reason = 'not_running'", "reason"),
        ("reason = 'engine_refused'", "reason"),
        ("reason = 'other'", "reason"),
        ("held_cause = 'other'", "held_cause"),
        ("held_input = NULL", "held_cause"),
        ("run_cause = 'other'", "run_cause"),
        ("run_number = -1", "run_number"),
        ("run_offset_ms = -1", "run_offset_ms"),
        ("frames_lost = -1", "frames_lost"),
        ("events_lost = -1", "events_lost"),
        ("frames_refused = -1", "frames_refused"),
        ("continuous = 2", "continuous"),
        ("equipment = 'AHU 1'", "equipment"),
        ("program_key = x'00'", "program_key"),
        ("inputs = ''", "inputs"),
        ("inputs = 'null'", "inputs"),
        (
            "inputs = '[{\"name\":\"x\",\"value\":null,\"quality\":\"fine\",\"flags\":null}]'",
            "inputs",
        ),
        (
            "outputs = '[{\"name\":\"yFault\",\"value\":false}]'",
            "outputs",
        ),
        (
            "outputs = '[{\"name\":\"y\",\"value\":{\"number\":\"1\"}}]'",
            "outputs",
        ),
        (
            "outputs = '[{\"name\":\"y\",\"value\":{\"number\":1},\"also\":1}]'",
            "outputs",
        ),
    ] {
        let read = tampered(&format!("UPDATE faults_event SET {change}"));
        let sequence = 1;
        assert_eq!(
            read,
            Err(StoreError::Unreadable { sequence, column }),
            "{change}"
        );
    }
}

#[test]
fn an_event_that_cannot_be_read_hides_none_of_the_others() {
    let folder = Folder::new();
    let clear = || event(Answer::Clear);
    let connection = by_hand(&folder, &[clear(), clear(), clear()]);
    connection
        .execute("UPDATE faults_event SET inputs = '' WHERE sequence = 2", [])
        .unwrap();
    let reader = EventReader::open(&folder.file()).unwrap();
    let after = |sequence| {
        let page = reader.after(sequence, NonZeroUsize::MAX)?;
        let numbers = page.events.iter().map(|stored| stored.sequence);
        Ok((numbers.collect::<Vec<u64>>(), page.newest))
    };
    let unreadable = StoreError::Unreadable {
        sequence: 2,
        column: "inputs",
    };
    assert_eq!(after(0), Ok((vec![1], 3)));
    assert_eq!(after(1), Err(unreadable.clone()));
    assert_eq!(after(2), Ok((vec![3], 3)));
    // The last one can be read, and is the only one that is needed here.
    assert_eq!(reader.latest().unwrap()[0].sequence, 3);
    connection
        .execute("DELETE FROM faults_event WHERE sequence = 3", [])
        .unwrap();
    assert_eq!(reader.latest(), Err(unreadable));
}

#[test]
fn the_table_itself_takes_no_row_without_an_answer_or_a_reason() {
    let folder = Folder::new();
    let connection = by_hand(&folder, &[event(held("x", HoldCause::Stale))]);
    for change in [
        "answer = 'clear'",
        "answer = 'unknown'",
        "reason = NULL",
        "reason = 'unknown'",
        "session = 0",
        "session = 'one'",
        "continuous = 2",
        "program_key = x'00'",
        "read_utc_us = NULL",
    ] {
        let refused = connection.execute(&format!("UPDATE faults_event SET {change}"), []);
        let refused = refused.unwrap_err().sqlite_error_code();
        assert_eq!(refused, Some(ErrorCode::ConstraintViolation), "{change}");
    }
}

#[test]
fn two_rules_on_one_piece_of_equipment_have_a_latest_event_each() {
    let folder = Folder::new();
    let by = |rule: &str, answer| {
        let mut event = event(answer);
        event.subject.rule = rule.to_owned();
        event
    };
    let events = [
        by("B", Answer::Fault),
        by("A", Answer::Fault),
        by("A", Answer::Clear),
    ];
    drop(by_hand(&folder, &events));
    let reader = EventReader::open(&folder.file()).unwrap();
    let latest = reader.latest().unwrap().into_iter();
    let latest: Vec<_> = latest
        .map(|stored| (stored.event.subject.rule, stored.event.answer))
        .collect();
    let expected = [("A", Answer::Clear), ("B", Answer::Fault)];
    assert_eq!(
        latest,
        expected.map(|(rule, answer)| (rule.to_owned(), answer))
    );
}

/// Two columns have changed their names, so every statement runs and no row can be read. Nothing is wrong with the
/// events, and nobody may go on after them.
#[test]
fn an_event_that_cannot_be_read_in_an_altered_table_is_not_told_as_damaged() {
    let folder = Folder::new();
    let connection = by_hand(&folder, &[event(Answer::Clear)]);
    let reader = EventReader::open(&folder.file()).unwrap();
    let stored = reader.latest();
    assert_eq!(stored.as_ref().map(Vec::len), Ok(1));
    let change_places = [
        "run_cause TO aside",
        "content_id TO run_cause",
        "aside TO content_id",
    ]
    .map(|names| format!("ALTER TABLE faults_event RENAME COLUMN {names};"))
    .concat();
    connection.execute_batch(&change_places).unwrap();
    let altered = StoreError::OtherShape("faults_event");
    assert_eq!(reader.latest(), Err(altered.clone()));
    assert_eq!(reader.after(0, NonZeroUsize::MIN).err(), Some(altered));
    connection.execute_batch(&change_places).unwrap();
    assert_eq!(reader.latest(), stored);
}

/// How the two are compared is tested where that is done.
#[test]
fn a_table_of_events_or_an_index_of_another_shape_is_refused() {
    for (shape, expected) in [
        (format!("{TABLE};{INDEX}"), Ok(())),
        (
            TABLE.to_owned(),
            Err(StoreError::OtherShape("faults_event")),
        ),
        (
            format!(
                "{};{INDEX}",
                TABLE.replace("    rule TEXT NOT NULL,\n", "    rule TEXT,\n")
            ),
            Err(StoreError::OtherShape("faults_event")),
        ),
        (
            format!("{TABLE};{}", INDEX.replace("(rule, equipment)", "(rule)")),
            Err(StoreError::OtherShape("faults_event")),
        ),
    ] {
        let folder = Folder::new();
        let store = folder.store();
        let other = Connection::open(folder.file()).unwrap();
        other.execute_batch(&shape).unwrap();
        assert_eq!(open_to_record(&store).map(drop), expected);
        assert_eq!(open_to_read(&folder.file()).map(drop), expected);
    }
}

#[test]
fn a_reader_changes_nothing_and_finds_no_table_where_nobody_recorded() {
    let folder = Folder::new();
    let store = folder.store();
    let missing = open_to_read(&folder.file()).map(drop);
    assert_eq!(missing, Err(StoreError::NoTable));
    drop(open_to_record(&store).unwrap());
    let reader = open_to_read(&folder.file()).unwrap();
    let refused = reader.execute("UPDATE faults_event SET session = 2", []);
    assert_eq!(refused.map_err(StoreError::from), Err(StoreError::ReadOnly));
}

#[test]
fn the_tables_of_the_other_crates_are_left_alone() {
    let folder = Folder::new();
    let store = folder.store();
    let other = Connection::open(folder.file()).unwrap();
    other
        .execute_batch("CREATE TABLE points_claim (x); INSERT INTO points_claim VALUES (1)")
        .unwrap();
    drop(open_to_record(&store).unwrap());
    drop(open_to_record(&store).unwrap());
    let rows: i64 = other
        .query_row("SELECT count(*) FROM points_claim", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn an_error_says_what_is_wrong_in_words() {
    let errors = [
        StoreError::Busy,
        StoreError::Full,
        StoreError::ReadOnly,
        StoreError::Gone,
        StoreError::OtherProgram,
        StoreError::OtherShape("faults_event"),
        StoreError::NoTable,
        StoreError::Setting("synchronous"),
        StoreError::NotOpen(Box::new(StoreError::NoTable)),
        StoreError::HeldTooLong(Duration::from_millis(1_500)),
        StoreError::TooMuch,
        StoreError::NoGeneration(Box::new(StoreError::NoTable)),
        StoreError::Replaced,
        StoreError::Unreadable {
            sequence: 7,
            column: "answer",
        },
        StoreError::Sqlite("disk I/O error".to_owned()),
    ];
    let words: std::collections::BTreeSet<_> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(words.len(), errors.len());
    let too_long = StoreError::HeldTooLong(Duration::from_millis(1_500)).to_string();
    assert!(too_long.contains(" longer than 1.5 s "), "{too_long}");
    // The reason of the node's store is the reason here.
    let gone = || Box::new(store::StoreError::Gone);
    for (error, expected) in [
        (
            store::StoreError::NotOpen(gone()),
            StoreError::NotOpen(Box::new(StoreError::Gone)),
        ),
        (
            store::StoreError::NoGeneration(gone()),
            StoreError::NoGeneration(Box::new(StoreError::Gone)),
        ),
    ] {
        let error = StoreError::from(error);
        assert_eq!(error, expected);
        let words = error.to_string();
        assert!(words.ends_with(&StoreError::Gone.to_string()), "{words}");
    }
}
