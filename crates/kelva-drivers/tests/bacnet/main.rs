//! The BACnet driver against the simulated device.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod callers;
mod diagnostics;
mod discovery;
mod failure;
mod hostile;
mod loopback_udp;
mod loss;
mod overlapping;
mod polling;
mod reader;
mod receiving;
mod replaced;
mod segments;
mod silent_objects;
mod support;
mod writing;
