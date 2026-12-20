//! The node as a process of its own, against the simulated device on loopback UDP, in real time.
//!
//! What the parts do is tested inside the crate, on a clock of its own. Here are the signals, the exit codes, the
//! log on stderr, and what one process leaves for the next.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod ending;
mod refusing;
mod running;
mod site;
