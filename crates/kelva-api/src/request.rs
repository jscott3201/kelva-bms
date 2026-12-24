//! What a caller sends with a change, as types. Their schemas are in the OpenAPI document.
//!
//! A part that nobody knows is refused, because leaving it out silently would do something else than was asked.
//! Whether a write is allowed is not decided here: the ledger does that.
//!
//! The doc comments here are the descriptions in the OpenAPI document.

use std::borrow::Cow;
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use kelva_base::id::{ClaimId, PointId};
use kelva_base::redacted::Personal;
use kelva_points::command::{
    AskedEnd, PersonName, ReleaseRequest, RequestKey, WriteRequest, Writer,
};
use kelva_points::point::{PointUnit, Unit};
use kelva_points::sample::Value;
use kelva_points::text::FieldText;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::Error;
use serde::{Deserialize, Deserializer};

use crate::answer::claim::LevelName;
use crate::answer::point::ScaleAnswer;
use crate::problem::{Problem, sentence};

/// A value to write to a point, for a time.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "CommandRequest")]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandBody {
    value: AskedValue,
    level: LevelName,
    /// The name of the person who asks. Nobody checks it: there is no sign-in yet. It has at most 256 bytes and no
    /// control characters.
    #[serde(deserialize_with = "personal")]
    #[schemars(with = "String")]
    by: Personal<String>,
    /// Why, for whoever finds the value on the equipment later. It has at most 256 bytes, and no line breaks or
    /// other characters that cannot be shown.
    reason: String,
    /// When the write ends by itself. Left out, after 4 hours. 7 days at most.
    ends: Option<AskedEndBody>,
}

/// A value with its kind and its unit.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "AskedValue")]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum AskedValue {
    Number {
        number: f64,
        /// The unit of the point. Nothing is converted. Left out or null for a point without one.
        unit: Option<AskedUnit>,
    },
    Boolean {
        boolean: bool,
    },
    Multistate {
        /// The number of the state, in digits alone: `2.0` is refused.
        state: u64,
    },
    Text {
        text: String,
    },
}

/// What a number is in. It is the `unit` of the point as the node gives it.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "AskedUnit")]
#[serde(deny_unknown_fields)]
struct AskedUnit {
    /// The name of the unit in QUDT, such as `DEG_C`.
    code: String,
    scale: ScaleAnswer,
}

/// When a write ends by itself.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "AskedEnd")]
#[serde(rename_all = "snake_case")]
enum AskedEndBody {
    /// After so many milliseconds, in digits alone: `60000.0` is refused.
    AfterMs(u64),
    /// At this time, as RFC 3339 writes a `date-time`: with seconds, and with `Z` or an offset such as `+01:00`. The
    /// node makes a length of it at once, by its own clock.
    At(Time),
}

/// A time with its offset from UTC, as RFC 3339 writes a `date-time`.
#[derive(Debug)]
struct Time(SystemTime);

impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let time = String::deserialize(deserializer)?;
        let time = Some(time).filter(|time| is_date_time(time));
        let time = time.and_then(|time| time.parse().ok());
        let time = time.and_then(|time: Timestamp| SystemTime::try_from(time).ok());
        time.map(Self)
            .ok_or_else(|| D::Error::custom("no time in RFC 3339"))
    }
}

/// Whether a text has the form of a `date-time` in RFC 3339. The parser takes more, such as a time without seconds
/// or with the name of a zone.
fn is_date_time(text: &str) -> bool {
    let has_form = |text: &str, form: &str| {
        text.len() == form.len() && { text.bytes().zip(form.bytes()) }.all(|(is, wanted)| {
            match wanted {
                b'0' => is.is_ascii_digit(),
                wanted => is.eq_ignore_ascii_case(&wanted),
            }
        })
    };
    let Some((time, rest)) = text.split_at_checked("0000-00-00T00:00:00".len()) else {
        return false;
    };
    let digits = |is: char| is.is_ascii_digit();
    let after_the_point = rest.strip_prefix('.');
    let offset = after_the_point.map_or(rest, |part| part.trim_start_matches(digits));
    let is_offset = match offset.strip_prefix(['+', '-']) {
        Some(offset) => has_form(offset, "00:00") && offset < "24",
        None => has_form(offset, "Z"),
    };
    is_offset && has_form(time, "0000-00-00T00:00:00")
}

impl JsonSchema for Time {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Time".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "format": "date-time"})
    }
}

/// Who releases a claim, and why if they say so.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(rename = "ReleaseRequest")]
#[serde(deny_unknown_fields)]
pub(crate) struct ReleaseBody {
    /// The name of the person who asks. Nobody checks it: there is no sign-in yet. It has at most 256 bytes and no
    /// control characters.
    #[serde(deserialize_with = "personal")]
    #[schemars(with = "String")]
    by: Personal<String>,
    /// Why. No release is refused for its reason: what is longer than 256 bytes is cut, and a character that cannot
    /// be shown is replaced.
    reason: Option<String>,
}

impl CommandBody {
    /// The request as the ledger takes it.
    ///
    /// # Errors
    ///
    /// The part of the body that the ledger has no form for.
    pub(crate) fn of(self, point: PointId, key: RequestKey) -> Result<WriteRequest, Problem> {
        let (value, unit) = match self.value {
            AskedValue::Number { number, unit } => {
                (Value::Number(number), unit.map(AskedUnit::of).transpose()?)
            }
            AskedValue::Boolean { boolean } => (Value::Boolean(boolean), None),
            AskedValue::Multistate { state } => (Value::Multistate(state), None),
            AskedValue::Text { text } => (Value::Text(FieldText::new(&text)), None),
        };
        Ok(WriteRequest {
            key,
            writer: person(&self.by)?,
            point,
            level: self.level.0,
            value,
            unit,
            reason: FieldText::new(&self.reason),
            end: match self.ends {
                None => AskedEnd::Default,
                Some(AskedEndBody::AfterMs(millis)) => {
                    AskedEnd::After(Duration::from_millis(millis))
                }
                Some(AskedEndBody::At(Time(time))) => AskedEnd::At(time),
            },
        })
    }
}

impl ReleaseBody {
    /// The request as the ledger takes it.
    ///
    /// # Errors
    ///
    /// When the name is none.
    pub(crate) fn of(self, claim: ClaimId) -> Result<ReleaseRequest, Problem> {
        Ok(ReleaseRequest {
            claim,
            by: person(&self.by)?,
            reason: self.reason.map(|reason| FieldText::new(&reason)),
        })
    }
}

impl AskedUnit {
    fn of(self) -> Result<PointUnit, Problem> {
        let unit = Unit::from_code(&self.code).ok_or_else(|| {
            Problem::body(
                "value.unit.code",
                "The node knows no such unit. Read the point for the one that it is in.",
            )
        })?;
        Ok(PointUnit {
            unit,
            scale: self.scale.into(),
        })
    }
}

fn personal<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Personal<String>, D::Error> {
    String::deserialize(deserializer).map(Personal::new)
}

fn person(name: &Personal<String>) -> Result<Writer, Problem> {
    let name = PersonName::new(name.reveal_personal());
    let name = name.map_err(|not_a_name| Problem::body("by", sentence(not_a_name)))?;
    Ok(Writer::PersonAsNamed(name))
}
