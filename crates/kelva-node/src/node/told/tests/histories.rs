//! Histories at random: whatever the devices, the store and the starts do, the journal goes on from entry to entry and agrees
//! with the rows.

use DeviceState::{NotAsked, Offline, Online, Replaced};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

use super::*;

const DEVICES: usize = 3;

#[derive(Clone, Debug)]
enum Step {
    Device(usize, DeviceState),
    Network(NetworkState, NetworkTold),
    /// Time passes, with a look at its end.
    Passes(Duration),
    Store(Answer),
    CanRead(bool),
    NodeStarts,
    ServiceStarts,
    /// Somebody makes the row of a device, or that of the network, one that nobody can read.
    Spoils(usize, &'static str),
}

/// By the state, and by the subject. There may be another one of the same device already, and no two subjects are the same.
const SPOILED: [&str; 2] = ["state = 'lost'", "subject = subject || '-' || rowid"];

fn steps() -> impl Strategy<Value = Vec<Step>> {
    use Answer::{LostAndNotStored, LostButStored, NotStored, Stored};
    let state = select(&[Online, Offline, Replaced, NotAsked][..]);
    let network = select(vec![
        Step::Network(NetworkState::Up, NetworkTold::Up),
        Step::Network(NetworkState::Degraded, NetworkTold::Degraded),
        Step::Network(NetworkState::Stopped, NetworkTold::Down),
    ]);
    let time = select(&[1, 30, 60, 300, 600][..]);
    let answer = select(&[Stored, NotStored, LostButStored, LostAndNotStored][..]);
    let step = prop_oneof![
        6 => (0..DEVICES, state).prop_map(|(device, state)| Step::Device(device, state)),
        2 => network,
        10 => time.prop_map(|time| Step::Passes(time * SECOND)),
        4 => answer.prop_map(Step::Store),
        2 => any::<bool>().prop_map(Step::CanRead),
        1 => select(vec![Step::NodeStarts, Step::ServiceStarts]),
        1 => (0..=DEVICES, select(&SPOILED[..])).prop_map(|(of, does)| Step::Spoils(of, does)),
    ];
    vec(step, 1..80)
}

impl Site {
    fn does(&mut self, step: &Step) {
        match *step {
            Step::Device(number, state) => self.says(number, state),
            Step::Network(state, counts_as) => {
                self.health.state = state;
                self.network_is(counts_as);
            }
            Step::Passes(time) => self.run(time, time),
            Step::Store(answer) => self.store.next = answer,
            Step::CanRead(can) => self.store.cannot_read = (!can).then_some(StoreError::Busy),
            Step::NodeStarts => {
                self.changes = 0;
                self.starts_again();
            }
            Step::ServiceStarts => self.service_starts_again(),
            Step::Spoils(number, does) => {
                let subject = self.counts().into_keys().nth(number);
                self.spoils(&subject.unwrap(), does);
            }
        }
    }

    /// How often each has changed since the node started.
    fn counts(&self) -> BTreeMap<String, u64> {
        let devices = self.health.devices.iter();
        let devices = devices.map(|it| (it.device.to_string(), it.changes));
        let network = (network_id().to_string(), self.changes);
        devices.chain([network]).collect()
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_journal_and_the_rows_agree_after_every_look_and_no_change_is_told_twice_or_lost(steps in steps()) {
        let mut site = Site::new(DEVICES.try_into().unwrap());
        let mut is_one_run = true;
        let mut before = BTreeMap::new();
        for step in &steps {
            if matches!(step, Step::NodeStarts) {
                site.counts().into_iter().for_each(|(of, count)| *before.entry(of).or_insert(0) += count);
            }
            site.does(step);
            site.told();
            is_one_run &= !matches!(step, Step::NodeStarts | Step::ServiceStarts | Step::Spoils(..));
        }
        // Everything can be stored again, and everything gets worse and then well. When the first end finds that somebody has
        // changed its row, the others begin anew, and their ten minutes too.
        site.store.next = Answer::Stored;
        site.store.cannot_read = None;
        for (device, counts_as) in [(Replaced, NetworkTold::Down), (Online, NetworkTold::Up)] {
            site.does(&Step::Network(NetworkState::Up, counts_as));
            (0..DEVICES).for_each(|number| site.says(number, device));
            site.run(22 * MINUTE, 30 * SECOND);
        }
        let told = site.told();
        prop_assert_eq!(site.store.kept.rows(), []);
        for (subject, changes) in site.counts() {
            let changes = changes + before.get(&subject).copied().unwrap_or_default();
            let of_it = told.iter().filter(|it| it.subject == subject);
            let sum: u64 = of_it.map(|it| it.says().3).sum();
            // What a start or somebody's hand makes it forget is in no entry. And when a row goes by hand after a try without
            // an answer, nobody can know that the try was stored.
            let is_spoiled = site.spoiled.iter().any(|it| it.0 == subject);
            let is_right = sum == changes || (!is_one_run && (sum < changes || is_spoiled));
            prop_assert!(is_right, "{sum} of {changes} of {subject}: {told:?}");
        }
    }
}
