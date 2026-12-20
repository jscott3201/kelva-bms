//! The operations over HTTP: what stands in a request, and how an answer is written.

use std::borrow::Cow;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::rejection::PathRejection;
use axum::extract::{Extension, Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Request, Uri, header};
use axum::response::{IntoResponse, Response};
use http_body_util::Limited;
use hyper::body::Frame;
use kelva_base::id::PointId;
use serde::Serialize;
use tokio::sync::mpsc::Receiver;
use tower_service::Service;

use crate::app::{After, App, Page};
use crate::catalog::{self, Operation, Parameter, Place};
use crate::door::Door;
use crate::event_id::EventId;
use crate::limits::{LONGEST_PAGE, Limits, PAGE};
use crate::problem::{Code, Problem};
use crate::serve::patient::Line;
use crate::stream::session;

/// Answers every request, from the door to the last byte.
#[derive(Clone, Debug)]
pub(crate) struct Front {
    door: Door,
    router: Router,
    body_bytes: usize,
}

impl Front {
    pub(crate) fn new(
        address: SocketAddr,
        limits: &Limits,
        operations: &[Operation],
        app: Arc<App>,
    ) -> Self {
        let mut router = Router::new();
        for operation in operations {
            let route = (operation.route)(operation.method.filter());
            router = router.route(operation.path, route);
        }
        let router = router
            .fallback(async || {
                Problem::new(
                    Code::NoSuchOperation,
                    "The paths are in the OpenAPI document of this version.",
                )
            })
            .method_not_allowed_fallback(async || {
                Problem::new(
                    Code::MethodNotAllowed,
                    "The Allow header names the methods that the path takes.",
                )
            })
            .with_state(app);
        Self {
            door: Door::new(address, limits),
            router,
            body_bytes: limits.body_bytes,
        }
    }

    pub(crate) async fn answer<B>(&self, request: Request<B>) -> Response
    where
        B: hyper::body::Body<Data = Bytes> + Send + 'static,
        B::Error: std::error::Error + Send + Sync + 'static,
    {
        let (request, body) = request.into_parts();
        let mut response = match self.door.check(&request) {
            Err(problem) => problem.into_response(),
            Ok(()) => {
                let body = Body::new(Limited::new(body, self.body_bytes));
                let answer = self.router.clone().call(Request::from_parts(request, body));
                let answer = without_panic(async {
                    let answer: Result<Response, Infallible> = answer.await;
                    answer.unwrap_or_else(|never| match never {})
                });
                answer.await.unwrap_or_else(|Panicked| {
                    let detail = "It is a defect of the node. Nobody knows how far it got.";
                    Problem::new(Code::Internal, detail).into_response()
                })
            }
        };
        let headers = response.headers_mut();
        for (name, value) in ON_EVERY_ANSWER {
            headers.insert(name, value);
        }
        response
    }
}

const ON_EVERY_ANSWER: [(HeaderName, HeaderValue); 3] = [
    // An answer that a cache kept would show an old value as a new one.
    (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    // A browser takes the answer for nothing but what it says it is.
    (
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ),
    // And gives it to no foreign page. No header here ever allows one.
    (
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    ),
];

struct Panicked;

/// Gives what the future gives, unless it panics.
async fn without_panic<T>(future: impl Future<Output = T>) -> Result<T, Panicked> {
    let mut future = pin!(future);
    std::future::poll_fn(move |context| {
        // It is not polled again after a panic.
        let poll = AssertUnwindSafe(|| future.as_mut().poll(context));
        match catch_unwind(poll) {
            Ok(poll) => poll.map(Ok),
            Err(_) => Poll::Ready(Err(Panicked)),
        }
    })
    .await
}

/// An answer as JSON.
fn json(answer: &impl Serialize) -> Response {
    match serde_json::to_vec(answer) {
        Ok(json) => {
            let kind = HeaderValue::from_static("application/json");
            ([(header::CONTENT_TYPE, kind)], json).into_response()
        }
        // Nothing in the types can fail to become JSON.
        Err(_) => Problem::new(Code::Internal, "The answer could not be written.").into_response(),
    }
}

pub(crate) async fn list_points(
    State(app): State<Arc<App>>,
    uri: Uri,
) -> Result<Response, Problem> {
    let query = Query::of(catalog::LIST_POINTS_TAKES, &uri)?;
    let after = query.get("after").map(str::parse::<PointId>).transpose();
    let after = after.map_err(|error| Problem::parameter("after", sentence(error)))?;
    let limit = query.limit()?;
    Ok(json(&app.list_points(Page { after, limit })))
}

pub(crate) async fn read_point(
    State(app): State<Arc<App>>,
    id: Result<Path<String>, PathRejection>,
    uri: Uri,
) -> Result<Response, Problem> {
    Query::of(catalog::READ_POINT_TAKES, &uri)?;
    // It is refused when it is not UTF-8 after its percent signs are read.
    let Path(id) =
        id.map_err(|_| Problem::new(Code::InvalidId, "The id in the path is not text."))?;
    let id: PointId = id
        .parse()
        .map_err(|error| Problem::new(Code::InvalidId, sentence(error)))?;
    app.read_point(id).map(|point| json(&point))
}

pub(crate) async fn list_events(
    State(app): State<Arc<App>>,
    uri: Uri,
) -> Result<Response, Problem> {
    let query = Query::of(catalog::LIST_EVENTS_TAKES, &uri)?;
    let after = match query.get("after") {
        None => After::Number(0),
        Some(after) => number(after)
            .map(After::Number)
            .or_else(|| EventId::parse(after).map(After::Event))
            .ok_or_else(|| {
                Problem::parameter("after", "It is the id of an event, or the number of one.")
            })?,
    };
    let limit = query.limit()?;
    let page = app.list_events(Page { after, limit }).await?;
    Ok(json(&page))
}

pub(crate) async fn follow(
    State(app): State<Arc<App>>,
    Extension(line): Extension<Line>,
    headers: HeaderMap,
    uri: Uri,
) -> Result<Response, Problem> {
    Query::of(catalog::FOLLOW_TAKES, &uri)?;
    let mut last = headers.get_all("last-event-id").iter();
    let last_event_id = match (last.next(), last.next()) {
        (None, _) => None,
        (Some(id), None) => Some(id.as_bytes()),
        // Two of them name no event, so the client begins again.
        (Some(_), Some(_)) => Some(&b""[..]),
    };
    let messages = session::open(&app, last_event_id, line).await?;
    let kind = HeaderValue::from_static("text/event-stream");
    let body = Body::new(Messages(messages));
    Ok(([(header::CONTENT_TYPE, kind)], body).into_response())
}

/// The body of a stream.
struct Messages(Receiver<Bytes>);

impl hyper::body::Body for Messages {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        let message = self.0.poll_recv(context);
        message.map(|message| message.map(|message| Ok(Frame::data(message))))
    }
}

/// The query of a request, with nothing in it that the operation does not take.
struct Query<'a>(Vec<(&'static str, Cow<'a, str>)>);

impl<'a> Query<'a> {
    fn of(takes: &[Parameter], uri: &'a Uri) -> Result<Self, Problem> {
        let query = uri.query().unwrap_or_default();
        let mut found = Vec::new();
        for (name, value) in form_urlencoded::parse(query.as_bytes()) {
            let mut taken = takes.iter();
            let parameter = taken
                .find(|parameter| parameter.place == Place::Query && parameter.name == name)
                .ok_or_else(|| unknown_parameter(takes))?;
            if found.iter().any(|(name, _)| *name == parameter.name) {
                return Err(Problem::parameter(parameter.name, "It is there twice."));
            }
            found.push((parameter.name, value));
        }
        Ok(Self(found))
    }

    fn get(&self, name: &str) -> Option<&str> {
        let mut parameters = self.0.iter();
        let found = parameters.find(|(found, _)| *found == name);
        found.map(|(_, value)| &**value)
    }

    fn limit(&self) -> Result<NonZeroUsize, Problem> {
        let Some(limit) = self.get("limit") else {
            return Ok(PAGE);
        };
        let limit = number(limit).and_then(|limit| usize::try_from(limit).ok());
        limit
            .filter(|limit| *limit <= LONGEST_PAGE)
            .and_then(NonZeroUsize::new)
            .ok_or_else(|| Problem::page_length("limit"))
    }
}

/// It does not repeat the name, which the caller chose.
fn unknown_parameter(takes: &[Parameter]) -> Problem {
    let names: Vec<_> = takes
        .iter()
        .filter(|parameter| parameter.place == Place::Query)
        .map(|parameter| parameter.name)
        .collect();
    let detail = if names.is_empty() {
        "This operation takes no parameters in the query.".to_owned()
    } else {
        format!("The query can have: {}.", names.join(", "))
    };
    Problem::new(Code::UnknownParameter, detail)
}

/// A whole number in digits and nothing else. The parser of the standard library takes a plus sign too.
fn number(text: &str) -> Option<u64> {
    let is_digits = text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| is_digits)
}

/// The words of an error of ours, as a sentence. None of them repeats the text that it is about.
fn sentence(error: impl std::fmt::Display) -> String {
    let words = error.to_string();
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).chain(['.']).collect()
}
