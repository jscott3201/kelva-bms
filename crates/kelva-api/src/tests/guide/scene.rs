//! Does what a reader of a page does, against the building that the page is about, and compares what comes back.

use kelva_points::sample::Value;
use serde_json::Value as Json;

use super::page::{Page, Shown, Step, quoted};
use super::shell::Request;
use crate::catalog::{Operation, Place};
use crate::tests::document;
use crate::tests::support::*;

/// What a clock decides. It is of the same kind on the page, and does not have to be the same.
const OF_A_CLOCK: [&str; 3] = ["age_ms", "left_ms", "at"];

/// Where the requests of a page go.
enum Scene {
    /// A device with a setpoint and a fan that can be commanded.
    Commanded(Box<(Building, Node)>),
    /// Points and a fault rule that has found a fault. Nobody can command anything.
    Watched(Box<(Site, Api)>),
}

/// Sends every request of a page in its order, and compares the answers with those on the page.
pub async fn play(page: &Page) {
    let mut scene = Scene::of(page).await;
    let mut ids = Ids::default();
    let mut answer = None;
    for step in &page.steps {
        match step {
            Step::Skipped => answer = None,
            Step::Request(request) => answer = scene.send(page, request, &ids).await,
            Step::Answer(shown) => {
                let at = format!("{}:{}", page.name, shown.line);
                let code = shown.json["type"].as_str().and(shown.json["code"].as_str());
                let refusal = match code {
                    Some(code) => Some(scene.refuse(&at, code).await),
                    None => None,
                };
                let real = refusal.as_ref().or(answer.as_ref());
                let real = real.unwrap_or_else(|| panic!("{at}: no answer comes before this"));
                compare(page, &at, shown, real, &mut ids);
            }
        }
    }
}

impl Scene {
    async fn of(page: &Page) -> Self {
        if page.requests().any(|request| request.body.is_some()) {
            return Self::Commanded(Box::new(Building::with_node().await));
        }
        let mut site = Site::new();
        site.until_clear();
        site.until_fault();
        site.take(SUPPLY_AIR, Value::Number(14.25));
        let api = Api::new(&site);
        Self::Watched(Box::new((site, api)))
    }

    fn api(&mut self) -> &mut Api {
        match self {
            Self::Commanded(here) => &mut here.1.api,
            Self::Watched(here) => &mut here.1,
        }
    }

    /// Sends a request with the ids that the node gave in place of those of the page. Gives the answer, unless it is a
    /// stream.
    async fn send(&mut self, page: &Page, request: &Request, ids: &Ids) -> Option<Json> {
        let at = format!("{}:{}", page.name, request.line);
        let bytes = ids.put_into(request.bytes());
        if let Some(operation) = request.operation() {
            let is_stream = operation.media_type == "text/event-stream";
            assert_eq!(
                request.is_followed, is_stream,
                "{at}: a stream is followed with `curl -N`, and nothing else is"
            );
            if is_stream {
                check_headers(&at, operation, request);
                self.follow(&at, request, &bytes).await;
                return None;
            }
        }
        let answer = self.api().send(bytes).await;
        let said = String::from_utf8_lossy(&answer.body);
        assert_eq!(answer.status, 200, "{at}: the node refuses this: {said}");
        check_headers(&at, request.operation().unwrap(), request);
        document::check(request.method(), &request.target, &answer);
        if let Some(body) = &request.body {
            document::check_body(&request.target, &serde_json::from_str(body).unwrap());
        }
        Some(answer.json())
    }

    /// Follows a stream. One that goes on after a break gives the events that came meanwhile, up to the newest that its
    /// snapshot names.
    async fn follow(&mut self, at: &str, request: &Request, bytes: &str) {
        let goes_on = request.header("Last-Event-ID").is_some();
        if let (Self::Watched(here), true) = (&mut *self, goes_on) {
            // The fan runs again during the break, so the rule says `clear`.
            for _ in 0..4 {
                here.0.frame(true, true);
            }
        }
        let connection = self.api().connect(1 << 20);
        let mut follower = Follower::ask(connection, bytes.as_bytes()).await;
        let status = follower.status;
        assert_eq!(status, 200, "{at}: the node refuses this with {status}");
        let snapshot = follower.next().await.unwrap();
        assert_eq!(snapshot.event, "snapshot", "{at}: {snapshot}");
        let mut is_there = !goes_on;
        while !is_there {
            let said = follower.next().await.unwrap();
            match &*said.event {
                "fault_event" => {
                    let number = said.data["event"]["sequence"].as_u64();
                    is_there = number >= snapshot.data["newest"].as_u64();
                }
                "changes" => {}
                _ => panic!("{at}: no event that was missed comes, and then {said}"),
            }
        }
    }

    /// A refusal with this code.
    async fn refuse(&mut self, at: &str, code: &str) -> Json {
        let answer = match (self, code) {
            (Self::Commanded(here), "out_of_range") => {
                here.1.command(SETPOINT, "too-warm", &to(45.0)).await
            }
            (Self::Watched(here), "unknown_point") => {
                here.1
                    .get(&format!("/api/v0/points/{}", point(NOWHERE)))
                    .await
            }
            _ => panic!("{at}: say in `refuse` how the node comes to answer with `{code}`"),
        };
        assert_eq!(answer.code(), code);
        answer.json()
    }
}

/// The node ignores a header that it does not know, so a wrong name would not be noticed.
fn check_headers(at: &str, operation: &Operation, request: &Request) {
    for (name, _) in &request.headers {
        let mut taken = operation.parameters.iter();
        let is_taken = taken.any(|parameter| {
            parameter.place == Place::Header && parameter.name.eq_ignore_ascii_case(name)
        });
        assert!(
            is_taken || (request.body.is_some() && name.eq_ignore_ascii_case("Content-Type")),
            "{at}: {} takes no header `{name}`",
            operation.name
        );
    }
}

/// Checks that everything on the page is in the answer of the node, and that the page names what it leaves out of a
/// whole document.
fn compare(page: &Page, at: &str, shown: &Shown, real: &Json, ids: &mut Ids) {
    if let Some(wrong) = differs("", &shown.json, real, ids) {
        panic!("{at}: {wrong}");
    }
    let prose = page.prose();
    for name in real.as_object().into_iter().flat_map(|real| real.keys()) {
        assert!(
            !shown.is_whole
                || shown.json.get(name).is_some()
                || quoted(&prose).any(|word| word == name),
            "{at}: the node sends `{name}` too, and the page does not say so"
        );
    }
}

/// How what the page shows at `place` is not what the node sends there.
fn differs(place: &str, shown: &Json, real: &Json, ids: &mut Ids) -> Option<String> {
    let name = place.rsplit('.').next().unwrap_or_default();
    match (shown, real) {
        (Json::Object(shown), Json::Object(real)) => shown.iter().find_map(|(name, shown)| {
            let place = format!("{place}{}{name}", if place.is_empty() { "" } else { "." });
            match real.get(name) {
                Some(real) => differs(&place, shown, real, ids),
                None => Some(format!("the node sends no `{place}`")),
            }
        }),
        (Json::Array(shown), Json::Array(real)) if shown.len() == real.len() => {
            let mut both = shown.iter().zip(real);
            both.find_map(|(shown, real)| differs(place, shown, real, ids))
        }
        (Json::String(shown), Json::String(real)) if name == "id" && shown.starts_with("cl_") => {
            ids.learn(shown, real)
        }
        _ if OF_A_CLOCK.contains(&name) && kind(shown) == kind(real) => None,
        _ => (shown != real)
            .then(|| format!("`{place}` is {shown} on the page, and the node sends {real}")),
    }
}

fn kind(value: &Json) -> &'static str {
    match value {
        Json::Null => "null",
        Json::Bool(_) => "boolean",
        Json::Number(_) => "number",
        Json::String(text) if text.parse::<jiff::Timestamp>().is_ok() => "time",
        Json::String(_) => "string",
        Json::Array(_) => "array",
        Json::Object(_) => "object",
    }
}

/// The ids of claims are made of random numbers, so those of a page stand for those that the node gives.
#[derive(Default)]
struct Ids(Vec<(String, String)>);

impl Ids {
    /// Takes in that the node says `real` where the page has `shown`, unless it said something else before.
    fn learn(&mut self, shown: &str, real: &str) -> Option<String> {
        if let Some((_, before)) = self.0.iter().find(|(known, _)| known == shown) {
            return (before != real).then(|| format!("`{shown}` is another claim here"));
        }
        self.0.push((shown.to_owned(), real.to_owned()));
        None
    }

    fn put_into(&self, request: String) -> String {
        let ids = self.0.iter();
        ids.fold(request, |request, (shown, real)| {
            request.replace(shown, real)
        })
    }
}
