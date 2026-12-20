//! Reads the body of a change.

use std::fmt;
use std::time::Duration;

use axum::body::Body;
use http_body_util::{BodyExt, LengthLimitError};
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use tokio::time::timeout;

use crate::door::body_too_large;
use crate::limits::Limits;
use crate::problem::{Code, Problem};

/// Reads a body to its end and makes a `T` of it. The door has cut the body off at its limit, and made sure
/// that it says it is JSON.
///
/// # Errors
///
/// When it is too long, does not arrive in `limits.body_time`, or is not a `T`. JSON that is nested deeper
/// than 128 levels, a number that is too large for its type, a name that `T` does not have or has twice, and
/// anything with a list in it, are no `T`.
pub(crate) async fn json<T: DeserializeOwned>(body: Body, limits: &Limits) -> Result<T, Problem> {
    let longest: Duration = limits.body_time;
    let body = timeout(longest, body.collect()).await.map_err(|_| {
        let detail = format!("The body must arrive within {} s.", longest.as_secs());
        Problem::new(Code::BodyTooSlow, detail)
    })?;
    let body = body.map_err(|error| {
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&error);
        while let Some(this) = cause {
            if this.is::<LengthLimitError>() {
                return body_too_large(limits.body_bytes);
            }
            cause = this.source();
        }
        Problem::new(Code::InvalidBody, "The body did not arrive whole.")
    })?;
    let body = body.to_bytes();
    let body = serde_json::from_slice(&body).and_then(|NoList| serde_json::from_slice(&body));
    body.map_err(|error| {
        // The words of the parser can repeat what was sent, so only the place is told.
        let detail = format!(
            "The JSON is not what this operation takes, at line {}, column {}. The OpenAPI document has its form.",
            error.line(),
            error.column()
        );
        Problem::new(Code::InvalidBody, detail)
    })
}

/// JSON without a list in it. No operation takes one, and serde would take the parts of an object from a list as
/// well, by their order.
struct NoList;

impl<'de> Deserialize<'de> for NoList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for NoList {
    type Value = Self;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("anything but a list")
    }

    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<Self, Self>()?.is_some() {}
        Ok(self)
    }
}
