//! The simulated device as the node meets it: a BACnet client on one side, the script on the other.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod answers;
mod clock;
mod line;
mod loopback_udp;
mod points;
mod priorities;
mod program;
mod scenario;
mod script;
mod segment;
mod support;
