//! The operations, as data.
//!
//! Each is declared here once. The routes and the OpenAPI document come from this list, and nothing can be
//! called that is not in it.

use std::sync::Arc;

use axum::routing::{MethodFilter, MethodRouter, on};
use schemars::{Schema, SchemaGenerator, json_schema};

use crate::answer::claim::ClaimAnswer;
use crate::answer::fault::EventPage;
use crate::answer::point::{PointAnswer, PointPage};
use crate::app::App;
use crate::http;
use crate::limits::{LONGEST_PAGE, PAGE};
use crate::problem::Code;
use crate::request::{CommandBody, ReleaseBody};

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
    /// What the caller can say beside the body.
    pub parameters: &'static [Parameter],
    /// The media type of the answer.
    pub media_type: &'static str,
    /// Why it can fail, beside [`FOR_ANY_REQUEST`].
    pub errors: &'static [Code],
    /// The schema of what stands in its body. A change has one.
    pub(crate) body: Option<fn(&mut SchemaGenerator) -> Schema>,
    /// The schema of its answer.
    pub(crate) answer: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) route: fn(MethodFilter) -> MethodRouter<Arc<App>>,
}

/// An HTTP method that an operation can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Reads. A `HEAD` request is answered like it, without the body.
    Get,
    /// Changes something.
    Post,
}

/// What an operation does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// It changes nothing, in the node or on a device.
    Read,
    /// It changes something in the node or on a device.
    Change,
}

/// Something a caller can say with a request.
#[derive(Clone, Copy, Debug)]
pub struct Parameter {
    /// Its name.
    pub name: &'static str,
    /// Where it stands.
    pub place: Place,
    /// Whether a request without it is refused.
    pub is_required: bool,
    /// What it means, and what it is when it is left out.
    pub description: &'static str,
    pub(crate) schema: fn() -> Schema,
}

/// Where a parameter stands in a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the path.
    Path,
    /// In the query. It can be there once.
    Query,
    /// In a header.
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
pub const OPERATIONS: &[Operation] = &[
    LIST_POINTS,
    READ_POINT,
    COMMAND_POINT,
    READ_CLAIM,
    RELEASE_CLAIM,
    LIST_EVENTS,
    FOLLOW,
];

/// What [`LIST_POINTS`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const LIST_POINTS_TAKES: &[Parameter] = &[
    Parameter {
        name: "after",
        place: Place::Query,
        is_required: false,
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
    body: None,
    answer: |schemas| schemas.subschema_for::<PointPage>(),
    route: |method| on(method, http::list_points),
};

/// What [`READ_POINT`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const READ_POINT_TAKES: &[Parameter] = &[Parameter {
    name: "id",
    place: Place::Path,
    is_required: true,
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
    body: None,
    answer: |schemas| schemas.subschema_for::<PointAnswer>(),
    route: |method| on(method, http::read_point),
};

/// What [`COMMAND_POINT`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const COMMAND_POINT_TAKES: &[Parameter] = &[
    Parameter {
        name: "id",
        place: Place::Path,
        is_required: true,
        description: "The id of the point.",
        schema: point_id,
    },
    Parameter {
        name: "Idempotency-Key",
        place: Place::Header,
        is_required: true,
        description: "Your own name for this command: 1 to 128 visible ASCII characters. Make a new one for each command that you mean, and use it again only to ask again for the same one. The node keeps it for good, over a restart too.",
        schema: || json_schema!({"type": "string", "pattern": "^[!-~]{1,128}$"}),
    },
];

const COMMAND_POINT: Operation = Operation {
    name: "points.command",
    method: Method::Post,
    path: "/api/v0/points/{id}/commands",
    effect: Effect::Change,
    summary: "Write one value to a point for a time, and get the claim of it",
    description: "It writes at the level `operator`, and the value goes away by itself at its end: after 4 hours unless the command says otherwise, and after 7 days at most. To take it away before that, release the claim with `claims.release`. The node sends the write to the device and reads it back before it answers. That takes a second or so, and half a minute when the device does not answer.\n\nThere are four answers, and only the first is a success. **The value was read in its slot** (200): `outcome` is `applied`, or `shadowed` when a stronger level decides what the point does. `state` says how the claim stands now. **The write was refused** (a problem with the rule as its code, `sent_to_device` is `no`): this request sent nothing. **The write failed** (502): its value is not in force. **Nobody knows** (504 or 500): the value may be in force or come into force. When the answer has a `claim`, read that until its `outcome` is known. When it has none, ask again with the same key.\n\nAsking again with the same key and the same body never writes twice. It gives the claim as it stands then, so after a 200 the claim may be over already: look at `state`. While the node runs and the claim is open, that answer comes at once: it waits for no other command, and it is not one of the commands that the node takes in a minute. A refusal speaks of the request that it answers. An earlier one with the same key may have sent its value, also when the key comes with another body and is refused for that. `ask_again_with` says which key to use next: the node keeps most refusals, and gives the same one again for the same key.\n\nAnybody who reaches this port can write, and nobody checks the name in `by`.",
    parameters: COMMAND_POINT_TAKES,
    media_type: "application/json",
    errors: &[
        Code::UnknownParameter,
        Code::InvalidId,
        Code::InvalidIdempotencyKey,
        Code::NotJson,
        Code::BodyTooSlow,
        Code::InvalidBody,
        Code::TooManyCommands,
        Code::KeyOfAnotherRequest,
        Code::LevelTableNotConfirmed,
        Code::PointNotAllowed,
        Code::NotOnLoopback,
        Code::LevelNotOffered,
        Code::WrongKind,
        Code::NotFinite,
        Code::WrongUnit,
        Code::OutOfRange,
        Code::EndNotAfterNow,
        Code::EndTooFar,
        Code::NoReason,
        Code::ReasonTooLong,
        Code::ReasonNotPlain,
        Code::EarlierClaimUnreadable,
        Code::NotCommandable,
        Code::PointMoved,
        Code::ValueNotHeld,
        Code::AnotherDevice,
        Code::DeviceUnreachable,
        Code::EarlierClaimOpen,
        Code::DeviceUnitDiffers,
        Code::HeldByAnotherSystem,
        Code::TooLate,
        Code::StorageFailed,
        Code::StorageNotKnown,
        Code::TooManyWaiting,
        Code::PartEnded,
        Code::WriteFailed,
        Code::WriteNotConfirmed,
        Code::ReplacedByAnotherWriter,
        Code::OutcomeUnknown,
        Code::CommandPathEnded,
    ],
    body: Some(|schemas| schemas.subschema_for::<CommandBody>()),
    answer: |schemas| schemas.subschema_for::<ClaimAnswer>(),
    route: |method| on(method, http::command_point),
};

/// What [`READ_CLAIM`] and [`RELEASE_CLAIM`] take. The handlers read it, and cannot read the operation that names
/// them.
pub(crate) const CLAIM_TAKES: &[Parameter] = &[Parameter {
    name: "id",
    place: Place::Path,
    is_required: true,
    description: "The id of the claim, as the answer to the command gave it.",
    schema: || json_schema!({"type": "string", "pattern": "^cl_[0-9a-z]{26}$"}),
}];

const READ_CLAIM: Operation = Operation {
    name: "claims.read",
    method: Method::Get,
    path: "/api/v0/claims/{id}",
    effect: Effect::Read,
    summary: "Read what came of a command and how its claim stands now",
    description: "It asks no device. The node itself looks at the slot of a claim once a minute, and as soon as the device answers again after it did not. A claim whose device is not on loopback is not looked at until the node starts with the device on loopback again. While `outcome` is `unknown` nobody knows whether the value is in force: read it again.",
    parameters: CLAIM_TAKES,
    media_type: "application/json",
    errors: &[
        Code::UnknownParameter,
        Code::InvalidId,
        Code::UnknownClaim,
        Code::UnreadableClaim,
        Code::ClaimsUnavailable,
    ],
    body: None,
    answer: |schemas| schemas.subschema_for::<ClaimAnswer>(),
    route: |method| on(method, http::read_claim),
};

const RELEASE_CLAIM: Operation = Operation {
    name: "claims.release",
    method: Method::Post,
    path: "/api/v0/claims/{id}/release",
    effect: Effect::Change,
    summary: "Let a point go before the end of its claim",
    description: "The node empties the slot of the claim, and the next level in use decides what the point does. It never empties a slot that holds the value of somebody else.\n\nThe end is decided with the answer. `state` is `over` when the slot was read without the value. It is `ending` when the device has not shown that yet: that is a success that is not over, and the node goes on by itself until it is, if the device is on loopback.\n\nNo limit on commands holds a release back. It needs no reason, and works while the node takes no new writes. One thing can keep it out: slow callers that hold every connection. It can be asked for as often as you like, so it needs no `Idempotency-Key`: a claim that is over is given as it is, and nothing is sent.",
    parameters: CLAIM_TAKES,
    media_type: "application/json",
    errors: &[
        Code::UnknownParameter,
        Code::InvalidId,
        Code::NotJson,
        Code::BodyTooSlow,
        Code::InvalidBody,
        Code::UnknownClaim,
        Code::UnreadableClaim,
        Code::ClaimsUnavailable,
        Code::OutcomeUnknown,
        Code::CommandPathEnded,
    ],
    body: Some(|schemas| schemas.subschema_for::<ReleaseBody>()),
    answer: |schemas| schemas.subschema_for::<ClaimAnswer>(),
    route: |method| on(method, http::release_claim),
};

/// What [`LIST_EVENTS`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const LIST_EVENTS_TAKES: &[Parameter] = &[
    Parameter {
        name: "after",
        place: Place::Query,
        is_required: false,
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
    body: None,
    answer: |schemas| schemas.subschema_for::<EventPage>(),
    route: |method| on(method, http::list_events),
};

/// What [`FOLLOW`] takes. The handlers read it, and cannot read the operation that names them.
pub(crate) const FOLLOW_TAKES: &[Parameter] = &[Parameter {
    name: "Last-Event-ID",
    place: Place::Header,
    is_required: false,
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
    body: None,
    answer: |_| json_schema!({"type": "string"}),
    route: |method| on(method, http::follow),
};

const LIMIT: Parameter = Parameter {
    name: "limit",
    place: Place::Query,
    is_required: false,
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
