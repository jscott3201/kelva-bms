//! The latest-value table as its writers and readers see it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod checks;
mod concurrency;
mod enabling;
mod published;
mod quality;
mod records;
mod support;
mod time;
