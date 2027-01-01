//! A fault rule of the library, run from the point table to the record of each frame.
//!
//! The rule is AHU-0039: a supply fan that does not do what it is told. It compares the fan's command
//! with its status, and reports a fault when they have differed for 15 s. Every test moves a simulated
//! clock and none of them sleeps.
//!
//! [`engine_units`] is about no rule: it holds the node's conversions against the engine's.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod answers;
mod arrivals;
mod engine_units;
mod gaps;
mod gate;
mod losses;
mod properties;
mod queue;
mod support;
mod time;
mod vectors;
