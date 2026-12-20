//! What a stream says.

use std::io::Write;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;

use crate::answer::Utc;
use crate::answer::fault::{FaultEvent, NowAnswer, RuleAnswer};
use crate::answer::point::PointAnswer;
use crate::answer::recording::EventLog;
use crate::event_id::EventId;

/// A message of a stream. Its name stands in its `event` line and the JSON in its `data` line.
pub(crate) trait Message: Serialize + JsonSchema {
    const NAME: &str;

    /// Adds the message to `words` in the form of Server-Sent Events. With an `id` it is the place that a
    /// client comes back to, so it is given only when every event up to that one was sent.
    fn write(&self, id: Option<EventId>, words: &mut Vec<u8>) {
        // Writing to memory does not fail, and nothing in a message can fail to become JSON. JSON has no line
        // break in it, so the data is one line.
        if let Some(id) = id {
            let _ = writeln!(words, "id: {id}");
        }
        let _ = write!(words, "event: {}\ndata: ", Self::NAME);
        let _ = serde_json::to_writer(&mut *words, self);
        words.extend_from_slice(b"\n\n");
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
    StreamedEvent = "fault_event";
    UnreadableEvent = "unreadable_event";
    EventLogNews = "event_log";
    Reset = "reset";
    Heartbeat = "heartbeat";
    Closing = "closing";
}

/// How everything stands. It replaces all that the client knew of points and rules. It comes first on every
/// stream, and after a `reset`. Events that a client missed come after it, though they are older.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct Snapshot {
    pub(crate) at: Utc,
    /// Every point of the node.
    pub(crate) points: Vec<PointAnswer>,
    /// Every fault rule, with what it says now.
    pub(crate) rules: Vec<RuleAnswer>,
    /// The last event of each rule that has one in the session that runs, for what led to what it says now. One
    /// of them can come again as a `fault_event`, with the same id. Null when they cannot be read.
    pub(crate) last_events: Option<Vec<FaultEvent>>,
    pub(crate) event_log: EventLog,
    /// The number of the newest event when the node last looked, and 0 when there is none. A client that goes
    /// on from an earlier stream misses events until the last one that it has, readable or not, has this
    /// `sequence` or a higher one. Null while the events cannot be read. An `event_log` message says it then.
    pub(crate) newest: Option<u64>,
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

/// A fault event. It says what was *then*: one that the client missed can be hours old, and come after newer
/// words about the same rule. What the rule says now is beside it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct StreamedEvent {
    /// When `now` was so. It is not the time of the event.
    pub(crate) at: Utc,
    /// What the rule says now. Show this, and never the answer of the event, as how things stand. It was read
    /// after the event was stored, so it is never from before the event.
    pub(crate) now: NowAnswer,
    /// What the rule said then.
    pub(crate) event: FaultEvent,
}

/// An event is there and cannot be read. The stream goes on after it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct UnreadableEvent {
    /// The number of the event.
    pub(crate) sequence: u64,
}

/// Whether the events got into the store, and whether it can be read. It comes when that changes. While the store cannot be read the stream
/// goes on without events, and every one of them comes when it can be read again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "EventLogMessage")]
pub(crate) struct EventLogNews {
    /// The time of the points and rules that the stream tells of, and not of the last answer of the store. A
    /// store that hangs is noticed after up to 9 seconds. Until then this can say that all is well.
    pub(crate) at: Utc,
    pub(crate) event_log: EventLog,
    /// The number of the newest event, as in the snapshot. The events up to this one are still to come after
    /// the store could not be read. Null while it cannot be.
    pub(crate) newest: Option<u64>,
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
    /// The node has not read the points for 5 seconds, or does not read them any more. It is a defect of the
    /// node.
    PointsStopped,
}
