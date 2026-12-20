//! The simulated device as the node meets it: a BACnet client on one side, the script on the other.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod answers;
mod clock;
mod line;
mod loopback_udp;
mod points;
mod priorities;
mod program;
mod scenario;
mod script;
mod support;
