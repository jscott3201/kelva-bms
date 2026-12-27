//! The OpenAPI document, the list of operations and what the node does: three times the same.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use kelva_base::id::ClaimId;
use kelva_points::sample::Value as PointValue;
use serde_json::{Value, json};

use super::schema::wrong;
use super::support::*;
use crate::catalog::{Effect, FOR_ANY_REQUEST, Method, OPERATIONS, Operation};
use crate::limits::{Limits, PAGE};
use crate::openapi::{Examples, document};
use crate::problem::{Code, Problem};
use crate::stream::message::KINDS;

/// Set this to write the document anew instead of comparing it.
const WRITE: &str = "KELVA_WRITE_OPENAPI";

/// The document without examples.
pub fn plain() -> &'static Value {
    static DOCUMENT: OnceLock<Value> = OnceLock::new();
    DOCUMENT.get_or_init(|| document(&Examples::default()))
}

/// The operation with this method at a path with its parts filled in, if there is one.
pub fn find_operation(method: &str, path: &str) -> Option<&'static Operation> {
    let path = path.split('?').next().unwrap();
    let fits = |operation: &&Operation| {
        let (asked, declared) = (path.split('/'), operation.path.split('/'));
        name_of(operation.method) == method
            && asked.clone().count() == declared.clone().count()
            && asked
                .zip(declared)
                .all(|(asked, declared)| declared.starts_with('{') || asked == declared)
    };
    OPERATIONS.iter().find(fits)
}

fn operation_at(method: &str, path: &str) -> &'static Operation {
    let found = find_operation(method, path);
    found.unwrap_or_else(|| panic!("no operation to {method} at {path}"))
}

/// What the document says of an operation.
pub fn described(operation: &Operation) -> &'static Value {
    &plain()["paths"][operation.path][name_of(operation.method)]
}

const fn name_of(method: Method) -> &'static str {
    match method {
        Method::Get => "get",
        Method::Post => "post",
    }
}

/// Checks that the document allows this body in a `POST` to `path`.
pub fn check_body(path: &str, body: &Value) {
    assert_eq!(wrong_in_body(path, body), None, "{path}");
}

/// What the document does not allow in this body of a `POST` to `path`.
pub fn wrong_in_body(path: &str, body: &Value) -> Option<String> {
    let operation = operation_at("post", path);
    let described = &plain()["paths"][operation.path]["post"]["requestBody"];
    let schema = &described["content"]["application/json"]["schema"];
    wrong(body, schema, plain())
}

/// Checks that the document allows this answer to a request with this method to `path`.
pub fn check(method: &str, path: &str, answer: &Answer) {
    let operation = operation_at(method, path);
    let described = &plain()["paths"][operation.path][method]["responses"];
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
        let [code, ..] = answer.problem();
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
        let id = if operation.path.contains("/claims/") {
            nobodys_claim()
        } else {
            point(STATUS).to_string()
        };
        let path = operation.path.replace("{id}", &id);
        let (own, other, allowed) = match operation.effect {
            Effect::Read => ("GET", "POST", "GET,HEAD"),
            Effect::Change => ("POST", "GET", "POST"),
        };
        for method in [other, "PUT", "PATCH", "DELETE", "OPTIONS", "TRACE", "FOO"] {
            let request = format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost:{PORT}\r\nContent-Type: application/json\r\n\r\n"
            );
            let answer = api.send(request).await;
            assert_eq!(answer.code(), "method_not_allowed", "{method} {path}");
            assert_eq!(answer.header("allow"), Some(allowed));
        }
        if own == "POST" {
            // It gets as far as the operation, which wants a body.
            let answer = api.send(post(&path, Some("a"), &json!({}))).await;
            assert_eq!(answer.code(), "invalid_body", "{path}");
            continue;
        }
        if operation.path.contains("/claims/") {
            assert_eq!(api.get(&path).await.code(), "unknown_claim");
            continue;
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
        format!("/api/v0/points/{id}/command"),
        format!("/api/v0/points/{id}/release"),
        format!("/api/v0/claims/{}/", nobodys_claim()),
        format!("/api/v0/claims/{}/releases", nobodys_claim()),
        "*".to_owned(),
    ] {
        let answer = api.send(get(&path)).await;
        assert_eq!(answer.code(), "no_such_operation", "{path}");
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
            let method = name_of(operation.method).to_owned();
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
    // These are for requests that are for no operation.
    let elsewhere = [Code::NoSuchOperation, Code::MethodNotAllowed];
    let declared = OPERATIONS.iter().flat_map(|operation| operation.errors);
    let declared = declared.chain(FOR_ANY_REQUEST).chain(&elsewhere);
    let declared: BTreeSet<_> = declared.copied().collect();
    assert_eq!(declared, Code::ALL.iter().copied().collect());
    assert_eq!(
        plain()["x-errors-without-operation"],
        json!({
            "no_such_operation": {"status": 404, "description": "There is no operation at this path."},
            "method_not_allowed": {"status": 405, "description": "The path does not take this method."},
        })
    );
}

/// Codes, and everything else that a program compares an answer with.
#[test]
fn every_constant_has_small_letters_digits_and_underscores_alone() {
    fn constants<'a>(of: &'a Value, found: &mut BTreeSet<&'a str>) {
        for (name, part) in of.as_object().into_iter().flatten() {
            match name.as_str() {
                "const" => found.extend(part.as_str()),
                "enum" => found.extend(part.as_array().unwrap().iter().filter_map(Value::as_str)),
                _ => constants(part, found),
            }
        }
        for part in of.as_array().into_iter().flatten() {
            constants(part, found);
        }
    }
    let mut found = BTreeSet::new();
    constants(plain(), &mut found);
    for name in ["outcome_unknown", "earlier_claim_open", "points_stopped"] {
        assert!(found.contains(name), "{name}");
    }
    found.extend(KINDS.iter().map(|(name, _)| *name));
    for name in found {
        let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        assert!(!name.is_empty() && name.chars().all(is_plain), "{name}");
    }
}

#[test]
fn every_code_gives_a_problem_document_with_its_own_status() {
    for &code in Code::ALL {
        let mut problem: Value =
            serde_json::from_slice(&Problem::new(code, "Why.").to_json()).unwrap();
        let wait = problem["retry_after_s"].take();
        assert_eq!(wait.is_u64(), code.status() == 503, "{code:?}");
        problem["retry_after_s"] = wait.clone();
        assert_eq!(
            problem,
            json!({
                "type": format!("https://kelva.example/errors/{}", code.as_str()),
                "title": code.title(),
                "status": code.status(),
                "code": code.as_str(),
                "detail": "Why.",
                "sent_to_device": "no",
                "retry_after_s": wait,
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
    // The node has not noticed that event when it writes the snapshot. Otherwise `newest` would be it at times.
    let hanging = api.app.events.hang().await;
    let mut follower = Follower::open(&mut api, Some(&last_id)).await;
    follower.expect("snapshot").await;
    drop(hanging);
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
    for (name, code, path) in [
        ("points.read", Code::InvalidId, "/api/v0/points/fan".into()),
        (
            "points.read",
            Code::UnknownPoint,
            format!("/api/v0/points/{nowhere}"),
        ),
        (
            "points.list",
            Code::UnknownParameter,
            "/api/v0/points?page=2".into(),
        ),
        (
            "points.list",
            Code::InvalidParameter,
            "/api/v0/points?limit=0".into(),
        ),
        (
            "events.list",
            Code::UnknownEvent,
            "/api/v0/events?after=9".into(),
        ),
    ] {
        let answer = api.get(&path).await;
        assert_eq!(answer.code(), code.as_str());
        examples.problems.insert((name, code), answer.json());
    }
    add_commands(&mut examples).await;
    examples
}

/// What the API says to somebody who commands a setpoint, reads the claim and releases it.
async fn add_commands(examples: &mut Examples) {
    let (building, mut node) = Building::with_node().await;
    let body = with(to(21.5), "/ends", json!({"after_ms": 7_200_000}));
    let answer = node.command(SETPOINT, "first", &body).await;
    assert_eq!(answer.status, 200);
    let claim = answer.json();
    let read = node.look_up(&claim).await;
    let released = node.release(&claim).await;
    assert_eq!(released.status, 200);
    let refused = node.command(SETPOINT, "second", &to(45.0)).await;
    assert_eq!(refused.code(), Code::OutOfRange.as_str());
    let path = path_of(&json!({"id": nobodys_claim()}));
    let nobodys = node.api.get(&path).await;
    assert_eq!(nobodys.code(), Code::UnknownClaim.as_str());

    building.device.answer_after(SECOND / 2);
    let request = post(&commands_of(point(SETPOINT)), Some("third"), &to(22.0));
    let unknown = node.api.begin(request);
    building.until_sent(2).await;
    building.device.lose_answers();
    let unknown = unknown.await.unwrap();
    assert_eq!(unknown.problem()[0], Code::OutcomeUnknown.as_str());
    node.serve_with(Limits::default(), 2);
    for key in ["fourth", "fifth"] {
        node.command(AIR, key, &to(22.0)).await;
    }
    let too_many = node.command(AIR, "sixth", &to(22.0)).await;
    assert_eq!(too_many.code(), Code::TooManyCommands.as_str());

    for (name, body) in [
        ("points.command", body),
        ("claims.release", json!({"by": "Ada"})),
    ] {
        examples.bodies.insert(name, body);
    }
    // The ids are made of random numbers, and have to be the same each time here.
    let same = |claim: &Value, number: u8, example: &Value| -> Value {
        let id = claim["id"].as_str().unwrap();
        let fixed = ClaimId::mint(start(), [number; 10]).unwrap().to_string();
        serde_json::from_str(&example.to_string().replace(id, &fixed)).unwrap()
    };
    for (name, answer) in [
        ("points.command", &claim),
        ("claims.read", &read),
        ("claims.release", &released.json()),
    ] {
        examples.answers.insert(name, same(&claim, 1, answer));
    }
    for (number, code, answer) in [
        (2, Code::OutOfRange, refused),
        (3, Code::OutcomeUnknown, unknown),
    ] {
        let answer = answer.json();
        let answer = same(&answer["claim"], number, &answer);
        examples.problems.insert(("points.command", code), answer);
    }
    for (name, code, answer) in [
        ("claims.read", Code::UnknownClaim, nobodys),
        ("points.command", Code::TooManyCommands, too_many),
    ] {
        examples.problems.insert((name, code), answer.json());
    }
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

/// `tests::guide` holds the figures on the pages of the guide.
#[test]
fn the_bounds_that_the_texts_name_are_the_real_ones() {
    let limits = Limits::default();
    let text = plain().to_string().replace("\\n", " ");
    let hangs = (limits.store_time + limits.tick).as_secs_f64();
    let heartbeat = limits.heartbeat.as_secs_f64();
    for (words, times) in [
        (format!("A `heartbeat` comes every {heartbeat} seconds."), 1),
        (
            format!("When no message comes for twice {heartbeat} seconds"),
            1,
        ),
        (
            format!("that hangs is noticed after up to {hangs} seconds."),
            2,
        ),
        (
            format!("when more than {PAGE} events at the end cannot be read"),
            1,
        ),
        (
            format!(
                "did not take a message for {} seconds.",
                limits.slow_reader.as_secs_f64()
            ),
            1,
        ),
        (
            format!(
                "has not read the points for {} seconds,",
                limits.silent_after.as_secs_f64()
            ),
            1,
        ),
    ] {
        assert_eq!(text.matches(&words).count(), times, "{words}");
    }
    // These stand there as "once a second" and "half a minute".
    assert_eq!(limits.tick, Duration::from_secs(1));
    assert_eq!(limits.change_time, Duration::from_secs(30));
    // And these in the documentation of `serve`.
    assert_eq!(limits.accept_time, Duration::from_secs(30));
    assert_eq!(limits.stop_time, Duration::from_secs(5));
}
