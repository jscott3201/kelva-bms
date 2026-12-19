//! What goes into the file comes out of it, and what the node did not write is refused.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fs;
use std::num::NonZeroUsize;
use std::sync::Barrier;
use std::time::{SystemTime, UNIX_EPOCH};

use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, RunStart,
};
use proptest::prelude::*;

use super::code::Code;
use super::*;
use crate::event::{AnswerEvent, Evaluated, Lost, RunRecord, StoredEvent, Subject};
use crate::fan::{Folder, equipment, held, rule, start};
use crate::reader::EventReader;

fn event(answer: Answer) -> AnswerEvent {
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
            origin: Duration::from_secs(5),
        },
        frame: 7,
        engine_time: Duration::from_secs(35),
        due: Duration::from_secs(40),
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

/// The events as they are in a file that was closed and opened again.
fn there_and_back(events: &[AnswerEvent]) -> Vec<AnswerEvent> {
    let folder = Folder::new();
    let connection = open_to_record(&folder.file()).unwrap();
    for event in events {
        insert(&connection, event).unwrap();
    }
    drop(connection);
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
        not_running(NotRunning::Loading("no such block".to_owned())),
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
        [origin, engine_time, due] in prop::array::uniform3(any_count().prop_map(Duration::from_nanos)),
        read_at in any_time(),
        (last, not_since) in (prop::option::of(any_time()), prop::option::of(any_time())),
        (continuous, out_of_service_input) in any::<(bool, bool)>(),
        inputs in prop::collection::vec(any_input(), 0..4),
        outputs in prop::collection::vec(any_output(), 0..4),
    ) -> AnswerEvent {
        AnswerEvent {
            session: session.max(1),
            run: RunRecord { number, cause, origin },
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
    let connection = open_to_record(&folder.file()).unwrap();
    insert(&connection, &event(held("x", HoldCause::Stale))).unwrap();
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
    let connection = open_to_record(&folder.file()).unwrap();
    for _ in 0..3 {
        insert(&connection, &event(Answer::Clear)).unwrap();
    }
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
    let connection = open_to_record(&folder.file()).unwrap();
    insert(&connection, &event(held("x", HoldCause::Stale))).unwrap();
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
fn both_kinds_of_connection_have_the_settings_that_keep_an_event() {
    let folder = Folder::new();
    let recorder = open_to_record(&folder.file()).unwrap();
    let reader = open_to_read(&folder.file()).unwrap();
    for connection in [&recorder, &reader] {
        let mode: String = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        for (name, value) in [
            ("synchronous", 2),
            ("foreign_keys", 1),
            ("busy_timeout", 5000),
        ] {
            assert_eq!(check(connection, name, value), Ok(()));
            assert_eq!(
                check(connection, name, value + 7),
                Err(StoreError::Setting(name))
            );
        }
    }
    let refused = insert(&reader, &event(Answer::Clear));
    assert_eq!(refused, Err(StoreError::ReadOnly));
}

/// A database in memory has no write-ahead log, and what is stored in it is nowhere.
#[test]
fn a_database_that_cannot_have_a_write_ahead_log_is_refused() {
    let connection = Connection::open_in_memory().unwrap();
    assert_eq!(
        settle(&connection),
        Err(StoreError::Setting("journal_mode"))
    );
}

/// Every file of the database, by name.
fn files(folder: &Folder) -> Vec<(String, Vec<u8>)> {
    let entries = fs::read_dir(folder.path()).unwrap().map(Result::unwrap);
    let mut files: Vec<_> = entries
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read(entry.path()).unwrap())
        })
        // What the connections share in memory. It holds nothing that is stored.
        .filter(|(name, _)| !name.ends_with("-shm"))
        // A log without anything in it.
        .filter(|(name, bytes)| !(name.ends_with("-wal") && bytes.is_empty()))
        .collect();
    files.sort();
    files
}

fn assert_refused_and_unchanged(folder: &Folder, what: &str) {
    let before = files(folder);
    let refused = open_to_record(&folder.file()).map(drop);
    assert_eq!(refused, Err(StoreError::OtherShape), "{what}");
    let refused = open_to_read(&folder.file()).map(drop);
    assert_eq!(refused, Err(StoreError::OtherShape), "{what}");
    assert!(files(folder) == before, "the file changed: {what}");
}

#[test]
fn a_table_of_another_shape_is_refused_and_the_file_is_left_as_it_is() {
    let with_log = "PRAGMA journal_mode = WAL;";
    let shapes = [
        (
            "another table",
            "CREATE TABLE faults_event (sequence INTEGER)".to_owned(),
        ),
        (
            "a column more",
            TABLE.replace("    inputs TEXT", "    severity TEXT,\n    inputs TEXT") + ";" + INDEX,
        ),
        (
            "a check less",
            TABLE.replace(" CHECK (session > 0)", "") + ";" + INDEX,
        ),
        ("not strict", TABLE.replace(" STRICT", "") + ";" + INDEX),
        ("no index", TABLE.to_owned()),
        (
            "another index",
            format!("{TABLE};{}", INDEX.replace("(rule, equipment)", "(rule)")),
        ),
        (
            "an index more",
            format!("{TABLE};{INDEX};CREATE UNIQUE INDEX one ON faults_event (rule)"),
        ),
        (
            "a trigger",
            format!(
                "{TABLE};{INDEX};CREATE TRIGGER t AFTER INSERT ON faults_event BEGIN DELETE FROM faults_event; END"
            ),
        ),
        (
            "a view",
            "CREATE VIEW faults_event AS SELECT 1 AS sequence".to_owned(),
        ),
        (
            "another case",
            TABLE.replace("TABLE faults_event", "TABLE Faults_Event"),
        ),
        (
            "the name on an index",
            "CREATE TABLE other (x); CREATE INDEX faults_event ON other (x)".to_owned(),
        ),
    ];
    for (what, shape) in shapes {
        for mode in ["", with_log] {
            let folder = Folder::new();
            let other = Connection::open(folder.file()).unwrap();
            other.execute_batch(&format!("{mode}{shape}")).unwrap();
            drop(other);
            assert_refused_and_unchanged(&folder, what);
        }
    }
}

/// The log of a node that lost its power still holds what is not in the file yet.
#[test]
fn a_refused_file_keeps_its_write_ahead_log() {
    let (folder, left) = (Folder::new(), Folder::new());
    let other = Connection::open(folder.file()).unwrap();
    other
        .execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE faults_event (sequence INTEGER)")
        .unwrap();
    for (name, bytes) in files(&folder) {
        fs::write(left.path().join(name), bytes).unwrap();
    }
    assert_eq!(files(&left).len(), 2);
    assert_refused_and_unchanged(&left, "with a log");
}

/// The first start of a node: every crate that stores something opens the same new file.
#[test]
fn connections_that_open_a_new_file_together_all_get_it() {
    for _ in 0..12 {
        let folder = Folder::new();
        let together = Barrier::new(16);
        let opened: Vec<_> = thread::scope(|scope| {
            let openers: Vec<_> = (0..16)
                .map(|_| {
                    scope.spawn(|| {
                        together.wait();
                        open_to_record(&folder.file()).map(drop)
                    })
                })
                .collect();
            let opened = openers.into_iter().map(|opener| opener.join().unwrap());
            opened.collect()
        });
        assert!(opened.iter().all(|opened| *opened == Ok(())), "{opened:?}");
        assert_eq!(read_all(&folder.file()), Ok(vec![]));
    }
}

#[test]
fn a_new_file_that_another_crate_is_writing_to_is_waited_for() {
    let folder = Folder::new();
    let other = Connection::open(folder.file()).unwrap();
    // Not yet with a write-ahead log, so that this one has to switch to it.
    other
        .execute_batch("BEGIN IMMEDIATE; CREATE TABLE points_claim (x)")
        .unwrap();
    thread::scope(|scope| {
        let opener = scope.spawn(|| open_to_record(&folder.file()).map(drop));
        // Without the waiting it is over long before this.
        thread::sleep(PAUSE * 5);
        assert!(!opener.is_finished());
        other.execute_batch("COMMIT").unwrap();
        assert_eq!(opener.join().unwrap(), Ok(()));
    });
}

#[test]
fn a_table_that_another_connection_made_in_the_meantime_is_taken() {
    let folder = Folder::new();
    let mut late = connect(&folder.file(), OpenFlags::SQLITE_OPEN_CREATE).unwrap();
    assert_eq!(has_table(&late), Ok(false));
    let first = open_to_record(&folder.file()).unwrap();
    insert(&first, &event(Answer::Clear)).unwrap();
    assert_eq!(make_table(&mut late), Ok(()));
    insert(&late, &event(Answer::Fault)).unwrap();
    assert_eq!(read_all(&folder.file()).unwrap().len(), 2);
}

#[test]
fn two_rules_on_one_piece_of_equipment_have_a_latest_event_each() {
    let folder = Folder::new();
    let connection = open_to_record(&folder.file()).unwrap();
    let by = |rule: &str, answer| {
        let mut event = event(answer);
        event.subject.rule = rule.to_owned();
        event
    };
    for event in [
        by("B", Answer::Fault),
        by("A", Answer::Fault),
        by("A", Answer::Clear),
    ] {
        insert(&connection, &event).unwrap();
    }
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

#[test]
fn the_tables_of_the_other_crates_are_left_alone() {
    let folder = Folder::new();
    let other = Connection::open(folder.file()).unwrap();
    other
        .execute_batch("CREATE TABLE points_claim (x); INSERT INTO points_claim VALUES (1)")
        .unwrap();
    drop(open_to_record(&folder.file()).unwrap());
    drop(open_to_record(&folder.file()).unwrap());
    let rows: i64 = other
        .query_row("SELECT count(*) FROM points_claim", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn a_file_that_is_no_database_is_an_error_and_stays_as_it_is() {
    let folder = Folder::new();
    let text = "not a database, but a letter that somebody wrote ".repeat(100);
    fs::write(folder.file(), &text).unwrap();
    for refused in [
        open_to_record(&folder.file()).map(drop),
        open_to_read(&folder.file()).map(drop),
        open_to_record(folder.path()).map(drop),
        open_to_record(&folder.path().join("missing/node.db")).map(drop),
    ] {
        assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
    }
    assert_eq!(fs::read_to_string(folder.file()).unwrap(), text);
}

#[test]
fn a_name_that_looks_like_a_url_is_the_name_of_a_file() {
    // As a URL this would be a database in memory, and every event would be gone with the process.
    let path = Path::new("file:kelva-faults-no-such-folder/node.db?mode=memory");
    let refused = open_to_record(path).map(drop);
    assert!(matches!(refused, Err(StoreError::Sqlite(_))), "{refused:?}");
}

#[test]
fn an_error_says_what_is_wrong_in_words() {
    let errors = [
        StoreError::Busy,
        StoreError::Full,
        StoreError::ReadOnly,
        StoreError::Gone,
        StoreError::OtherShape,
        StoreError::NoTable,
        StoreError::Setting("synchronous"),
        StoreError::Unreadable {
            sequence: 7,
            column: "answer",
        },
        StoreError::Sqlite("disk I/O error".to_owned()),
    ];
    let words: std::collections::BTreeSet<_> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(words.len(), errors.len());
}
