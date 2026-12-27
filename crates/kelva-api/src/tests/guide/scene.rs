//! Does what a reader of a page does, against the building that the page is about, and compares what comes back.

use kelva_points::sample::Value;
use serde_json::{Value as Json, json};

use super::page::{OR_SKIP, Page, Shown, Step};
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
///
/// # Errors
///
/// The first thing that is not as the page shows it, with its line.
pub async fn play(page: &Page) -> Result<(), String> {
    let mut scene = Scene::of(page).await;
    let mut ids = Ids::default();
    let mut answer = None;
    for step in &page.steps {
        let (line, played) = match step {
            Step::Skipped => {
                answer = None;
                continue;
            }
            Step::Request(request) => {
                let sent = scene.send(request, &ids).await;
                (request.line, sent.map(|said| answer = said))
            }
            Step::Answer(shown) => {
                let compared = scene.compare(shown, answer.as_ref(), &mut ids).await;
                (shown.line, compared)
            }
        };
        played.map_err(|wrong| format!("{}:{line}: {wrong}; {OR_SKIP}", page.name))?;
    }
    Ok(())
}

/// Sends a command with each value that stands between backticks, and one that ends at each time there if the page has
/// commands.
///
/// # Errors
///
/// The first one that the node does not take, with its line.
pub async fn send_inline(page: &Page) -> Result<(), String> {
    let commands = page.requests().any(|request| request.body.is_some());
    for (line, words) in page.quoted() {
        let at = format!("{}:{line}: `{words}`", page.name);
        let (number, body) = if commands && words.parse::<jiff::Timestamp>().is_ok() {
            (SETPOINT, with(to(21.0), "/ends", json!({"at": words})))
        } else if words.starts_with('{') {
            let value: Json = serde_json::from_str(words)
                .map_err(|error| format!("{at} is no JSON between braces: {error}"))?;
            let (number, body) = match value["kind"].as_str() {
                Some("boolean") => (FAN, turn(true)),
                Some("number") => (SETPOINT, to(21.0)),
                _ => {
                    return Err(format!(
                        "{at} is of no kind that `send_inline` in `scene.rs` has a point for; add one there"
                    ));
                }
            };
            (number, with(body, "/value", value))
        } else {
            continue;
        };
        // An earlier claim on the point would be in the way.
        let (_building, mut node) = Building::with_node().await;
        let answer = node.command(number, "inline", &body).await;
        if answer.status != 200 {
            let said = answer.json();
            return Err(format!("{at} in a command is refused by the node: {said}"));
        }
    }
    Ok(())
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
    async fn send(&mut self, request: &Request, ids: &Ids) -> Result<Option<Json>, String> {
        let bytes = ids.put_into(request.bytes());
        if let Some(operation) = request.operation() {
            if let Some(name) = unknown_header(operation, request) {
                return Err(format!("{} takes no header `{name}`", operation.name));
            }
            let is_stream = operation.media_type == "text/event-stream";
            if request.is_followed != is_stream {
                return Err("a stream is followed with `curl -N`, and nothing else is".to_owned());
            }
            if is_stream {
                return self.follow(request, &bytes).await.map(|()| None);
            }
        }
        let answer = self.api().send(bytes).await;
        if answer.status != 200 {
            let said = String::from_utf8_lossy(&answer.body);
            return Err(format!("the node refuses this: {said}"));
        }
        document::check(request.method(), &request.target, &answer);
        if let Some(body) = &request.body {
            document::check_body(&request.target, &serde_json::from_str(body).unwrap());
        }
        Ok(Some(answer.json()))
    }

    /// Follows a stream. One that goes on after a break gives the events that came meanwhile, up to the newest that its
    /// snapshot names.
    async fn follow(&mut self, request: &Request, bytes: &str) -> Result<(), String> {
        let goes_on = request.header("Last-Event-ID").is_some();
        if let (Self::Watched(here), true) = (&mut *self, goes_on) {
            // The fan runs again during the break, so the rule says `clear`.
            for _ in 0..4 {
                here.0.frame(true, true);
            }
        }
        let connection = self.api().connect(1 << 20);
        let mut follower = Follower::ask(connection, bytes.as_bytes()).await;
        if follower.status != 200 {
            return Err(format!("the node refuses this with {}", follower.status));
        }
        let snapshot = follower.next().await.unwrap();
        assert_eq!(snapshot.event, "snapshot", "{snapshot}");
        let mut is_there = !goes_on;
        while !is_there {
            let said = follower.next().await.unwrap();
            match &*said.event {
                "fault_event" => {
                    let number = said.data["event"]["sequence"].as_u64();
                    is_there = number >= snapshot.data["newest"].as_u64();
                }
                "changes" => {}
                _ => return Err(format!("no event that was missed comes, and then {said}")),
            }
        }
        Ok(())
    }

    /// Compares what a page shows with the refusal of the same code, or else with the last answer.
    async fn compare(
        &mut self,
        shown: &Shown,
        answer: Option<&Json>,
        ids: &mut Ids,
    ) -> Result<(), String> {
        let code = shown.json["type"].as_str().and(shown.json["code"].as_str());
        let refusal = match code {
            Some(code) => Some(self.refuse(code).await?),
            None => None,
        };
        let real = refusal.as_ref().or(answer);
        let real = real.ok_or("no answer comes before this to compare it with")?;
        differs("", &shown.json, real, ids).map_or(Ok(()), Err)
    }

    /// A refusal with this code.
    async fn refuse(&mut self, code: &str) -> Result<Json, String> {
        let answer = match (self, code) {
            (Self::Commanded(here), "out_of_range") => {
                here.1.command(SETPOINT, "too-warm", &to(45.0)).await
            }
            (Self::Watched(here), "unknown_point") => {
                here.1
                    .get(&format!("/api/v0/points/{}", point(NOWHERE)))
                    .await
            }
            _ => {
                return Err(format!(
                    "say in `refuse` in `scene.rs` how the node comes to answer with `{code}`"
                ));
            }
        };
        assert_eq!(answer.code(), code);
        Ok(answer.json())
    }
}

/// A header that the operation does not take. The node ignores it, so a wrong name would not be noticed.
fn unknown_header<'a>(operation: &Operation, request: &'a Request) -> Option<&'a str> {
    let mut names = request.headers.iter().map(|(name, _)| &**name);
    names.find(|name| {
        let mut taken = operation.parameters.iter();
        let is_taken = taken.any(|parameter| {
            parameter.place == Place::Header && parameter.name.eq_ignore_ascii_case(name)
        });
        !is_taken && (request.body.is_none() || !name.eq_ignore_ascii_case("Content-Type"))
    })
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
        _ => (shown != real).then(|| {
            format!(
                "`{place}` is {shown} on the page, and the node sends {real} (if a clock decides it, add it to \
                 `OF_A_CLOCK` in `scene.rs`)"
            )
        }),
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
