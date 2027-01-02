//! The states and their words.

use serde_json::json;

use super::*;

/// Both sets in the order of the design, which decides what the worst of ten minutes is.
#[test]
fn each_set_begins_with_its_best_state_and_gets_worse_with_each_word() {
    fn words<S: State>() -> Vec<&'static str> {
        assert_eq!(S::BEST, S::ALL[0]);
        assert!(S::ALL.is_sorted_by(|one, next| one < next), "{:?}", S::ALL);
        assert!(S::ALL.iter().all(|it| json!(it) == json!(it.word())));
        S::ALL.iter().map(|it| it.word()).collect()
    }
    assert_eq!(words::<NetworkTold>(), ["up", "degraded", "down"]);
    let devices = [
        "online",
        "slow",
        "back_unconfirmed",
        "changed",
        "moved",
        "offline",
        "no_route",
        "replaced",
    ];
    assert_eq!(words::<DeviceTold>(), devices);
}

/// Also one that the driver still has as lost or replaced.
#[test]
fn a_device_counts_for_itself_only_while_the_link_of_its_network_is_open() {
    let devices = [
        (DeviceState::NotAsked, None),
        (DeviceState::Online, Some(DeviceTold::Online)),
        (DeviceState::Offline, Some(DeviceTold::Offline)),
        (DeviceState::Replaced, Some(DeviceTold::Replaced)),
    ];
    for (device, counts) in devices {
        for network in [NetworkState::Up, NetworkState::Degraded] {
            assert_eq!(counts_as(network, device), counts, "{network:?} {device:?}");
        }
        for next_start in [Duration::ZERO, MINUTE] {
            assert_eq!(counts_as(NetworkState::Down { next_start }, device), None);
        }
        for network in [NetworkState::Starting, NetworkState::Stopped] {
            assert_eq!(counts_as(network, device), None, "{network:?} {device:?}");
        }
    }
}
