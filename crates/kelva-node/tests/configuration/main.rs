//! The configuration file: what the check takes and refuses, what a start makes of it on the head that the store has, and
//! `kelva-node --check` as a process.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod accepted;
mod asking;
mod basis;
mod command;
mod cut_off;
mod fixture;
mod guide;
mod hostile;
#[path = "../../src/node/tests/made_up_zones.rs"]
mod made_up_zones;
mod no_head;
#[path = "../node_user/mod.rs"]
mod node_user;
mod properties;
mod publishing;
mod random_sites;
mod reading;
mod refused_fields;
mod refused_references;
mod refused_rows;
mod refused_whole;
mod rows;
mod runs_by;
mod simulated;
#[path = "../../src/node/tests/site_store.rs"]
mod site_store;
mod starts;
mod stated_unit;
mod telling;
mod time_zone;
mod wanted;
mod ways_out;
