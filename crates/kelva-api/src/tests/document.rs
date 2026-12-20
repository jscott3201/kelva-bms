//! The OpenAPI document, the list of operations and what the node does: three times the same.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use kelva_points::sample::Value as PointValue;
use serde_json::{Value, json};

use super::schema::wrong;
use super::support::*;
use crate::catalog::{FOR_ANY_REQUEST, OPERATIONS, Operation};
use crate::limits::{Limits, MOST_HEAD_BYTES, MOST_HEAD_FIELDS, PAGE};
use crate::openapi::{Examples, document};
use crate::problem::{Code, Problem};

/// Set this to write the document anew instead of comparing it.
const WRITE: &str = "KELVA_WRITE_OPENAPI";

fn plain() -> &'static Value {
    static DOCUMENT: OnceLock<Value> = OnceLock::new();
    DOCUMENT.get_or_init(|| document(&Examples::default()))
}

/// The operation at a path with its parts filled in.
fn operation_at(path: &str) -> &'static Operation {
    let path = path.split('?').next().unwrap();
    let fits = |operation: &&Operation| {
        let (asked, declared) = (path.split('/'), operation.path.split('/'));
        asked.clone().count() == declared.clone().count()
            && asked
                .zip(declared)
                .all(|(asked, declared)| declared.starts_with('{') || asked == declared)
    };
    let found = OPERATIONS.iter().find(fits);
    found.unwrap_or_else(|| panic!("no operation at {path}"))
}

/// Checks that the document allows this answer to a `GET` of `path`.
pub fn check(path: &str, answer: &Answer) {
    let operation = operation_at(path);
    let described = &plain()["paths"][operation.path]["get"]["responses"];
    let described = &described[answer.status.to_string()]["content"];
    let kind = answer.header("content-type").unwrap();
    let schema = &described[kind]["schema"];
    assert!(
        schema.is_object(),
        "{} does not say that it answers {} as {kind}",
        operation.name,
        answer.status
    );
    if answer.status != 200 {
        let code = answer.code();
        let mut declared = operation.errors.iter().chain(FOR_ANY_REQUEST);
        let is_declared = declared.any(|declared| declared.as_str() == code);
        assert!(is_declared, "{} does not declare {code}", operation.name);
    }
    if kind != "text/event-stream" {
        let wrong = wrong(&answer.json(), schema, plain());
        assert_eq!(wrong, None, "{path}");
    }
}

/// Checks that the document names this message and allows its data.
pub fn check_message(said: &Said) {
    let stream = &plain()["paths"]["/api/v0/stream"]["get"]["responses"]["200"]["content"];
    let schema = &stream["text/event-stream"]["x-messages"][&said.event];
    assert!(schema.is_object(), "{} is not declared", said.event);
    assert_eq!(wrong(&said.data, schema, plain()), None, "{}", said.event);
}

/// Checks a value against one of the schemas of the document.
pub fn check_schema(value: &Value, name: &str) {
    let schema = json!({"$ref": format!("#/components/schemas/{name}")});
    assert_eq!(wrong(value, &schema, plain()), None);
}

#[tokio::test(start_paused = true)]
async fn every_operation_has_its_route_and_no_other_method_gets_in() {
    let site = Site::new();
    let mut api = Api::new(&site);
    for operation in OPERATIONS {
        let path = operation.path.replace("{id}", &point(STATUS).to_string());
        for method in ["POST", "PUT", "PATCH", "DELETE", "OPTIONS", "TRACE", "FOO"] {
            let request = format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\nContent-Type: application/json\r\n\r\n"
            );
            let answer = api.send(request).await;
            assert_eq!(answer.code(), "method-not-allowed", "{method} {path}");
            assert_eq!(answer.header("allow"), Some("GET,HEAD"));
        }
        let head = format!("HEAD {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\n\r\n");
        let answer = api.send(head).await;
        assert_eq!((answer.status, answer.body.len()), (200, 0), "{path}");
        assert_eq!(answer.header("content-type"), Some(operation.media_type));
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_not_in_the_list_is_not_there() {
    let site = Site::new();
    let mut api = Api::new(&site);
    let id = point(STATUS);
    for path in [
        "/".to_owned(),
        "/api".to_owned(),
        "/api/v0".to_owned(),
        "/api/v0/".to_owned(),
        "/api/v0/points/".to_owned(),
        "/api/v0/events/1".to_owned(),
        "/api/v0/claims".to_owned(),
        "/api/v0/openapi.json".to_owned(),
        "/mcp".to_owned(),
        "/API/V0/POINTS".to_owned(),
        "//api/v0/points".to_owned(),
        "/api/v0/points/../points".to_owned(),
        "/api/v0/%70oints".to_owned(),
        format!("/api/v0/points/{id}/"),
        format!("/api/v0/points/{id}/commands"),
        "*".to_owned(),
    ] {
        let answer = api.send(get(&path)).await;
        assert_eq!(answer.code(), "no-such-operation", "{path}");
        assert_eq!(answer.status, 404);
    }
}

#[test]
fn the_document_has_the_operations_of_the_list_and_no_more() {
    let described: BTreeSet<(String, String, String)> = plain()["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, methods)| {
            methods.as_object().unwrap().iter().map(|(method, says)| {
                let name = says["operationId"].as_str().unwrap().to_owned();
                (path.clone(), method.clone(), name)
            })
        })
        .collect();
    let listed: BTreeSet<_> = OPERATIONS
        .iter()
        .map(|operation| {
            let method = format!("{:?}", operation.method).to_lowercase();
            (operation.path.to_owned(), method, operation.name.to_owned())
        })
        .collect();
    assert_eq!(described, listed);
    assert_eq!(listed.len(), OPERATIONS.len());
}

#[test]
fn codes_are_unique_and_every_one_can_be_met() {
    let names: BTreeSet<_> = Code::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(names.len(), Code::ALL.len());
    // These are for requests that are for no operation, or that change something.
    let elsewhere = [
        Code::NoSuchOperation,
        Code::MethodNotAllowed,
        Code::NotJson,
        Code::BodyTooSlow,
        Code::InvalidBody,
    ];
    let declared = OPERATIONS.iter().flat_map(|operation| operation.errors);
    let declared = declared.chain(FOR_ANY_REQUEST).chain(&elsewhere);
    let declared: BTreeSet<_> = declared.copied().collect();
    assert_eq!(declared, Code::ALL.iter().copied().collect());
}

#[test]
fn every_code_gives_a_problem_document_with_its_own_status() {
    for &code in Code::ALL {
        let problem: Value = serde_json::from_slice(&Problem::new(code, "Why.").to_json()).unwrap();
        assert_eq!(
            problem,
            json!({
                "type": format!("https://kelva.example/errors/{}", code.as_str()),
                "title": code.title(),
                "status": code.status(),
                "code": code.as_str(),
                "detail": "Why.",
                "sent_to_device": false,
            })
        );
        assert!((400..600).contains(&code.status()), "{code:?}");
        check_schema(&problem, "Problem");
    }
}

/// A site with a few points on which something happens, and what the API says to it.
async fn examples() -> Examples {
    let mut site = Site::of(
        records()
            .into_iter()
            .filter(|record| {
                [COMMAND, STATUS, SUPPLY_AIR]
                    .map(point)
                    .contains(&record.id)
            })
            .collect(),
    );
    let mut examples = Examples::default();
    site.until_clear();
    let mut api = Api::new(&site);
    let clear = api.get("/api/v0/events?after=2&limit=1").await.json();
    let last_id = clear["events"][0]["id"].as_str().unwrap().to_owned();
    site.until_fault();
    site.take(SUPPLY_AIR, PointValue::Number(14.5));
    // A client that comes back: how everything stands, the event that it missed, and what changes then.
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    follower.expect("snapshot").await;
    follower.expect("fault_event").await;
    site.take(SUPPLY_AIR, PointValue::Number(14.25));
    follower.expect("changes").await;
    api.stop();
    follower.expect("closing").await;
    let session = String::from_utf8(follower.raw).unwrap();
    examples.answers.insert("stream.follow", session.into());

    let id = point(SUPPLY_AIR);
    let mut api = Api::new(&site);
    for (name, path) in [
        ("points.list", "/api/v0/points?limit=2".to_owned()),
        ("points.read", format!("/api/v0/points/{id}")),
        ("events.list", "/api/v0/events?after=3".to_owned()),
    ] {
        let answer = api.get(&path).await;
        assert_eq!(answer.status, 200, "{path}");
        examples.answers.insert(name, answer.json());
    }
    let nowhere = point(NOWHERE);
    for (code, path) in [
        (Code::InvalidId, "/api/v0/points/fan".to_owned()),
        (Code::UnknownPoint, format!("/api/v0/points/{nowhere}")),
        (Code::UnknownParameter, "/api/v0/points?page=2".to_owned()),
        (Code::InvalidParameter, "/api/v0/points?limit=0".to_owned()),
        (Code::UnknownEvent, "/api/v0/events?after=9".to_owned()),
    ] {
        let answer = api.get(&path).await;
        assert_eq!(answer.code(), code.as_str());
        examples.problems.insert(code, answer.json());
    }
    examples
}

#[tokio::test(start_paused = true)]
async fn the_document_that_is_checked_in_is_current() {
    let mut text = serde_json::to_string_pretty(&document(&examples().await)).unwrap();
    text.push('\n');
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
    if std::env::var_os(WRITE).is_some() {
        fs::write(&path, &text).unwrap();
    }
    let checked_in = fs::read_to_string(&path).unwrap_or_default();
    let same = checked_in
        .lines()
        .zip(text.lines())
        .take_while(|(old, new)| old == new);
    let line = same.count() + 1;
    assert!(
        checked_in == text,
        "crates/kelva-api/openapi.json is out of date from line {line} on. Write it anew with \
         {WRITE}=1 cargo nextest run -p kelva-api the_document_that_is_checked_in_is_current"
    );
}

#[tokio::test(start_paused = true)]
async fn the_bounds_that_the_texts_and_the_guide_name_are_the_real_ones() {
    let limits = Limits::default();
    assert_eq!(limits.heartbeat, Duration::from_secs(15));
    assert_eq!(limits.slow_reader, Duration::from_secs(10));
    assert_eq!(limits.tick, Duration::from_secs(1));
    assert_eq!(limits.accept_time, Duration::from_secs(30));
    assert_eq!(limits.stop_time, Duration::from_secs(5));
    assert_eq!(limits.silent_after, Duration::from_secs(5));
    assert_eq!(limits.store_time, Duration::from_secs(8));
    assert_eq!(limits.head_time, Duration::from_secs(10));
    assert_eq!(limits.request_time, Duration::from_secs(60));
    assert_eq!((limits.streams, limits.connections), (8, 128));
    assert_eq!((MOST_HEAD_BYTES, MOST_HEAD_FIELDS), (64 * 1024, 256));
    assert_eq!(PAGE.get(), 100);
}
