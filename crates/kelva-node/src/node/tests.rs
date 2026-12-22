//! The whole node in this process, with the real parts: the store, the BACnet driver, command authority, the rule
//! and the API, against the simulated device.
//!
//! The clock of the node and the one of Tokio go on together, as fast as the work is done.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod building;
mod counting;
mod off_loopback;
mod order;
mod recording;
mod releasing;
mod remaining;
mod starting;
mod telling;
mod watching;
