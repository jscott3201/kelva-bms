//! Everything that a rule can say, in the words of the API.

use std::collections::BTreeSet;
use std::time::Duration;

use kelva_faults::event::{Evaluated, StoredEvent, StoredState, StoredStateCode};
use kelva_faults::recorder::{Now, Status, Unknown, WriteError};
use kelva_faults::store::StoreError;
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, Parked, RunStart,
};
use serde_json::{Value as Json, json};

use super::stored;
use crate::answer::fault::{FaultEvent, RuleAnswer};
use crate::answer::recording::{EventLog, StoreCause, StoreTrouble};
use crate::tests::document::check_schema;
use crate::tests::support::*;

/// An event that says this, as the API shows it.
fn shown(event: &StoredEvent) -> Json {
    let shown = serde_json::to_value(FaultEvent::new(event)).unwrap();
    check_schema(&shown, "FaultEvent");
    shown
}

fn any_event() -> StoredEvent {
    let mut site = Site::new();
    site.until_clear();
    stored(&site, 3)
}

fn held(cause: HoldCause) -> HeldInput {
    HeldInput {
        input: FAN_STATUS.into(),
        cause,
    }
}

#[test]
fn every_reason_for_no_judgement_has_its_own_code_and_none_says_clear() {
    let mut event = any_event();
    let waiting = json!({"input": FAN_STATUS, "cause": "stale"});
    let message = json!({"untrusted": "no such block", "is_cut": null});
    let warming = |overdue| {
        NotEvaluated::NotRunning(NotRunning::Warming {
            waiting_for: held(HoldCause::Stale),
            overdue,
        })
    };
    let parked = |why| NotEvaluated::NotRunning(NotRunning::Parked(why));
    for (reason, expected) in [
        (
            NotEvaluated::NotRunning(NotRunning::Loading),
            json!({"code": "loading"}),
        ),
        (
            parked(Parked::ClockOutOfRange("no such block".into())),
            json!({"code": "parked", "because": "clock_out_of_range", "engine_message": message}),
        ),
        (
            parked(Parked::Panicked),
            json!({"code": "parked", "because": "panicked", "engine_message": null}),
        ),
        (
            parked(Parked::EngineNotBuilt("no such block".into())),
            json!({"code": "parked", "because": "engine_not_built", "engine_message": message}),
        ),
        (
            parked(Parked::EngineBuildStalled),
            json!({"code": "parked", "because": "engine_build_stalled", "engine_message": null}),
        ),
        (
            parked(Parked::ProgramUnreadable),
            json!({"code": "parked", "because": "program_unreadable", "engine_message": null}),
        ),
        (
            warming(false),
            json!({"code": "warming", "waiting_for": waiting}),
        ),
        (
            warming(true),
            json!({"code": "unable_to_start", "waiting_for": waiting}),
        ),
        (
            NotEvaluated::InputHeld(held(HoldCause::Stale)),
            json!({"code": "input_held", "held": waiting}),
        ),
        (NotEvaluated::Restarted, json!({"code": "restarted"})),
        (
            NotEvaluated::EngineRefused("no such block".into()),
            json!({"code": "engine_refused", "engine_message": message}),
        ),
    ] {
        event.event.answer = Answer::NotEvaluated(reason);
        assert_eq!(
            shown(&event)["answer"],
            json!({"says": "not_evaluated", "reason": expected, "out_of_service_input": false})
        );
    }
}

#[test]
fn every_cause_of_a_held_input_has_its_own_word() {
    let mut event = any_event();
    let causes = [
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
    for (cause, word) in causes {
        event.event.answer = Answer::NotEvaluated(NotEvaluated::InputHeld(held(cause)));
        assert_eq!(shown(&event)["answer"]["reason"]["held"]["cause"], word);
    }
    let words: BTreeSet<_> = causes.iter().map(|(_, word)| word).collect();
    assert_eq!(words.len(), causes.len());
}

#[test]
fn every_beginning_of_a_run_has_its_own_word() {
    let mut event = any_event();
    for (cause, word) in [
        (RunStart::Load, "load"),
        (RunStart::Restored, "restored"),
        (RunStart::InputsBack, "inputs_back"),
        (RunStart::FrameMissed, "frame_missed"),
        (RunStart::FrameLate, "frame_late"),
        (RunStart::ClockStep, "clock_step"),
        (RunStart::InputGap, "input_gap"),
        (RunStart::Panicked, "panicked"),
        (RunStart::NotContinuous, "not_continuous"),
    ] {
        event.event.run.cause = cause;
        assert_eq!(shown(&event)["run"]["began_because"], word);
    }
}

/// A gap is never shown shorter than it was.
#[test]
fn everything_that_can_become_of_a_stored_state_has_its_own_word_and_a_gap_only_where_one_counts() {
    let mut event = any_event();
    let gap = Some(PERIOD + Duration::from_nanos(1));
    for (code, gap, word, gap_ms) in [
        (StoredStateCode::Restored, gap, "restored", json!(5001)),
        (
            StoredStateCode::ClassStartsFresh,
            None,
            "class_starts_fresh",
            Json::Null,
        ),
        (StoredStateCode::NoSnapshot, None, "no_snapshot", Json::Null),
        (StoredStateCode::Damaged, None, "damaged", Json::Null),
        (
            StoredStateCode::NotTheLastStop,
            None,
            "not_the_last_stop",
            Json::Null,
        ),
        (
            StoredStateCode::OtherEngineVersion,
            None,
            "other_engine_version",
            Json::Null,
        ),
        (
            StoredStateCode::OtherInstance,
            None,
            "other_instance",
            Json::Null,
        ),
        (
            StoredStateCode::RefusedByEngine,
            None,
            "refused_by_engine",
            Json::Null,
        ),
        (StoredStateCode::GapUnknown, None, "gap_unknown", Json::Null),
        (
            StoredStateCode::GapTooLong,
            gap,
            "gap_too_long",
            json!(5001),
        ),
    ] {
        event.event.run.stored_state = Some(StoredState { code, gap });
        let expected = json!({"code": word, "gap_ms": gap_ms});
        assert_eq!(shown(&event)["run"]["stored_state"], expected);
    }
    event.event.run.stored_state = None;
    assert_eq!(shown(&event)["run"]["stored_state"], Json::Null);
}

#[test]
fn a_recorded_value_keeps_its_kind_and_says_that_its_unit_is_not_known() {
    let mut event = any_event();
    let name = "Outside_Air_Temperature";
    for (value, expected) in [
        (
            Value::Number(-0.1),
            json!({"kind": "number", "number": -0.1, "unit": "not_recorded"}),
        ),
        // JSON would make null of these, and null is no value.
        (
            Value::Number(f64::NAN),
            json!({"kind": "not_finite", "number": "NaN"}),
        ),
        (
            Value::Number(f64::NEG_INFINITY),
            json!({"kind": "not_finite", "number": "-inf"}),
        ),
        (
            Value::Boolean(true),
            json!({"kind": "boolean", "boolean": true}),
        ),
        (
            Value::Multistate(2),
            json!({"kind": "multistate", "state": 2}),
        ),
        (
            Value::Text(FieldText::new("on")),
            json!({"kind": "text", "text": {"untrusted": "on", "is_cut": null}}),
        ),
    ] {
        event.event.outputs = vec![Output {
            name: name.into(),
            value: value.clone(),
        }];
        event.event.inputs = vec![InputRecord {
            name: name.into(),
            value: Some(value),
            quality: Some(Quality::Ok),
            flags: Some(DeviceFlags {
                in_alarm: true,
                fault: false,
                overridden: true,
                out_of_service: false,
            }),
        }];
        let event = shown(&event);
        assert_eq!(event["outputs"][0]["value"], expected);
        assert_eq!(
            event["inputs"][0],
            json!({
                "name": name,
                "quality": "ok",
                "value": expected,
                "flags": {
                    "in_alarm": true,
                    "device_reports_fault": false,
                    "overridden": true,
                    "out_of_service": false,
                },
            })
        );
    }
}

#[test]
fn an_input_without_a_value_says_what_was_wrong_with_its_point() {
    let mut event = any_event();
    for (quality, word) in [
        (Some(Quality::Stale), json!("stale")),
        (Some(Quality::Bad), json!("bad")),
        (Some(Quality::Down), json!("down")),
        (Some(Quality::Disabled), json!("disabled")),
        (Some(Quality::NeverRead), json!("never_read")),
        (None, Json::Null),
    ] {
        event.event.inputs = vec![InputRecord {
            name: FAN_STATUS.into(),
            value: None,
            quality,
            flags: None,
        }];
        assert_eq!(
            shown(&event)["inputs"][0],
            json!({"name": FAN_STATUS, "quality": word, "value": null, "flags": null})
        );
    }
}

#[test]
fn a_rule_tells_how_its_recording_goes() {
    let mut status = Status {
        session: Some(7),
        now: Now::Unknown(Unknown::Ended),
        evaluated: Evaluated {
            last: Some(start()),
            not_since: Some(start() + PERIOD),
        },
        frames_dropped: 1,
        frames_refused: 2,
        events_waiting: 3,
        events_lost: 4,
        storage_fails: false,
        last_error: None,
        file_is_gone: true,
    };
    for (error, word, table) in [
        (StoreError::Busy, "busy", None),
        (StoreError::Full, "disk_full", None),
        (StoreError::ReadOnly, "read_only", None),
        (StoreError::Gone, "gone", None),
        (
            StoreError::OtherShape("base_journal"),
            "wrong_file",
            Some("base_journal"),
        ),
        (StoreError::OtherProgram, "wrong_file", None),
        (StoreError::NoTable, "wrong_file", None),
        (StoreError::Setting("journal_mode"), "failed", None),
        // Why the file could not be opened again.
        (
            StoreError::NotOpen(Box::new(StoreError::Gone)),
            "gone",
            None,
        ),
        // Why the store has not taken the generation, also when that is a connection that could not be opened.
        (
            StoreError::NoGeneration(Box::new(StoreError::Busy)),
            "busy",
            None,
        ),
        (
            StoreError::NoGeneration(Box::new(StoreError::NotOpen(Box::new(StoreError::Full)))),
            "disk_full",
            None,
        ),
        (
            StoreError::HeldTooLong(Duration::from_secs(2)),
            "took_too_long",
            None,
        ),
        (StoreError::TooMuch, "failed", None),
        (StoreError::Replaced, "failed", None),
        (
            StoreError::Unreadable {
                sequence: 5,
                what: "inputs",
            },
            "failed",
            None,
        ),
        // Its words are for the log of the node.
        (
            StoreError::Sqlite("no such table: x".to_owned()),
            "failed",
            None,
        ),
    ] {
        let at = start() + PERIOD * 2;
        status.last_error = Some(WriteError { error, at });
        let rule = RuleAnswer::new(RULE, equipment(1), &status);
        let rule = serde_json::to_value(rule).unwrap();
        check_schema(&rule, "Rule");
        assert_eq!(
            rule,
            json!({
                "rule": RULE,
                "equipment": equipment(1).to_string(),
                "session": 7,
                "now": {"is": "unknown", "because": {"code": "ended"}},
                "last_evaluated_at": "2027-01-15T08:00:00.000000Z",
                "not_evaluated_since": "2027-01-15T08:00:05.000000Z",
                "recording": {
                    "events_waiting": 3,
                    "events_lost": 4,
                    "frames_dropped": 1,
                    "frames_refused": 2,
                    "file_is_gone": true,
                    "last_error": {
                        "cause": word,
                        "table": table,
                        "at": "2027-01-15T08:00:10.000000Z",
                    },
                },
            })
        );
    }
}

/// A rule that runs, and whose events all reach the disk.
fn all_is_well() -> Status {
    Status {
        session: Some(1),
        now: Now::Says {
            answer: Answer::Clear,
            out_of_service_input: false,
            read_at: start(),
        },
        evaluated: Evaluated {
            last: Some(start()),
            not_since: None,
        },
        frames_dropped: 0,
        frames_refused: 0,
        events_waiting: 0,
        events_lost: 0,
        storage_fails: false,
        last_error: None,
        file_is_gone: false,
    }
}

fn answer(status: &Status) -> RuleAnswer {
    RuleAnswer::new(RULE, equipment(1), status)
}

#[test]
fn whatever_changes_of_a_rule_or_its_recording_is_news_but_for_the_time_of_its_frames() {
    let before = all_is_well();
    let later = start() + PERIOD;
    let mut next_frame = all_is_well();
    next_frame.evaluated.last = Some(later);
    next_frame.now = Now::Says {
        answer: Answer::Clear,
        out_of_service_input: false,
        read_at: later,
    };
    assert!(answer(&next_frame).says_the_same_as(&answer(&before)));

    let failed = |error, at| Some(WriteError { error, at });
    type Change = fn(&mut Status);
    let changes: [(&str, Change); 10] = [
        ("session", |status| status.session = Some(2)),
        ("now", |status| {
            status.now = Now::Unknown(Unknown::Ended);
        }),
        ("answer", |status| {
            status.now = Now::Says {
                answer: Answer::Fault,
                out_of_service_input: false,
                read_at: start(),
            };
        }),
        ("by hand", |status| {
            status.now = Now::Says {
                answer: Answer::Clear,
                out_of_service_input: true,
                read_at: start(),
            };
        }),
        ("not since", |status| {
            status.evaluated.not_since = Some(start());
        }),
        ("dropped", |status| status.frames_dropped = 1),
        ("refused", |status| status.frames_refused = 1),
        ("waiting", |status| status.events_waiting = 1),
        ("lost", |status| status.events_lost = 1),
        ("gone", |status| status.file_is_gone = true),
    ];
    for (name, change) in changes {
        let mut after = all_is_well();
        change(&mut after);
        assert!(!answer(&after).says_the_same_as(&answer(&before)), "{name}");
    }
    let mut first = all_is_well();
    first.last_error = failed(StoreError::Busy, start());
    assert!(!answer(&first).says_the_same_as(&answer(&before)));
    for (error, at) in [(StoreError::Full, start()), (StoreError::Busy, later)] {
        let mut second = all_is_well();
        second.last_error = failed(error, at);
        assert!(!answer(&second).says_the_same_as(&answer(&first)));
    }
}

#[test]
fn what_stands_beside_an_event_is_what_its_own_rule_says_now() {
    let say = |answer| {
        let mut status = all_is_well();
        status.now = Now::Says {
            answer,
            out_of_service_input: false,
            read_at: start(),
        };
        status
    };
    let rules = [
        RuleAnswer::new(RULE, equipment(1), &say(Answer::Clear)),
        RuleAnswer::new(RULE, equipment(2), &say(Answer::Fault)),
        RuleAnswer::new("another.rule", equipment(3), &say(Answer::Clear)),
    ];
    let mut event = any_event();
    let mut now_of = |rule: &str, number| {
        event.event.subject.rule = rule.into();
        event.event.subject.equipment = equipment(number);
        serde_json::to_value(RuleAnswer::now_of(&FaultEvent::new(&event), &rules)).unwrap()
    };
    assert_eq!(now_of(RULE, 1)["answer"]["says"], "clear");
    assert_eq!(now_of(RULE, 2)["answer"]["says"], "fault");
    assert_eq!(now_of("another.rule", 3)["answer"]["says"], "clear");
    let nothing = json!({"is": "unknown", "because": {"code": "no_such_rule"}});
    for (rule, number) in [(RULE, 3), ("another.rule", 1), ("a.third.rule", 1)] {
        assert_eq!(now_of(rule, number), nothing, "{rule} {number}");
    }
}

#[test]
fn the_events_are_all_stored_only_when_nothing_is_wrong_with_any_recording() {
    let well = all_is_well();
    let log = |trouble, rules: &[&Status]| {
        let rules: Vec<_> = rules.iter().map(|status| answer(status)).collect();
        let log = serde_json::to_value(EventLog::new(trouble, &rules)).unwrap();
        check_schema(&log, "EventLog");
        log
    };
    let all_stored = json!({"is": "all_stored"});
    assert_eq!(log(None, &[]), all_stored);
    assert_eq!(log(None, &[&well, &well]), all_stored);
    // These say that something was wrong once, and that the engine did not run. No event is missing for that.
    let mut once = all_is_well();
    once.frames_refused = 3;
    once.last_error = Some(WriteError {
        error: StoreError::Busy,
        at: start(),
    });
    assert_eq!(log(None, &[&once]), all_stored);

    let not_all_stored = |[waiting, lost, dropped]: [u64; 3], is_gone: bool| {
        json!({
            "is": "not_all_stored",
            "events_waiting": waiting,
            "events_lost": lost,
            "frames_dropped": dropped,
            "file_is_gone": is_gone,
        })
    };
    let mut bad = [(); 4].map(|()| all_is_well());
    bad[0].events_waiting = 2;
    bad[1].events_lost = 3;
    bad[2].frames_dropped = 4;
    bad[3].file_is_gone = true;
    assert_eq!(
        log(None, &[&well, &bad[0]]),
        not_all_stored([2, 0, 0], false)
    );
    assert_eq!(
        log(None, &[&bad[1], &well]),
        not_all_stored([0, 3, 0], false)
    );
    assert_eq!(log(None, &[&bad[2]]), not_all_stored([0, 0, 4], false));
    assert_eq!(
        log(None, &[&well, &bad[3]]),
        not_all_stored([0, 0, 0], true)
    );
    let all: Vec<_> = bad.iter().chain(&bad).collect();
    assert_eq!(log(None, &all), not_all_stored([4, 6, 8], true));

    let unavailable = json!({"is": "unavailable", "cause": "busy", "table": null});
    assert_eq!(log(Some(StoreCause::Busy.into()), &[&well]), unavailable);
    assert_eq!(log(Some(StoreCause::Busy.into()), &all), unavailable);
    let altered = StoreTrouble::from(&StoreError::OtherShape("base_journal"));
    let unavailable = json!({"is": "unavailable", "cause": "wrong_file", "table": "base_journal"});
    assert_eq!(log(Some(altered), &[&well]), unavailable);
}

#[test]
fn how_often_the_engine_refused_before_an_event_is_told() {
    let mut event = any_event();
    event.event.refused = 5;
    assert_eq!(shown(&event)["frames_refused"], 5);
}
