//! What the API says when it does not do what was asked: a problem document (RFC 9457) with a stable code.

use std::borrow::Cow;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Serialize, Serializer};

use crate::limits::{LONGEST_PAGE, Limits};

macro_rules! codes {
    ($($(#[$doc:meta])+ $name:ident = $code:literal, $status:literal, $title:literal;)+) => {
        /// Why a request was refused, or could not be answered. The list is closed, and a code is never
        /// used again for another reason.
        ///
        /// None of these has sent anything to a device.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Code {
            $($(#[$doc])+ $name,)+
        }

        impl Code {
            /// Every code.
            pub const ALL: &[Self] = &[$(Self::$name),+];

            /// The code as it stands in an answer.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$name => $code,)+
                }
            }

            /// The HTTP status that goes with it.
            #[must_use]
            pub const fn status(self) -> u16 {
                match self {
                    $(Self::$name => $status,)+
                }
            }

            /// What it means, in a few words that are always the same.
            #[must_use]
            pub const fn title(self) -> &'static str {
                match self {
                    $(Self::$name => $title,)+
                }
            }
        }
    };
}

codes! {
    /// The API has nothing at this path.
    NoSuchOperation = "no-such-operation", 404, "There is no operation at this path";
    /// The path takes another method.
    MethodNotAllowed = "method-not-allowed", 405, "The path does not take this method";
    /// The request names a host that is not this node. A web page can make a name of its own lead here.
    ForeignHost = "foreign-host", 421, "The request is for another host";
    /// A web page that the node did not serve sent the request.
    ForeignOrigin = "foreign-origin", 403, "The request comes from a foreign web page";
    /// The target and the headers of the request are too long.
    HeadTooLarge = "head-too-large", 431, "The head of the request is too large";
    /// The body of the request is too long.
    BodyTooLarge = "body-too-large", 413, "The body of the request is too large";
    /// The body of the request did not arrive in time.
    BodyTooSlow = "body-too-slow", 408, "The body of the request took too long";
    /// A change is not sent as `application/json`.
    NotJson = "not-json", 415, "A change is sent as application/json";
    /// The body is not the JSON that the operation takes.
    InvalidBody = "invalid-body", 400, "The body is not what the operation takes";
    /// The id in the path is not an id of the kind that the operation takes.
    InvalidId = "invalid-id", 400, "The id is not one of this kind";
    /// The query has a parameter that the operation does not take. Ignoring it would answer another
    /// question than the one asked.
    UnknownParameter = "unknown-parameter", 400, "The operation does not take this parameter";
    /// A parameter of the query has a value that it cannot have.
    InvalidParameter = "invalid-parameter", 400, "The parameter cannot have this value";
    /// The node has no point with this id.
    UnknownPoint = "unknown-point", 404, "The node has no such point";
    /// The event to go on from is not one of this node's. Its store was replaced, or the event is of
    /// another node.
    UnknownEvent = "unknown-event", 409, "The node does not have the event to go on from";
    /// The next event is there and cannot be read.
    UnreadableEvent = "unreadable-event", 500, "The next event cannot be read";
    /// The events cannot be read at the moment.
    EventsUnavailable = "events-unavailable", 503, "The events cannot be read now";
    /// Too many connections are open, and every one of them is in use.
    TooManyConnections = "too-many-connections", 503, "Too many connections are open";
    /// Too many streams are open.
    TooManyStreams = "too-many-streams", 503, "Too many streams are open";
    /// The node has more points than one stream carries, and a stream cannot leave any out yet.
    TooManyPoints = "too-many-points", 501, "The node has more points than a stream carries";
    /// A defect of the node.
    Internal = "internal", 500, "The node failed to answer";
}

impl Serialize for Code {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl JsonSchema for Code {
    fn schema_name() -> Cow<'static, str> {
        "Code".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let codes: Vec<_> = Self::ALL.iter().map(|code| code.as_str()).collect();
        json_schema!({
            "description": "Why. The list is closed, and a code keeps its meaning.",
            "type": "string",
            "enum": codes,
        })
    }
}

/// The node did not do what was asked, and says why.
#[derive(Clone, Debug)]
pub(crate) struct Problem(Box<Document>);

/// The node did not do what was asked, and says why.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[schemars(rename = "Problem")]
pub(crate) struct Document {
    /// The code as an address. Nothing is there to read yet.
    #[serde(rename = "type")]
    address: String,
    /// What the code means.
    title: &'static str,
    /// The HTTP status.
    status: u16,
    code: Code,
    /// What was wrong this time. It is for a person: go by the code. It never repeats what was sent.
    detail: Cow<'static, str>,
    /// Whether anything was sent to a device.
    sent_to_device: bool,
    /// The name of the parameter that was wrong.
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'static str>,
    /// What the parameter can be.
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed: Option<Allowed>,
    /// The number of the event that cannot be read. Ask for the events after it to go on without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<u64>,
}

/// The lowest and the highest value that is taken.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Allowed {
    min: usize,
    max: usize,
}

impl Problem {
    pub(crate) fn new(code: Code, detail: impl Into<Cow<'static, str>>) -> Self {
        Self(Box::new(Document {
            address: format!("https://kelva.example/errors/{}", code.as_str()),
            title: code.title(),
            status: code.status(),
            code,
            detail: detail.into(),
            sent_to_device: false,
            field: None,
            allowed: None,
            sequence: None,
        }))
    }

    /// A parameter that cannot have the value that it has.
    pub(crate) fn parameter(field: &'static str, detail: impl Into<Cow<'static, str>>) -> Self {
        let mut problem = Self::new(Code::InvalidParameter, detail);
        problem.0.field = Some(field);
        problem
    }

    pub(crate) fn page_length(field: &'static str) -> Self {
        let detail = "The length of a page is a whole number in this range.";
        let mut problem = Self::parameter(field, detail);
        problem.0.allowed = Some(Allowed {
            min: 1,
            max: LONGEST_PAGE,
        });
        problem
    }

    pub(crate) fn unreadable_event(sequence: u64) -> Self {
        let detail = "The next event holds something that this node does not write. Ask for the events after its number to go on without it.";
        let mut problem = Self::new(Code::UnreadableEvent, detail);
        problem.0.sequence = Some(sequence);
        problem
    }

    pub(crate) fn too_many_connections(limits: &Limits) -> Self {
        let detail = format!(
            "{} connections are open, and each is in use.",
            limits.connections
        );
        Self::new(Code::TooManyConnections, detail)
    }

    /// The document.
    pub(crate) fn to_json(&self) -> Vec<u8> {
        // Nothing in the type can fail to become JSON.
        serde_json::to_vec(&self.0).unwrap_or_default()
    }
}

/// The media type of a problem document.
pub(crate) const PROBLEM_JSON: &str = "application/problem+json";

/// How long a caller waits before it asks again, in seconds, when the node is busy.
pub(crate) const RETRY_AFTER: &str = "1";

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut response = Response::new(self.to_json().into());
        // Every status in the table is one that HTTP has.
        *response.status_mut() =
            StatusCode::from_u16(self.0.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        if self.0.status == 503 {
            headers.insert(header::RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER));
        }
        response
    }
}
