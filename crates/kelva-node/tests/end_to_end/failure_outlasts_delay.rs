//! The simulated device's failure to start, held against the rule that the node runs on that device.
//!
//! The scenario only moves the device and names no rule. The node's configuration for the simulated device names
//! the rule, so the checks that tie the two live here, where both are known. They compare what is configured, and play
//! nothing.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use kelva_bench_device::scenario::{FAN_COMMANDED_AT, FAN_PROVES_AT};
use kelva_drivers::contract::PointAddress;
use kelva_node::configuration::{Configuration, Site, check};
use kelva_points::point::Kind;
use kelva_runtime::rule::FaultRule;

use crate::building::Building;
use crate::made_up_zones::none;

/// The node's configuration for the simulated device, which names the rule that the node runs there.
const FILE: &str = "../../bench/crates/kelva-bench-device/node.toml";

/// The rule that the node runs against the simulated device: the pinned bundle that its configuration names,
/// loaded by the check that the start of the node calls.
fn rule() -> Arc<FaultRule> {
    Arc::clone(configuration().site().rule())
}

fn configuration() -> Configuration {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(FILE);
    let file =
        std::fs::read(&path).unwrap_or_else(|error| panic!("{FILE} cannot be read: {error}"));
    check(&file, &none()).unwrap_or_else(|refused| panic!("{refused}"))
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
/// fall against the scenario, also decide whether the rule reports the failure.
/// [`played_scenario`](crate::played_scenario) plays the scenario through the node and covers those.
pub(crate) fn delay(rule: &FaultRule) -> Duration {
    let lengths = rule.timers().iter().map(|timer| timer.length);
    let longest = lengths.max().unwrap_or_default();
    longest.max(rule.settling())
}

/// How long the fan fails to prove.
fn failure() -> Duration {
    FAN_PROVES_AT
        .checked_sub(FAN_COMMANDED_AT)
        .expect("the fan proves after it is commanded")
}

#[test]
fn the_fan_fails_to_prove_for_longer_than_the_rules_delay() {
    let rule = rule();
    let delay = delay(&rule);
    let failure = failure();
    let id = rule.id();
    assert!(
        failure > delay,
        "the fan fails to prove for {failure:?}, which {id} must see outlast {delay:?}"
    );
}

/// At the worst the device is read a whole poll interval after the command, and the first frame after that read is a whole
/// period later. Only then does the delay begin. Each of the two waits is a little shorter than that, as the next read
/// or frame comes within a whole one. So a failure as long as all three together is found before it ends, wherever
/// the reads and the frames lie. [`played_scenario`](crate::played_scenario) plays four places, and none is quite the worst.
#[test]
fn the_fan_fails_to_prove_for_as_long_as_the_node_can_take_to_say_it() {
    let configuration = configuration();
    let site = configuration.site();
    let interval = site.network().limits.poll_interval;
    let period = Duration::from_secs(site.rule().period().seconds());
    let (failure, latest) = (failure(), delay(site.rule()) + interval + period);
    assert!(
        failure >= latest,
        "the fan fails to prove for {failure:?}, and the node can take {latest:?} to say it"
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

/// What feeds each input of the rule, in the order of their names: where the device has it, its kind, and how long a value
/// of it lasts.
fn feeds(site: &Site) -> Vec<(&str, PointAddress, Kind, Duration)> {
    let mut feeds: Vec<_> = site
        .inputs()
        .iter()
        .map(|input| {
            let mut points = site.points().iter();
            let fed = points.find(|it| it.point.id == input.point).unwrap();
            let point = &fed.point;
            (
                &*input.input,
                fed.source.address,
                point.kind(),
                point.stale_after,
            )
        })
        .collect();
    feeds.sort_by_key(|(input, ..)| *input);
    feeds
}

/// The node in the process of a test has a file of its own, with other ids and addresses. Everything else that decides when
/// the rule sees the fan is the same in the simulated device's own file: the rule, the device's instance, the limits of the
/// driver, and what feeds the rule. So [`played_scenario`](crate::played_scenario) speaks for that file too.
#[tokio::test(start_paused = true)]
async fn the_node_that_the_scenario_is_played_to_watches_the_fan_as_the_devices_own_file_says() {
    let device = configuration();
    let played = Building::new().await.configuration(device.api());
    let [device, played] = [device.site(), played.site()];
    assert_eq!(played.rule().id(), device.rule().id());
    assert_eq!(played.rule().identity(), device.rule().identity());
    let [of_device, of_played] = [device.network(), played.network()];
    assert_eq!(of_played.device.instance, of_device.device.instance);
    assert_eq!(of_played.limits, of_device.limits);
    assert_eq!(feeds(played), feeds(device));
}
