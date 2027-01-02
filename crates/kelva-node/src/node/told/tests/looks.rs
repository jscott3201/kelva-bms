//! Each row of the rule for a device, from what the driver says to the entry.

use DeviceState::{NotAsked, Offline, Online, Replaced};
use NetworkState::{Down, Starting, Stopped, Up};
use kelva_base::journal::{Actor, NodeService, Subject, Who, last_of_kind};
use kelva_drivers::contract::{Failure, FailureKind};
use serde_json::json;

use super::*;

/// What changes at a second.
#[derive(Clone, Copy)]
enum Now {
    Device(DeviceState),
    Network(NetworkState),
}
use Now::{Device, Network};

const WAITS: NetworkState = Down { next_start: MINUTE };

/// What is told of one device that does this, with a look each second until `until`.
fn told_of(does: &[(u64, Now)], until: u64, mut at_each: impl FnMut(&Site, u64)) -> Site {
    let mut site = Site::new(1);
    for second in 0..=until {
        for (_, now) in does.iter().filter(|(at, _)| *at == second) {
            match *now {
                Device(state) => site.says(0, state),
                Network(state) => site.health.state = state,
            }
        }
        at_each(&site, second);
        site.look().unwrap();
        site.clock.advance(SECOND);
    }
    site
}

#[test]
fn a_device_is_told_by_the_worst_of_its_last_ten_minutes_and_only_while_its_network_is_up() {
    let silent = [(0, Device(Offline))];
    for (what, does, until, expected) in [
        (
            "never answers, just under a minute",
            &silent[..],
            59,
            &[][..],
        ),
        ("never answers", &silent, 60, &[("online", "offline", 0, 1)]),
        (
            "nothing was asked of it for a while, and then it does not answer",
            &[(0, Device(NotAsked)), (100, Device(Offline))],
            160,
            &[("online", "offline", 100, 2)],
        ),
        (
            "lost for 40 s in its first minute",
            &[(10, Device(Offline)), (50, Device(Online))],
            3600,
            &[],
        ),
        (
            "lost later, told at once, and back for just under ten minutes",
            &[(100, Device(Offline)), (1000, Device(Online))],
            1599,
            &[("online", "offline", 100, 1)],
        ),
        (
            "back for ten minutes",
            &[(100, Device(Offline)), (1000, Device(Online))],
            1600,
            &[
                ("online", "offline", 100, 1),
                ("offline", "online", 1000, 1),
            ],
        ),
        (
            "replaced, then silent, then back",
            &[
                (100, Device(Replaced)),
                (200, Device(Offline)),
                (500, Device(Online)),
            ],
            1100,
            &[
                ("online", "replaced", 100, 1),
                ("replaced", "offline", 200, 2),
                ("offline", "online", 500, 0),
            ],
        ),
        (
            "its network fails with it, for an hour",
            &[
                (100, Network(WAITS)),
                (100, Device(Offline)),
                (3700, Network(Starting)),
                (3701, Network(Up)),
                (3701, Device(Online)),
            ],
            7200,
            &[],
        ),
        (
            "its network fails while it is lost, and it is back with that",
            &[
                (100, Device(Offline)),
                (200, Network(WAITS)),
                (300, Network(Up)),
                (300, Device(Online)),
            ],
            900,
            // Nobody saw when it came back.
            &[("online", "offline", 100, 1), ("offline", "online", 300, 1)],
        ),
        (
            "nothing is asked of it any more while it is lost",
            &[(100, Device(Offline)), (200, Device(NotAsked))],
            3600,
            &[("online", "offline", 100, 1)],
        ),
    ] {
        let site = told_of(does, until, |_, _| ());
        assert_eq!(site.says_all(), says(expected), "{what}");
    }
}

/// The driver keeps it as replaced through every failure of the network.
#[test]
fn a_replaced_device_is_not_told_while_its_network_is_down_starts_or_was_stopped() {
    for state in [WAITS, Starting, Stopped] {
        let does = [(0, Network(state)), (0, Device(Replaced))];
        let site = told_of(&does, 3600, |_, _| ());
        assert_eq!(site.says_all(), [], "{state:?}");
    }
}

#[test]
fn a_step_of_the_time_of_day_decides_nothing() {
    let does = [(100, Device(Offline)), (1000, Device(Online))];
    for step in [Duration::ZERO, 48 * 60 * MINUTE] {
        let site = told_of(&does, 1600, |site, second| {
            let now = site.clock.clock().now().civil();
            match second {
                50 | 1100 => site.clock.set_civil(now + step),
                120 | 1599 => site.clock.set_civil(now - step),
                _ => {}
            }
        });
        let step = i64::try_from(step.as_secs()).unwrap();
        let expected = [
            ("online", "offline", 100 + step, 1),
            ("offline", "online", 1000, 1),
        ];
        assert_eq!(site.says_all(), says(&expected), "{step}");
        assert_eq!(site.told()[1].at, 1600);
    }
}

/// The network is the other id of the entry of its device. The entry of a network names none.
#[test]
fn an_entry_is_by_the_service_of_its_own_about_the_network_or_the_device_at_the_time_of_the_look() {
    let mut site = Site::new(1);
    site.counts_as = Some(NetworkTold::Up);
    site.run(2 * MINUTE, SECOND);
    site.says(0, Offline);
    (site.counts_as, site.changes) = (Some(NetworkTold::Down), 1);
    site.health.last_failure = Some(Failure {
        at: site.clock.clock().now(),
        kind: FailureKind::Link,
        text: "no such network".to_owned(),
    });
    site.look().unwrap();
    let service = NodeService::HealthEvents;
    let sql = "SELECT id FROM base_service WHERE code = 'health_events'";
    let other = Connection::open(site.store.kept.folder.store()).unwrap();
    let id: String = other.query_row(sql, [], |row| row.get(0)).unwrap();
    let id = id.parse().unwrap();
    for (kind, subject, others, evidence) in [
        (
            "node.device.health_changed",
            Subject::of(device_id(0)),
            vec![Subject::of(network_id())],
            json!({"before": "online", "after": "offline", "since_utc_us": 120_000_000, "changes": 1,
                "last_error": null, "other_device": null}),
        ),
        (
            "node.network.health_changed",
            Subject::of(network_id()),
            Vec::new(),
            json!({"before": "up", "after": "down", "since_utc_us": 120_000_000, "changes": 1,
                "last_failure": {"at_utc_us": 120_000_000, "kind": "link", "text": "no such network"}}),
        ),
    ] {
        let entry = site
            .store
            .kept
            .writer
            .read(|moment| last_of_kind(moment, kind, u64::MAX));
        let entry = entry.unwrap().unwrap();
        assert_eq!(entry.actor, Actor::from(Who::Service { service, id }));
        assert_eq!((entry.subject, entry.others), (subject, others));
        assert_eq!(entry.civil, UNIX_EPOCH + 2 * MINUTE);
        assert!(!entry.recorded_late);
        assert_eq!(serde_json::from_str::<Json>(&entry.body).unwrap(), evidence);
    }
}
