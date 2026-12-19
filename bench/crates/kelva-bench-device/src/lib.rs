//! A simulated BACnet field controller that a test starts, steers and stops.
//!
//! The controller runs one supply fan: a commandable binary output starts it and a binary input
//! proves that it runs ([`Point`] lists every point). It is served by rusty-bacnet's own server,
//! so the node talks to it with ordinary BACnet requests. A test steers it from the other side,
//! through [`SimulatedDevice`]: what a sensor reads, whether the fan proves, what another system
//! holds in a priority slot, and whether the device answers at all.
//!
//! # Two links
//!
//! - [`SimulatedDevice::start_in_memory`] for tests on Tokio's paused clock. Nothing leaves the
//!   process and no request moves the clock, so every run is the same.
//! - [`SimulatedDevice::start_on_loopback_udp`] for the node binary, in real time.
//!
//! Do not pause the clock over UDP. Tokio advances a paused clock whenever every task waits, and a
//! task that waits for a socket counts as waiting: a request then times out, now and then, with
//! its answer already on the way.
//!
//! # Scope
//!
//! This is the first part of the simulation bench (`docs/design/simulation-bench.md`, AIO-212).
//! It has no plant model, and it is a development dependency only: nothing in `crates/` may build
//! with it, which `scripts/check-bench-containment.py` checks.

mod controller;
mod device;
mod link;
mod point;
pub mod scenario;

pub use device::{DeviceError, DeviceOptions, SimulatedDevice};
pub use point::{ACTIVE, INACTIVE, Point};
