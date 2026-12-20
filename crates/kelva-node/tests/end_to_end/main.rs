//! The node end to end, against the simulated BACnet device.
//!
//! - As a process of its own, on loopback UDP, in real time: the signals, the exit codes, the log on stderr, and what
//!   one process leaves for the next ([`site`]). [`slice`] walks the thin slice from the device to the API and back.
//! - In this process, on a simulated clock and a link in memory ([`building`]): [`story`] tells the whole story of
//!   one fan, the same way every time.
//!
//! What each part does alone is tested inside its crate.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod building;
mod ending;
mod refusing;
mod running;
mod site;
mod slice;
mod story;
