//! The configuration file: what the check takes and refuses, and `kelva-node --check` as a process.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "a failed unwrap or expect fails the test, and so does a panic; clippy.toml does not \
              cover a helper that is not a `#[test]`"
)]

mod accepted;
mod basis;
mod command;
mod fixture;
mod guide;
mod hostile;
#[path = "../../src/node/tests/made_up_zones.rs"]
mod made_up_zones;
#[path = "../node_user/mod.rs"]
mod node_user;
mod properties;
mod random_sites;
mod reading;
mod refused_fields;
mod refused_references;
mod refused_rows;
mod refused_whole;
mod rows;
mod simulated;
#[path = "../../src/node/tests/site_store.rs"]
mod site_store;
mod time_zone;
mod wanted;
