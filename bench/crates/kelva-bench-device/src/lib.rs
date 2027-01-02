//! A simulated BACnet field controller that a test starts, steers and stops.
//!
//! The controller runs one supply fan: a commandable binary output starts it and a binary input
//! proves that it runs ([`Point`] lists every point). It is served by rusty-bacnet's own server,
//! so the node talks to it with ordinary BACnet requests. A test steers it from the other side,
//! through [`SimulatedDevice`]: what a sensor reads, whether the fan proves, what another system
//! holds in a priority slot, and whether the device answers at all.
//!
//! # The links
//!
//! - [`SimulatedDevice::start_in_memory`] for tests on Tokio's paused clock. Nothing leaves the
//!   process and no request moves the clock, so every run is the same.
//! - [`SimulatedDevice::start_on`] is the same with an [`InMemoryLink`], where the device can be
//!   restarted or replaced and the node's end can fail and come back. [`SimulatedDevice::start_at`]
//!   puts more devices on the same link, each at an address of its own.
//! - [`SimulatedDevice::start_on_free_loopback_udp_port`] for a test in real time, on UDP at a
//!   free port of 127.0.0.1, and [`SimulatedDevice::start_on_loopback_udp_port`] at a port that is
//!   given. Each binds 127.0.0.1 itself, so the device answers this machine alone. The
//!   `kelva-bench-device` program runs it with one or the other.
//!
//! Do not pause the clock over UDP. Tokio advances a paused clock whenever every task waits, and a
//! task that waits for a socket counts as waiting: a request then times out, now and then, with
//! its answer already on the way.
//!
//! # A device that lies
//!
//! [`SimulatedDevice::answer_with`] puts anything in the place of one property's answer: a wrong type,
//! NaN, an error, an answer about another object. [`SimulatedDevice::answer_after`] makes the device
//! slow and [`SimulatedDevice::refuse_multiple`] makes it an old one, which reads one property at a
//! time. [`SimulatedDevice::ignore`] makes it lose every read of one object, and
//! [`SimulatedDevice::answer_in_segments`] makes it send its answers in pieces. The points behind it
//! keep their true values.
//!
//! # Scope
//!
//! This is the first part of the simulation bench (`docs/design/simulation-bench.md`, AIO-212).
//! It has no plant model, and it is a development dependency only: nothing in `crates/` may build
//! with it, which `scripts/check-bench-containment.py` checks.

mod answers;
mod controller;
mod device;
mod free_port;
mod line;
mod link;
mod point;
pub mod scenario;

pub use answers::{Flaw, Instead};
pub use device::{DeviceError, DeviceOptions, SimulatedDevice};
pub use line::{InMemoryLink, NodePort};
pub use point::{ACTIVE, INACTIVE, Point};
