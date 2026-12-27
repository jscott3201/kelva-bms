//! The configuration file that comes with the simulated device, which the guide page "Run the node against the
//! simulated device" has a person copy.
//!
//! A change to that file alone runs this test: `scripts/ci-lanes.sh` gives every file under `bench/` the Rust lane.

use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use crate::fixture::{accepted, edit};

const FILE: &str = "../../bench/crates/kelva-bench-device/node.toml";

fn file() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
    std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!("the configuration file of the simulated device cannot be read at {FILE}: {error}")
    })
}

/// As it is shipped, nobody has confirmed its level table, so the node it starts writes nothing.
#[test]
fn the_file_of_the_simulated_device_is_accepted_and_lets_the_node_write_nothing() {
    let configuration = accepted(&file());
    assert_eq!(configuration.level_table().confirmation(), None);
    assert_eq!(configuration.allow_list().len(), 1);
}

/// With the three lines that the guide page has a person write in place of `confirmed = false`, the table is
/// confirmed by that person at that time.
#[test]
fn the_file_of_the_simulated_device_with_its_table_confirmed_is_accepted_as_confirmed() {
    let lines = "confirmed = true\nconfirmed_by = \"Ada\"\nconfirmed_at = 2026-12-20T15:00:00Z";
    let text = edit(&file(), "confirmed = false", lines);
    let configuration = accepted(&text);
    let confirmation = configuration.level_table().confirmation();
    let confirmation = confirmation.expect("the table is confirmed");
    assert_eq!(confirmation.by.reveal_personal(), "Ada");
    let at = UNIX_EPOCH + Duration::from_secs(1_797_778_800);
    assert_eq!(confirmation.at, at);
    assert_eq!(configuration.allow_list().len(), 1);
}
