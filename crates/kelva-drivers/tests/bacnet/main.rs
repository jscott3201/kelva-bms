//! The BACnet driver against the simulated device.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod diagnostics;
mod discovery;
mod failure;
mod hostile;
mod loopback_udp;
mod loss;
mod polling;
mod reader;
mod receiving;
mod segments;
mod silent_objects;
mod support;
