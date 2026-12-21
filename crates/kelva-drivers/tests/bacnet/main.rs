//! The BACnet driver against the simulated device.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod callers;
mod diagnostics;
mod discovery;
mod exchanged_in_flight;
mod failure;
mod flood;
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
mod receiving;
mod releasing;
mod replaced;
mod segments;
mod silent_objects;
mod slot_age;
mod support;
mod writing;
