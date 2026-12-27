//! What the API says when it does not do what was asked: a problem document (RFC 9457) with a stable code.

use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kelva_base::store::StoreError;
use kelva_points::command::{EndCause, Failed, LedgerError, Refusal, Refused, Sent};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Serialize, Serializer};

use crate::answer::claim::{ClaimAnswer, SentName};
use crate::catalog::Effect;
use crate::limits::{LONGEST_PAGE, Limits};

macro_rules! codes {
    ($($(#[$doc:meta])+ $name:ident = $code:literal, $status:literal, $title:literal;)+) => {
        /// Why a request was refused, could not be answered or did not do what was asked. The list is closed,
        /// and a code is never used again for another reason.
        ///
        /// Those of the ledger are spelled as the ledger spells them: the [rule](Refusal) that refused a write, and
        /// the [cause](EndCause) for which a write failed. The others follow that spelling, with underscores.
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
    NoSuchOperation = "no_such_operation", 404, "There is no operation at this path";
    /// The path takes another method.
    MethodNotAllowed = "method_not_allowed", 405, "The path does not take this method";
    /// The request names a host that is not this node. A web page can make a name of its own lead here.
    ForeignHost = "foreign_host", 421, "The request is for another host";
    /// A web page that the node did not serve sent the request.
    ForeignOrigin = "foreign_origin", 403, "The request comes from a foreign web page";
    /// The target and the headers of the request are too long.
    HeadTooLarge = "head_too_large", 431, "The head of the request is too large";
    /// The body of the request is too long.
    BodyTooLarge = "body_too_large", 413, "The body of the request is too large";
    /// The body of the request did not arrive in time.
    BodyTooSlow = "body_too_slow", 408, "The body of the request took too long";
    /// A change is not sent as `application/json`.
    NotJson = "not_json", 415, "A change is sent as application/json";
    /// The body is not the JSON that the operation takes.
    InvalidBody = "invalid_body", 400, "The body is not what the operation takes";
    /// The id in the path is not an id of the kind that the operation takes.
    InvalidId = "invalid_id", 400, "The id is not one of this kind";
    /// The query has a parameter that the operation does not take. Ignoring it would answer another
    /// question than the one asked.
    UnknownParameter = "unknown_parameter", 400, "The operation does not take this parameter";
    /// A parameter of the query has a value that it cannot have.
    InvalidParameter = "invalid_parameter", 400, "The parameter cannot have this value";
    /// The node has no point with this id.
    UnknownPoint = "unknown_point", 404, "The node has no such point";
    /// The event to go on from is not one of this node's. Its store was replaced, or the event is of
    /// another node.
    UnknownEvent = "unknown_event", 409, "The node does not have the event to go on from";
    /// The next event is there and cannot be read.
    UnreadableEvent = "unreadable_event", 500, "The next event cannot be read";
    /// The events cannot be read at the moment.
    EventsUnavailable = "events_unavailable", 503, "The events cannot be read now";
    /// Too many connections are open, and every one of them is in use.
    TooManyConnections = "too_many_connections", 503, "Too many connections are open";
    /// Too many streams are open.
    TooManyStreams = "too_many_streams", 503, "Too many streams are open";
    /// The node has more points than one stream carries, and a stream cannot leave any out yet.
    TooManyPoints = "too_many_points", 501, "The node has more points than a stream carries";
    /// A command does not have one key of its own.
    InvalidIdempotencyKey = "invalid_idempotency_key", 400, "A command needs one Idempotency-Key";
    /// More commands came in a minute than the node takes, too many wait already, or one before this takes too
    /// long. The ledger was not asked.
    TooManyCommands = "too_many_commands", 429, "The node takes no command now";
    /// The ledger has no claim with this id.
    UnknownClaim = "unknown_claim", 404, "The node has no such claim";
    /// The ledger has this claim, and something in it is not what the node writes.
    UnreadableClaim = "unreadable_claim", 500, "The claim cannot be read";
    /// The ledger cannot be read at the moment.
    ClaimsUnavailable = "claims_unavailable", 503, "The claims cannot be read now";
    /// A change was asked for, and nobody can say what came of it. It may be in force or come into force.
    OutcomeUnknown = "outcome_unknown", 504, "Nobody knows yet what came of the change";
    /// The command path has ended, which is a defect of the node. Nothing is written or released until the node
    /// starts again, and nobody knows how far this change got.
    CommandPathEnded = "command_path_ended", 500, "The node cannot write or release until it starts again";
    /// A defect of the node.
    Internal = "internal", 500, "The node failed to answer";

    /// [`Refusal::KeyOfAnotherRequest`].
    KeyOfAnotherRequest = "key_of_another_request", 422, "The key belongs to another request";
    /// [`Refusal::LevelTableNotConfirmed`].
    LevelTableNotConfirmed = "level_table_not_confirmed", 409, "Nobody has confirmed the level table of the site";
    /// [`Refusal::PointNotAllowed`].
    PointNotAllowed = "point_not_allowed", 403, "The point is not one that may be written";
    /// [`Refusal::NotOnLoopback`].
    NotOnLoopback = "not_on_loopback", 403, "This version writes to devices on the loopback interface only";
    /// [`Refusal::LevelNotOffered`].
    LevelNotOffered = "level_not_offered", 403, "Nothing is written at this level";
    /// [`Refusal::WrongKind`].
    WrongKind = "wrong_kind", 422, "The value is of another kind than the point's";
    /// [`Refusal::NotFinite`]. JSON has no such number, so nobody meets it here.
    NotFinite = "not_finite", 422, "The value is not a finite number";
    /// [`Refusal::WrongUnit`].
    WrongUnit = "wrong_unit", 422, "The value is in another unit than the point's";
    /// [`Refusal::OutOfRange`].
    OutOfRange = "out_of_range", 422, "The value is out of the range of the point";
    /// [`Refusal::EndNotAfterNow`].
    EndNotAfterNow = "end_not_after_now", 422, "The end is not after now";
    /// [`Refusal::EndTooFar`].
    EndTooFar = "end_too_far", 422, "The end is too far away";
    /// [`Refusal::NoReason`].
    NoReason = "no_reason", 422, "A write needs a reason";
    /// [`Refusal::ReasonTooLong`].
    ReasonTooLong = "reason_too_long", 422, "The reason is too long";
    /// [`Refusal::ReasonNotPlain`].
    ReasonNotPlain = "reason_not_plain", 422, "The reason has a character that cannot be shown";
    /// [`Refusal::EarlierClaimUnreadable`].
    EarlierClaimUnreadable = "earlier_claim_unreadable", 409, "An earlier claim that may be on the point cannot be read";
    /// [`Refusal::NotCommandable`].
    NotCommandable = "not_commandable", 409, "The point cannot be commanded";
    /// [`Refusal::PointMoved`].
    PointMoved = "point_moved", 409, "The point or its earlier claim is at another place";
    /// [`Refusal::ValueNotHeld`].
    ValueNotHeld = "value_not_held", 422, "The device cannot hold the value";
    /// [`Refusal::AnotherDevice`].
    AnotherDevice = "another_device", 409, "Another device answers in the place of the point's";
    /// [`Refusal::DeviceUnreachable`].
    DeviceUnreachable = "device_unreachable", 503, "The device cannot be asked now";
    /// [`Refusal::EarlierClaimOpen`].
    EarlierClaimOpen = "earlier_claim_open", 409, "An earlier claim on the point is not settled yet";
    /// [`Refusal::DeviceUnitDiffers`].
    DeviceUnitDiffers = "device_unit_differs", 409, "The device has the point in another unit";
    /// [`Refusal::HeldByAnotherSystem`].
    HeldByAnotherSystem = "held_by_another_system", 409, "Another system holds the point at this level";
    /// [`Refusal::TooLate`].
    TooLate = "too_late", 503, "There was no time left to send the write";
    /// [`Refusal::StorageFailed`].
    StorageFailed = "storage_failed", 503, "The ledger cannot store the write now";
    /// [`Refusal::StorageNotKnown`].
    StorageNotKnown = "storage_not_known", 503, "Nobody knows whether the ledger has the write";
    /// [`Refusal::TooManyWaiting`].
    TooManyWaiting = "too_many_waiting", 503, "Too many requests wait for the devices";
    /// [`Refusal::PartEnded`].
    PartEnded = "part_ended", 503, "The part of the node that took the command has ended";

    /// [`EndCause::WriteFailed`].
    WriteFailed = "write_failed", 502, "The device did not take the write";
    /// [`EndCause::WriteNotConfirmed`].
    WriteNotConfirmed = "write_not_confirmed", 502, "Nothing shows that the write reached the device";
    /// [`EndCause::ReplacedByAnotherWriter`].
    ReplacedByAnotherWriter = "replaced_by_another_writer", 502, "The slot holds a value that is not the node's";
}

impl From<Refusal> for Code {
    fn from(rule: Refusal) -> Self {
        match rule {
            Refusal::KeyOfAnotherRequest => Self::KeyOfAnotherRequest,
            Refusal::LevelTableNotConfirmed => Self::LevelTableNotConfirmed,
            Refusal::PointNotAllowed => Self::PointNotAllowed,
            Refusal::NotOnLoopback => Self::NotOnLoopback,
            Refusal::LevelNotOffered => Self::LevelNotOffered,
            Refusal::WrongKind => Self::WrongKind,
            Refusal::NotFinite => Self::NotFinite,
            Refusal::WrongUnit => Self::WrongUnit,
            Refusal::OutOfRange => Self::OutOfRange,
            Refusal::EndNotAfterNow => Self::EndNotAfterNow,
            Refusal::EndTooFar => Self::EndTooFar,
            Refusal::NoReason => Self::NoReason,
            Refusal::ReasonTooLong => Self::ReasonTooLong,
            Refusal::ReasonNotPlain => Self::ReasonNotPlain,
            Refusal::EarlierClaimUnreadable => Self::EarlierClaimUnreadable,
            Refusal::NotCommandable => Self::NotCommandable,
            Refusal::PointMoved => Self::PointMoved,
            Refusal::ValueNotHeld => Self::ValueNotHeld,
            Refusal::AnotherDevice => Self::AnotherDevice,
            Refusal::DeviceUnreachable => Self::DeviceUnreachable,
            Refusal::EarlierClaimOpen => Self::EarlierClaimOpen,
            Refusal::DeviceUnitDiffers => Self::DeviceUnitDiffers,
            Refusal::HeldByAnotherSystem => Self::HeldByAnotherSystem,
            Refusal::TooLate => Self::TooLate,
            Refusal::StorageFailed => Self::StorageFailed,
            Refusal::StorageNotKnown => Self::StorageNotKnown,
            Refusal::TooManyWaiting => Self::TooManyWaiting,
            Refusal::PartEnded => Self::PartEnded,
        }
    }
}

impl Code {
    /// Why a write failed.
    const fn of_failure(cause: EndCause) -> Self {
        match cause {
            EndCause::WriteFailed => Self::WriteFailed,
            EndCause::ReplacedByAnotherWriter => Self::ReplacedByAnotherWriter,
            EndCause::WriteNotConfirmed
            // No write fails for one of these. The answer that claims the least stands for them.
            | EndCause::Released
            | EndCause::Expired
            | EndCause::Restarted
            | EndCause::Replaced
            | EndCause::Lost => Self::WriteNotConfirmed,
        }
    }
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
    /// What was wrong this time. It is for a person: go by the code. It never repeats a text that was sent.
    detail: Cow<'static, str>,
    /// Whether something that writes went out to a device. With a `claim` it speaks of that claim, and else of this
    /// request alone. An earlier request with the same key may have sent its value when there is no `claim`, and when
    /// the `code` is `key_of_another_request` or `earlier_claim_unreadable`.
    sent_to_device: SentName,
    /// For a change that the ledger was or could be asked for: the key to use if you ask again. When there is a
    /// `claim` whose `outcome` is `unknown`, read the claim instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    ask_again_with: Option<AskAgainWith>,
    /// In how many seconds it makes sense to ask again. The header `Retry-After` says the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after_s: Option<u64>,
    /// The claim of the write that was asked for, as it stands now. A refused one has a claim too, and never was in
    /// force.
    #[serde(skip_serializing_if = "Option::is_none")]
    claim: Option<ClaimAnswer>,
    /// The name of the parameter that was wrong, or the place in the body.
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<&'static str>,
    /// What the parameter can be.
    #[serde(skip_serializing_if = "Option::is_none")]
    allowed: Option<Allowed>,
    /// The number of the event that cannot be read. Ask for the events after it to go on without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    sequence: Option<u64>,
}

/// Which `Idempotency-Key` to ask again with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AskAgainWith {
    /// The same request with the same key. Nothing is written twice, and the answer tells of the first request if
    /// the node has it. A release takes no key, and can be asked for as often as you like.
    SameKey,
    /// A new key, once what `code` names has changed. The old one does not help.
    NewKey,
}

/// What the ledger has under the key of a command that it refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// This refusal. It is given again for the same key.
    Kept,
    /// Nothing that stands against the same request.
    Free,
    /// Another request, or one that cannot be read.
    Another,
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
            sent_to_device: SentName(Sent::No),
            ask_again_with: None,
            retry_after_s: (code.status() == 503).then_some(1),
            claim: None,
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

    /// A part of the body, at `field`, that cannot be what it is.
    pub(crate) fn body(field: &'static str, detail: impl Into<Cow<'static, str>>) -> Self {
        let mut problem = Self::new(Code::InvalidBody, detail);
        problem.0.field = Some(field);
        problem
    }

    /// A defect of the node, while it did something with this `effect`.
    pub(crate) fn internal(effect: Effect, detail: &'static str) -> Self {
        let mut problem = Self::new(Code::Internal, detail);
        if effect == Effect::Change {
            problem.0.sent_to_device = SentName(Sent::Unknown);
            problem.0.ask_again_with = Some(AskAgainWith::SameKey);
        }
        problem
    }

    /// A command that the ledger was not asked for, and why not.
    pub(crate) fn too_many_commands(why: &str, wait: Duration) -> Self {
        let detail = format!("{why}, so the ledger was not asked for this one. {SAYS_NOTHING}");
        let mut problem = Self::new(Code::TooManyCommands, detail);
        problem.0.ask_again_with = Some(AskAgainWith::SameKey);
        problem.0.retry_after_s = Some(whole_seconds(wait).max(1));
        problem
    }

    /// A write that the ledger or the driver refused, with what became of its `key`. `wait` says in how many
    /// seconds it makes sense to ask again.
    pub(crate) fn refused(
        why: &Refused,
        claim: Option<ClaimAnswer>,
        key: Key,
        wait: Option<u64>,
    ) -> Self {
        let mut detail = sentence(words(why));
        // For a part that is over, the key was not looked for.
        if claim.is_none() || key == Key::Another || why.rule == Refusal::PartEnded {
            detail.push(' ');
            detail.push_str(SAYS_NOTHING);
        }
        let mut problem = Self::new(why.rule.into(), detail);
        problem.0.ask_again_with = Some(match key {
            Key::Free => AskAgainWith::SameKey,
            Key::Kept | Key::Another => AskAgainWith::NewKey,
        });
        problem.0.retry_after_s = wait;
        problem.0.claim = claim;
        problem
    }

    /// A write that was sent or may have been, and is not in force.
    pub(crate) fn failed(why: &Failed, sent: Sent, claim: Option<ClaimAnswer>) -> Self {
        let mut problem = Self::new(
            Code::of_failure(why.cause),
            sentence(with_short_numbers(&why.text)),
        );
        problem.0.sent_to_device = SentName(sent);
        problem.0.ask_again_with = Some(AskAgainWith::NewKey);
        problem.0.claim = claim;
        problem
    }

    /// A change of which nobody can say what came of it. Whoever gets a claim reads that, and asks for nothing again.
    pub(crate) fn outcome_unknown(
        detail: impl Into<Cow<'static, str>>,
        sent: Sent,
        claim: Option<ClaimAnswer>,
    ) -> Self {
        let mut problem = Self::new(Code::OutcomeUnknown, detail);
        problem.0.sent_to_device = SentName(sent);
        problem.0.ask_again_with = Some(AskAgainWith::SameKey);
        problem.0.retry_after_s = claim.is_none().then_some(1);
        problem.0.claim = claim;
        problem
    }

    /// A change that the command path did not answer, because it has ended. Nobody knows when the node starts again.
    pub(crate) fn command_path_ended() -> Self {
        let detail = "Nobody knows how far this request got. Until the node starts again it writes nothing and releases nothing, and no claim ends at its time. Ask again after that.";
        let mut problem = Self::new(Code::CommandPathEnded, detail);
        problem.0.sent_to_device = SentName(Sent::Unknown);
        problem.0.ask_again_with = Some(AskAgainWith::SameKey);
        problem
    }

    /// A question to the ledger without an answer. Nothing was changed.
    pub(crate) fn ledger(error: &LedgerError) -> Self {
        let others = "A claim that is not over can be read and released all the same.";
        match error {
            LedgerError::Unreadable { .. } => Self::new(
                Code::UnreadableClaim,
                "The ledger has this claim, and something in it is not what the node writes. A person has to look at it.",
            ),
            LedgerError::Store(StoreError::OtherShape(table)) => {
                let detail = format!("{} {others}", other_table(table));
                Self::new(Code::ClaimsUnavailable, detail)
            }
            LedgerError::Store(_) => {
                let detail = format!("The ledger cannot be read now. {others}");
                Self::new(Code::ClaimsUnavailable, detail)
            }
        }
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

    /// After how many seconds to ask again.
    pub(crate) fn retry_after(&self) -> Option<u64> {
        self.0.retry_after_s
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

/// For a refusal that tells nothing of the request that had the key first.
const SAYS_NOTHING: &str =
    "An earlier request with the same key may have sent its value all the same.";

/// The words of the ledger for why it refused a write. Those of the disk do not leave the node: they can hold a
/// path or a statement. A table of another shape is named, because the name is the node's own.
pub(crate) fn words(why: &Refused) -> Cow<'_, str> {
    match why.rule {
        Refusal::StorageFailed => {
            let words = "the ledger cannot store it or look for its key, so nothing was sent";
            match why.altered_table {
                Some(table) => format!("{words}: {}", altered(table)).into(),
                None if why.try_again_in.is_some() => {
                    "the node store was busy with other changes for too long, so nothing was sent"
                        .into()
                }
                None => words.into(),
            }
        }
        Refusal::StorageNotKnown => {
            "nobody knows whether the claim is stored, so nothing was sent".into()
        }
        _ => with_short_numbers(&why.text).into(),
    }
}

/// The ledger writes every digit of a number, which can be hundreds. Here a long one has an exponent, and is still
/// the same number.
pub(crate) fn with_short_numbers(text: &str) -> String {
    let words = text.split(' ').map(|word| {
        let number = word.trim_end_matches([',', '.']);
        match number.parse::<f64>() {
            Ok(value) if number.len() > 20 => format!("{value:e}{}", &word[number.len()..]).into(),
            _ => Cow::Borrowed(word),
        }
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Why the store cannot be used when this table of it was altered. The name is one of the node's own, and what the
/// file has in its place is not told.
fn altered(table: &'static str) -> String {
    format!("the table {table} of the node store is not as this version of the node makes it")
}

/// The same as a sentence.
pub(crate) fn other_table(table: &'static str) -> String {
    sentence(altered(table))
}

/// The words of an error of ours, as a sentence. None of them repeats the text that it is about.
pub(crate) fn sentence(error: impl fmt::Display) -> String {
    let words = error.to_string();
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_ascii_uppercase());
    first.into_iter().chain(letters).chain(['.']).collect()
}

/// A part of a second counts as one.
fn whole_seconds(wait: Duration) -> u64 {
    wait.as_secs() + u64::from(wait.subsec_nanos() > 0)
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let mut response = Response::new(self.to_json().into());
        // Every status in the table is one that HTTP has.
        *response.status_mut() =
            StatusCode::from_u16(self.0.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        if let Some(seconds) = self.0.retry_after_s {
            headers.insert(header::RETRY_AFTER, seconds.into());
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_number_is_made_shorter_and_stays_the_same_number() {
        let digits = format!("1{}", "0".repeat(30));
        let text = format!("Slot 8 holds {digits}, and {digits} is over -{digits}.");
        let short = "Slot 8 holds 1e30, and 1e30 is over -1e30.";
        assert_eq!(with_short_numbers(&text), short);
        for same in [
            "",
            "Slot 8 holds 21.5, and the node has no claim there",
            "a word of more than 20 letters: counterrevolutionaries",
            "0.30000000000000004  is  between",
        ] {
            assert_eq!(with_short_numbers(same), same);
        }
        for number in [f64::MAX, f64::MIN_POSITIVE, 1.0 / 3e9] {
            let short = with_short_numbers(&number.to_string());
            assert!(short.len() < 25, "{short}");
            assert_eq!(short.parse(), Ok(number));
        }
    }
}
