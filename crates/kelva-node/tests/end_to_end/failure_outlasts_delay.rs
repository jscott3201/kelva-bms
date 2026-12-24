//! The simulated device's failure to start, held against the rule that the node runs on that device.
//!
//! The scenario only moves the device and names no rule. The node's configuration for the simulated device names
//! the rule, so the checks that tie the two live here, where both are known. They compare durations: no clock, no
//! device and no network.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kelva_base::time_zone::SystemZones;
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
    let zones = SystemZones::at("/no/such/folder");
    let configuration = check(&file, &zones).unwrap_or_else(|refused| panic!("{refused}"));
    Arc::clone(configuration.rule())
}

/// The delay that the failure must outlast before the rule can report it: the longer of the rule's settling time
/// and its longest timer.
///
/// A timer has a name and a length, and nothing the runtime offers says which of them the failure to start waits
/// for; the name is text on the rule's card, not a promise. The settling time is the longest sum of delays along
/// one path to the fault, in whole periods, worked out from the program itself, so it also counts delays in a row
/// and delays that the card does not name. The longer of the two is never shorter than the wait on the failure's
/// own path, so the check may ask for a longer failure than the rule needs.
///
/// Outlasting it is necessary, not sufficient: how often the node reads the device, and where the rule's frames
/// fall against the scenario, also decide whether the rule reports the failure. Playing the scenario through the
/// node covers those, and is a follow-up issue.
fn delay(rule: &FaultRule) -> Duration {
    let lengths = rule.timers().iter().map(|timer| timer.length);
    let longest = lengths.max().unwrap_or_default();
    longest.max(rule.settling())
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

/// With the rule's frames a whole number of periods from the scenario's start, as the bench's own test reads the
/// device, no step of the scenario falls on a frame: each frame sees the device before a step or after it, never
/// the step itself. A node runs the rule at the offset of its instance, so whoever plays the scenario to a node
/// starts it at one of those instants.
#[test]
fn no_step_of_the_scenario_falls_on_a_frame_of_the_rule() {
    let rule = rule();
    let period = Duration::from_secs(rule.period().seconds());
    for at in [FAN_COMMANDED_AT, FAN_PROVES_AT] {
        let id = rule.id();
        let on_a_frame = at.as_nanos() % period.as_nanos() == 0;
        assert!(
            !on_a_frame,
            "a step at {at:?} falls on a frame of {id} every {period:?}"
        );
    }
}
