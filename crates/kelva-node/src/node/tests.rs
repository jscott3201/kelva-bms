//! The whole node in this process, with the real parts: the store, the BACnet driver, command authority, the rule
//! and the API, against the simulated device.
//!
//! The clock of the node and the one of Tokio go on together, as fast as the work is done.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod any_fault;
mod boot_wait;
pub mod building;
pub mod counting;
pub mod failing;
mod failing_start;
mod file_authority;
pub mod given_up;
mod held_locks;
mod long_reads;
mod looking_ahead;
pub mod made_up_zones;
mod metering;
mod off_loopback;
pub mod order;
pub mod publishing;
pub mod recording;
mod records;
pub mod releasing;
mod remaining;
pub mod site_store;
mod starting;
mod stated_unit;
pub mod telling;
mod told_to_systemd;
pub mod watching;
mod zone_data;
