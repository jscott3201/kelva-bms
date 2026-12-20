//! What a stream says.

use std::io::Write;

use axum::body::Bytes;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;

use crate::answer::Utc;
use crate::answer::fault::{FaultEvent, RuleAnswer, StoreTrouble};
use crate::answer::point::PointAnswer;
use crate::event_id::EventId;

/// A message of a stream. Its name stands in its `event` line and the JSON in its `data` line.
pub(crate) trait Message: Serialize + JsonSchema {
    const NAME: &str;

    /// The message in the form of Server-Sent Events. With an `id` it is the place that a client comes back
    /// to, so it is given only when every event up to that one was sent.
    fn to_bytes(&self, id: Option<EventId>) -> Bytes {
        let mut text = Vec::new();
        // Writing to memory does not fail, and nothing in a message can fail to become JSON. JSON has no line
        // break in it, so the data is one line.
        if let Some(id) = id {
            let _ = writeln!(text, "id: {id}");
        }
        let _ = write!(text, "event: {}\ndata: ", Self::NAME);
        let _ = serde_json::to_writer(&mut text, self);
        text.extend_from_slice(b"\n\n");
        text.into()
    }
}

/// The name of a message, and what makes the schema of its data.
type Kind = (&'static str, fn(&mut SchemaGenerator) -> Schema);

macro_rules! messages {
    ($($message:ident = $name:literal;)+) => {
        /// Every message.
        pub(crate) const KINDS: &[Kind] = &[
            $(($name, |schemas| schemas.subschema_for::<$message>()),)+
        ];

        $(impl Message for $message {
            const NAME: &str = $name;
        })+
    };
}

messages! {
    Snapshot = "snapshot";
    Changes = "changes";
    FaultEvent = "fault_event";
    UnreadableEvent = "unreadable_event";
    EventLog = "event_log";
    Reset = "reset";
    Heartbeat = "heartbeat";
    Closing = "closing";
}

/// How everything stands. It replaces all that the client knew of points and rules.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Snapshot {
    pub(crate) at: Utc,
    /// Every point of the node.
    pub(crate) points: Vec<PointAnswer>,
    /// Every fault rule, with what it says now.
    pub(crate) rules: Vec<RuleAnswer>,
    /// The last event of each rule that has one in the session that runs, for what led to what it says now.
    /// Null when they cannot be read.
    pub(crate) last_events: Option<Vec<FaultEvent>>,
}

/// What stands otherwise than the stream said last. Whatever is not here stands as before, and is older.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Changes {
    pub(crate) at: Utc,
    /// The points with a new sample or another quality. A point can go stale with no sample.
    pub(crate) points: Vec<PointAnswer>,
    /// The rules that say something else, or whose recording goes otherwise. A rule can fall silent with no
    /// event.
    pub(crate) rules: Vec<RuleAnswer>,
}

/// An event is there and cannot be read. The stream goes on after it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct UnreadableEvent {
    /// The number of the event.
    pub(crate) sequence: u64,
}

/// Whether the events can be read. While they cannot, the stream sends none, and nobody knows whether there
/// are any. They all come when it works again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum EventLog {
    Readable { at: Utc },
    Unavailable { at: Utc, cause: StoreTrouble },
}

/// The node does not know the event that the client wants to go on from, or the events are no longer those that
/// the stream began with. What the client holds of events may have gaps, or be of another node. A snapshot
/// follows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Reset {
    pub(crate) because: ResetCause,
}

/// Why a stream begins again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ResetCause {
    /// The node does not have an event with the `Last-Event-ID`.
    UnknownEvent,
    /// The events of the node were replaced while the stream ran.
    EventsReplaced,
}

/// At this time every point and every rule still stood as the stream said last, but for the ages, which went
/// on. When no message comes for twice 15 seconds the client knows nothing about now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Heartbeat {
    pub(crate) at: Utc,
}

/// The node ends the stream after this. From then on nothing that it said is known to hold. A client that
/// comes back with the last id misses no event.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Closing {
    pub(crate) code: ClosingCode,
}

/// Why a stream ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ClosingCode {
    /// The client did not take a message for 10 seconds.
    TooSlow,
    /// The node stops.
    Stopping,
    /// The points are no longer read for the streams. It is a defect of the node.
    PointsStopped,
}
