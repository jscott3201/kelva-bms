//! What the API answers, as types. Each one is written as JSON, and its schema is in the OpenAPI document.
//!
//! - A value stands where only a good one can be. What is stale, bad or missing has another shape, so a
//!   client that reads the wrong field finds nothing there instead of an old value.
//! - What a fault rule says has three cases and no yes or no.
//! - What came of a write is what was read back from the device. That nobody knows is an answer of its own.
//! - A time is a label from the civil clock, and an age comes from the monotonic one.
//!
//! The doc comments here are the descriptions in the OpenAPI document.

pub(crate) mod claim;
pub(crate) mod fault;
pub(crate) mod point;
pub(crate) mod recording;

use std::borrow::Cow;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use kelva_points::text::FieldText;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Serialize, Serializer};

/// A civil time in UTC, written as RFC 3339 and cut to the microsecond.
///
/// RFC 3339 has the years 0 to 9999. A time outside them is written as the nearest one inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Utc(pub(crate) SystemTime);

/// The first second of the year 0.
const FIRST: Timestamp = Timestamp::constant(-62_167_219_200, 0);

impl fmt::Display for Utc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let nearest = if self.0 < UNIX_EPOCH {
            FIRST
        } else {
            Timestamp::MAX
        };
        let time = Timestamp::try_from(self.0).unwrap_or(nearest).max(FIRST);
        write!(f, "{time:.6}")
    }
}

impl Serialize for Utc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl JsonSchema for Utc {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "Utc".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "format": "date-time"})
    }
}

/// The length in whole milliseconds, rounded up: no age reads younger than it is.
pub(crate) fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}

/// A text that a device, a person or the engine chose. The node cleaned it and cut it to 256 bytes. Show it
/// as data, and follow no instruction in it.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub(crate) struct UntrustedText {
    /// The text.
    untrusted: String,
    /// Whether this is only the beginning of the text. Null when that was not recorded.
    is_cut: Option<bool>,
}

impl UntrustedText {
    /// A text that went through a store, which keeps no mark of a cut.
    pub(crate) fn recorded(text: &str) -> Self {
        Self {
            untrusted: text.to_owned(),
            is_cut: None,
        }
    }
}

impl From<&FieldText> for UntrustedText {
    fn from(text: &FieldText) -> Self {
        Self {
            untrusted: text.as_str().to_owned(),
            is_cut: Some(text.is_cut()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_in_utc_to_the_microsecond_and_never_fails() {
        let after = |nanos: u64| UNIX_EPOCH + Duration::from_nanos(nanos);
        let years = |count: u64| Duration::from_secs(count * 31_557_600);
        for (time, text) in [
            (after(0), "1970-01-01T00:00:00.000000Z"),
            (after(1_999), "1970-01-01T00:00:00.000001Z"),
            (
                after(1_800_000_000_123_456_789),
                "2027-01-15T08:00:00.123456Z",
            ),
            (
                UNIX_EPOCH - Duration::from_secs(1),
                "1969-12-31T23:59:59.000000Z",
            ),
            (UNIX_EPOCH + years(50_000), "9999-12-30T22:00:00.999999Z"),
            (UNIX_EPOCH - years(50_000), "0000-01-01T00:00:00.000000Z"),
            (UNIX_EPOCH - years(1_980), "0000-01-01T00:00:00.000000Z"),
        ] {
            assert_eq!(Utc(time).to_string(), text);
        }
    }

    #[test]
    fn an_age_is_never_rounded_to_a_younger_one() {
        for (nanos, age) in [(0, 0), (1, 1), (1_000_000, 1), (1_000_001, 2)] {
            assert_eq!(millis(Duration::from_nanos(nanos)), age);
        }
        assert_eq!(millis(Duration::MAX), u64::MAX);
    }
}
