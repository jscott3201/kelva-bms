//! Everything that a rule can say, in the words of the API.

use std::collections::BTreeSet;

use kelva_faults::event::{Evaluated, StoredEvent};
use kelva_faults::recorder::{Now, Status, Unknown, WriteError};
use kelva_faults::store::StoreError;
use kelva_points::sample::{DeviceFlags, Value};
use kelva_points::table::Quality;
use kelva_points::text::FieldText;
use kelva_runtime::continuity::{Break, Reason};
use kelva_runtime::frame::{
    Answer, HeldInput, HoldCause, InputRecord, NotEvaluated, NotRunning, Output, RunStart,
};
use serde_json::{Value as Json, json};

use super::stored;
use crate::answer::fault::{FaultEvent, RuleAnswer};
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
    for (reason, expected) in [
        (
            NotEvaluated::NotRunning(NotRunning::Loading("no such block".into())),
            json!({"code": "loading", "engine_message": message}),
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
        (RunStart::InputsBack, "inputs_back"),
        (RunStart::NotContinuous(Reason::Missed), "frame_missed"),
        (RunStart::NotContinuous(Reason::Unplaced), "frame_late"),
        (
            RunStart::NotContinuous(Reason::Pending(Break::ClockStep)),
            "clock_step",
        ),
        (
            RunStart::NotContinuous(Reason::Continuous),
            "not_continuous",
        ),
    ] {
        event.event.run.cause = cause;
        assert_eq!(shown(&event)["run"]["began_because"], word);
    }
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
        session: 7,
        now: Now::Unknown(Unknown::Ended),
        evaluated: Evaluated {
            last: Some(start()),
            not_since: Some(start() + PERIOD),
        },
        frames_dropped: 1,
        frames_refused: 2,
        events_waiting: 3,
        events_lost: 4,
        last_error: None,
        file_is_gone: true,
    };
    for (error, word) in [
        (StoreError::Busy, "busy"),
        (StoreError::Full, "disk_full"),
        (StoreError::ReadOnly, "read_only"),
        (StoreError::Gone, "gone"),
        (StoreError::OtherShape, "wrong_file"),
        (StoreError::NoTable, "wrong_file"),
        (StoreError::Setting("journal_mode"), "failed"),
        (
            StoreError::Unreadable {
                sequence: 5,
                column: "inputs",
            },
            "failed",
        ),
        // Its words are for the log of the node.
        (StoreError::Sqlite("no such table: x".to_owned()), "failed"),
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
                    "last_error": {"cause": word, "at": "2027-01-15T08:00:10.000000Z"},
                },
            })
        );
    }
}

#[test]
fn how_often_the_engine_refused_before_an_event_is_told() {
    let mut event = any_event();
    event.event.refused = 5;
    assert_eq!(shown(&event)["frames_refused"], 5);
}
