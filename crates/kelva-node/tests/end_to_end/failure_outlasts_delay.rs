//! The simulated device's failure to start, held against the rule that the node runs on that device.
//!
//! The scenario only moves the device and names no rule. The node's configuration for the simulated device names
//! the rule, so the check that the failure lasts long enough for that rule lives here, where both are known. It
//! compares durations: no clock, no device and no network.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kelva_bench_device::scenario::{FAN_COMMANDED_AT, FAN_PROVES_AT};
use kelva_node::configuration::check;
use kelva_runtime::rule::FaultRule;

/// The node's configuration for the simulated device, which names the rule that the node runs there.
const FILE: &str = "../../bench/crates/kelva-bench-device/node.toml";

/// The rule that the node runs against the simulated device: the pinned bundle that its configuration names,
/// loaded by the check that the start of the node calls.
fn rule() -> Arc<FaultRule> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
    let file =
        std::fs::read(&path).unwrap_or_else(|error| panic!("{FILE} cannot be read: {error}"));
    let configuration = check(&file).unwrap_or_else(|refused| panic!("{refused}"));
    Arc::clone(configuration.rule())
}

/// The delay that the failure must outlast before the rule reports it: the longest of the rule's timers.
///
/// A timer has a name and a length, and nothing the runtime offers says which of them the failure to start waits
/// for; the name is text on the rule's card, not a promise. The longest is never shorter than the one it waits
/// for, so this check may ask for a longer failure than the rule needs, and never passes one that is too short.
fn delay(rule: &FaultRule) -> Duration {
    let lengths = rule.timers().iter().map(|timer| timer.length);
    lengths
        .max()
        .expect("the rule waits before it reports a fault")
}

#[test]
fn the_fan_fails_to_prove_for_longer_than_the_rules_delay() {
    let rule = rule();
    let delay = delay(&rule);
    let failure = FAN_PROVES_AT
        .checked_sub(FAN_COMMANDED_AT)
        .expect("the fan proves after it is commanded");
    let id = rule.id();
    assert!(
        failure > delay,
        "the fan fails to prove for {failure:?}, which {id} must see outlast {delay:?}"
    );
}
