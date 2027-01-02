//! The BACnet driver against the simulated device.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod callers;
mod diagnostics;
mod discovery;
mod exchanged_in_flight;
mod failure;
mod flood;
mod health_copy;
mod heartbeat;
mod hostile;
mod in_line;
mod loopback_udp;
mod loss;
mod orders;
mod overlapping;
mod polling;
mod read_back;
mod read_back_withheld;
mod reader;
mod receive_end;
mod receiving;
mod recorded;
mod recorded_endings;
mod releasing;
mod replaced;
mod segments;
mod silent_objects;
mod slot_age;
mod support;
mod writing;
