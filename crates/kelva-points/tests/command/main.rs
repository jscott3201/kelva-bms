//! The command path with the BACnet driver, on a simulated device and a ledger in a real file.
//!
//! Every test here goes through [`support::Site`], which looks at each request that writes at the moment it
//! leaves the node, and at each call of the command path for a slot. So what has to hold for every write, and that
//! each kind of work has its [turn](turns), is checked in every test, whatever the test is about. Only [`slow_disk`], [`service_holds_store`] and
//! one test of [`closed_handles`] do not: their time is the real one, and their device is a list of slots. Neither do
//! [`counted_losses`] and [`moved_places`], which need [`two_devices`]: each of them is such a list.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod any_order;
mod boot_wait;
mod closed_handles;
mod counted_losses;
mod crashes;
mod edited_ledger;
mod halting;
mod heartbeat;
mod known_orders;
mod log;
mod lost_devices;
mod many_claims;
mod moved_places;
mod off_loopback;
mod on_its_way;
mod refusals;
mod service_holds_store;
mod slow_disk;
mod storage;
mod stuck_releases;
mod support;
mod time_of_the_disk;
mod turns;
mod two_devices;
mod waiting_releases;
mod wire;
mod write_and_release;
