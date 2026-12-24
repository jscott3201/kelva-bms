//! What a body may look like. The parser and the OpenAPI document are made from the same types, by two libraries
//! that do not know of each other.

use std::time::UNIX_EPOCH;

use axum::body::Body;
use kelva_base::id::ClaimId;
use serde::de::DeserializeOwned;
use serde_json::Map;

use super::*;
use crate::answer::claim::WriterAnswer;
use crate::body;
use crate::request::{CommandBody, ReleaseBody};
use crate::tests::document;

/// Each place in `body`, as a JSON pointer. The first is the whole.
fn places(body: &Json) -> Vec<String> {
    let mut places = vec![String::new()];
    for (name, part) in body.as_object().into_iter().flatten() {
        let inside = places_of_part(name, part);
        places.extend(inside);
    }
    places
}

fn places_of_part(name: &str, part: &Json) -> impl Iterator<Item = String> {
    let name = format!("/{name}");
    places(part)
        .into_iter()
        .map(move |place| format!("{name}{place}"))
}

/// What could stand in the place of `part`, right or wrong.
fn others(part: &Json) -> Vec<Json> {
    let mut others = vec![
        json!(null),
        json!(true),
        json!(0),
        json!(1.5),
        json!(-1),
        json!("x"),
        json!([]),
        json!({}),
        json!([part]),
        json!({"kind": part}),
    ];
    match part {
        Json::String(text) => {
            let alone = [(text.clone(), Json::Null)];
            others.push(Map::from_iter(alone).into());
        }
        Json::Object(parts) => {
            others.push(parts.values().cloned().collect());
            for name in parts.keys() {
                let mut fewer = parts.clone();
                fewer.remove(name);
                others.push(fewer.into());
            }
            let mut more = parts.clone();
            more.insert("more".into(), json!(1));
            others.push(more.into());
        }
        _ => {}
    }
    others
}

/// Tries `body` with each part of it made into something else, and gives how many of them were taken.
async fn the_parser_and_the_document_agree<T: DeserializeOwned>(path: &str, body: Json) -> usize {
    let mut taken = 0;
    for place in places(&body) {
        for other in others(body.pointer(&place).unwrap()) {
            let mut changed = body.clone();
            *changed.pointer_mut(&place).unwrap() = other;
            let wrong = document::wrong_in_body(path, &changed);
            let bytes = Body::from(changed.to_string());
            let parsed = body::json::<T>(bytes, &Limits::default()).await;
            assert_eq!(parsed.is_ok(), wrong.is_none(), "{changed} {wrong:?}");
            taken += usize::from(parsed.is_ok());
        }
    }
    taken
}

#[tokio::test]
async fn a_body_is_taken_in_the_forms_that_the_document_shows_and_in_no_other() {
    let path = commands_of(point(SETPOINT));
    let value = |value| with(turn(true), "/value", value);
    for command in [
        with(to(21.0), "/ends", json!({"after_ms": 5000})),
        with(to(21.0), "/ends", json!({"at": "2027-01-15T10:00:00Z"})),
        turn(true),
        value(json!({"kind": "multistate", "state": 2})),
        value(json!({"kind": "text", "text": "closed"})),
    ] {
        let taken = the_parser_and_the_document_agree::<CommandBody>(&path, command).await;
        assert!(taken > 0);
    }
    let path = format!("/api/v0/claims/{}/release", nobodys_claim());
    let release = json!({"by": "Ada", "reason": "It is warm enough."});
    let taken = the_parser_and_the_document_agree::<ReleaseBody>(&path, release).await;
    assert!(taken > 0);
}

/// The answer is to have the name. A log line about one of these is not.
#[test]
fn a_body_and_an_answer_can_be_printed_without_the_name_in_them() {
    let release = json!({"by": "Ada", "reason": null});
    let release: ReleaseBody = serde_json::from_value(release).unwrap();
    let command: CommandBody =
        serde_json::from_value(with(turn(true), "/by", "Ada".into())).unwrap();
    let shown = format!("{command:?} {command:#?} {release:?} {release:#?}");
    let asked = release.of(ClaimId::mint(UNIX_EPOCH, [1; 10]).unwrap());
    let answer = WriterAnswer::from(&asked.unwrap_or_else(|_| panic!("it is a name")).by);
    let shown = format!("{shown} {answer:?} {answer:#?}");
    assert_eq!(shown.matches("[personal]").count(), 6, "{shown}");
    assert!(!shown.contains("Ada"), "{shown}");
    assert!(serde_json::to_string(&answer).unwrap().contains("Ada"));
}
