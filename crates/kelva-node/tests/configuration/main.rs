//! The configuration file: what the check takes and refuses, and `kelva-node --check` as a process.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod accepted;
mod command;
mod fixture;
mod guide;
mod hostile;
#[path = "../node_user/mod.rs"]
mod node_user;
mod properties;
mod reading;
mod refused_fields;
mod refused_references;
mod refused_whole;
mod simulated;
