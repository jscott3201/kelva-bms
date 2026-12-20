//! The operations, as data.
//!
//! Each is declared here once. The routes and the OpenAPI document come from this list, and nothing can be
//! called that is not in it.

use std::sync::Arc;

use axum::routing::{MethodFilter, MethodRouter, on};
use schemars::{Schema, SchemaGenerator, json_schema};

use crate::answer::fault::EventPage;
use crate::answer::point::{PointAnswer, PointPage};
use crate::app::App;
use crate::http;
use crate::limits::{LONGEST_PAGE, PAGE};
use crate::problem::Code;

/// One thing that a caller can ask of the node.
#[derive(Clone, Copy, Debug)]
pub struct Operation {
    /// Its stable name, such as `points.read`.
    pub name: &'static str,
    /// The HTTP method.
    pub method: Method,
    /// The path, with a name in braces for each part that the caller fills in.
    pub path: &'static str,
    /// What it does to the node and the building.
    pub effect: Effect,
    /// What it gives, in one line.
    pub summary: &'static str,
    /// What to know before using it.
    pub description: &'static str,
    /// What the caller can say beside the path.
    pub parameters: &'static [Parameter],
    /// The media type of the answer.
    pub media_type: &'static str,
    /// Why it can fail, beside [`FOR_ANY_REQUEST`].
    pub errors: &'static [Code],
    /// The schema of its answer.
    pub(crate) answer: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) route: fn(MethodFilter) -> MethodRouter<Arc<App>>,
}

/// An HTTP method that an operation can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Reads. A `HEAD` request is answered like it, without the body.
    Get,
    /// Changes something. No operation has it yet.
    Post,
}

/// What an operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// It changes nothing, in the node or on a device.
    Read,
    /// It changes something in the node or on a device. No operation does yet.
    Change,
}

/// Something a caller can say with a request.
#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    /// Its name.
    pub name: &'static str,
    /// Where it stands.
    pub place: Place,
    /// What it means, and what it is when it is left out.
    pub description: &'static str,
    pub(crate) schema: fn() -> Schema,
}

/// Where a parameter stands in a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the path. It cannot be left out.
    Path,
    /// In the query. It can be left out, and be there once.
    Query,
    /// In a header. It can be left out.
    Header,
}

/// Why any request can fail, whatever it is for.
pub const FOR_ANY_REQUEST: &[Code] = &[
    Code::ForeignHost,
    Code::ForeignOrigin,
    Code::HeadTooLarge,
    Code::BodyTooLarge,
    Code::TooManyConnections,
    Code::Internal,
];

/// Every operation.
pub const OPERATIONS: &[Operation] = &[LIST_POINTS, READ_POINT, LIST_EVENTS, FOLLOW];

/// What [`LIST_POINTS`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const LIST_POINTS_TAKES: &[Parameter] = &[
    Parameter {
        name: "after",
        place: Place::Query,
        description: "The id of a point, to get those that follow it. Left out, the list begins with the first.",
        schema: point_id,
    },
    LIMIT,
];

const LIST_POINTS: Operation = Operation {
    name: "points.list",
    method: Method::Get,
    path: "/api/v0/points",
    effect: Effect::Read,
    summary: "List the points with what is known of them",
    description: "The points come in the order of their ids, a page at a time.",
    parameters: LIST_POINTS_TAKES,
    media_type: "application/json",
    errors: &[Code::UnknownParameter, Code::InvalidParameter],
    answer: |schemas| schemas.subschema_for::<PointPage>(),
    route: |method| on(method, http::list_points),
};

/// What [`READ_POINT`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const READ_POINT_TAKES: &[Parameter] = &[Parameter {
    name: "id",
    place: Place::Path,
    description: "The id of the point.",
    schema: point_id,
}];

const READ_POINT: Operation = Operation {
    name: "points.read",
    method: Method::Get,
    path: "/api/v0/points/{id}",
    effect: Effect::Read,
    summary: "Read what is known of one point",
    description: "It gives what the node collected last and asks no device. Only a point whose quality is `ok` has a `value`.",
    parameters: READ_POINT_TAKES,
    media_type: "application/json",
    errors: &[Code::UnknownParameter, Code::InvalidId, Code::UnknownPoint],
    answer: |schemas| schemas.subschema_for::<PointAnswer>(),
    route: |method| on(method, http::read_point),
};

/// What [`LIST_EVENTS`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const LIST_EVENTS_TAKES: &[Parameter] = &[
    Parameter {
        name: "after",
        place: Place::Query,
        description: "The `id` of an event, to get those that follow it. Left out or 0, the list begins with the first. The number of an event is taken too, but then nobody notices when the events were replaced by an older copy.",
        schema: || json_schema!({"type": "string", "default": "0"}),
    },
    LIMIT,
];

const LIST_EVENTS: Operation = Operation {
    name: "events.list",
    method: Method::Get,
    path: "/api/v0/events",
    effect: Effect::Read,
    summary: "List the fault events, oldest first",
    description: "An event says what a fault rule said then. What the rules say now is beside the events, in `rules`. Whether they all got into the store is in `event_log`.",
    parameters: LIST_EVENTS_TAKES,
    media_type: "application/json",
    errors: &[
        Code::UnknownParameter,
        Code::InvalidParameter,
        Code::UnknownEvent,
        Code::UnreadableEvent,
        Code::EventsUnavailable,
    ],
    answer: |schemas| schemas.subschema_for::<EventPage>(),
    route: |method| on(method, http::list_events),
};

/// What [`FOLLOW`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const FOLLOW_TAKES: &[Parameter] = &[Parameter {
    name: "Last-Event-ID",
    place: Place::Header,
    description: "The last `id` that the client got on an earlier stream. Left out, the stream begins with now. If the events could not be read since the node started, it gives every event since then, once they can be.",
    schema: || json_schema!({"type": "string"}),
}];

const FOLLOW: Operation = Operation {
    name: "stream.follow",
    method: Method::Get,
    path: "/api/v0/stream",
    effect: Effect::Read,
    summary: "Follow the points, the rules and the fault events",
    description: "Server-Sent Events: a snapshot, and then what changes, looked at once a second. Every fault event comes, in its order. A client that comes back with the last id it got is sent a new snapshot at once, and after it the events it missed, between the changes. So an event can be older than what the stream said before of the same rule: it says what was then, and `now` beside it says what the rule says now. The snapshot has the number of the `newest` event, so that the client can tell when it has them all. An event can come twice: one of the `last_events` of a snapshot, or every one when the last id was `0`, which it is when more than 100 events at the end cannot be read. So leave out those whose `id` you have. An id that the node does not know gives a `reset` and another snapshot. While the store of the events cannot be read the points and rules go on, `event_log` says so, and the events come later. A store that hangs is noticed after up to 9 seconds. A `heartbeat` comes every 15 seconds. The name of a message is in its `event` line and JSON is in its `data` line.",
    parameters: FOLLOW_TAKES,
    media_type: "text/event-stream",
    errors: &[
        Code::UnknownParameter,
        Code::TooManyStreams,
        Code::TooManyPoints,
    ],
    answer: |_| json_schema!({"type": "string"}),
    route: |method| on(method, http::follow),
};

const LIMIT: Parameter = Parameter {
    name: "limit",
    place: Place::Query,
    description: "The most entries to give.",
    schema: || json_schema!({"type": "integer", "minimum": 1, "maximum": LONGEST_PAGE, "default": PAGE.get()}),
};

fn point_id() -> Schema {
    json_schema!({"type": "string", "pattern": "^pt_[0-9a-z]{26}$"})
}

impl Method {
    pub(crate) const fn filter(self) -> MethodFilter {
        match self {
            Self::Get => MethodFilter::GET,
            Self::Post => MethodFilter::POST,
        }
    }
}
