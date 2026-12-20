//! Reads the body of a change.

use std::time::Duration;

use axum::body::Body;
use http_body_util::{BodyExt, LengthLimitError};
use serde::de::DeserializeOwned;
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
/// than 128 levels, a number that is too large for its type, and a name that `T` does not have or has twice, are no
/// `T`.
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
    serde_json::from_slice(&body.to_bytes()).map_err(|error| {
        // The words of the parser can repeat what was sent, so only the place is told.
        let detail = format!(
            "The JSON is not what this operation takes, at line {}, column {}. The OpenAPI document has its form.",
            error.line(),
            error.column()
        );
        Problem::new(Code::InvalidBody, detail)
    })
}
