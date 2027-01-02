//! The node end to end, against the simulated BACnet device.
//!
//! - As a process of its own, on loopback UDP, in real time: the signals, the exit codes, the log on stderr, and what
//!   one process leaves for the next ([`site`]). [`slice`] walks the thin slice from the device to the API and back,
//!   in [`core_fault`] a part fails without which the node cannot go on, in [`restarted_api`] the API comes back, in
//!   [`going_on`] the rule goes on in the next process, in [`overrunning`] a scan thread loses frames, in
//!   [`service_manager`] somebody listens to what the node says of itself, and [`three_starts`] follows one store from a
//!   first start over a stop and a kill to its last.
//! - In this process, on a simulated clock and a link in memory ([`building`]): [`story`] tells the whole story of
//!   one fan, the same way every time. [`core_story`] walks what the core claims: its parts die, the clock is set back, and
//!   the next node goes on. It reads the log of all threads ([`whole_log`]), and so does [`replaced_recorder`], where a
//!   node starts after the event recorder of the last one was replaced.
//! - [`outside_checker`] reads the store of a node that has stopped, as a program does that knows nothing of the node.
//! - Started as root, the node refuses ([`as_root`]). A test that runs as root starts every other node as another user
//!   ([`node_user`]).
//! - The simulated device's failure to start lasts longer than the delay of the rule that the node runs on it, and
//!   none of its steps falls on a frame of that rule ([`failure_outlasts_delay`]). The node in this process finds the
//!   failure when the device plays it, however its reads and its frames lie ([`played_scenario`]).
//!
//! What each part does alone is tested inside its crate.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod as_root;
mod building;
mod core_fault;
mod core_story;
mod ending;
mod failure_outlasts_delay;
mod frozen_services;
mod going_on;
mod looking_ahead;
mod lost_recorder;
#[path = "../../src/node/tests/made_up_zones.rs"]
mod made_up_zones;
#[path = "../node_user/mod.rs"]
mod node_user;
mod outside_checker;
mod overrunning;
mod parked_loader;
mod played_scenario;
mod recording;
mod refusing;
mod replaced_recorder;
mod restarted_api;
mod running;
mod service_manager;
mod site;
mod slice;
mod story;
mod three_starts;
mod whole_log;
