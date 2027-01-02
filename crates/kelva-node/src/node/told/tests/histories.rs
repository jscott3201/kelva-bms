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
}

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
    ];
    vec(step, 1..80)
}

impl Site {
    fn does(&mut self, step: &Step) {
        match *step {
            Step::Device(number, state) => self.says(number, state),
            Step::Network(state, counts_as) => {
                self.changes += u64::from(self.counts_as != Some(counts_as));
                (self.health.state, self.counts_as) = (state, Some(counts_as));
            }
            Step::Passes(time) => self.run(time, time),
            Step::Store(answer) => self.store.next = answer,
            Step::CanRead(can) => self.store.cannot_read = (!can).then_some(StoreError::Busy),
            Step::NodeStarts => {
                self.changes = 0;
                self.starts_again();
            }
            Step::ServiceStarts => self.service_starts_again(),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_journal_and_the_rows_agree_after_every_look_and_every_change_is_told_once(steps in steps()) {
        let mut site = Site::new(DEVICES.try_into().unwrap());
        let mut is_one_run = true;
        for step in &steps {
            site.does(step);
            site.told();
            is_one_run &= !matches!(step, Step::NodeStarts | Step::ServiceStarts);
        }
        // Everything can be stored again, and everything gets worse and then well.
        site.store.next = Answer::Stored;
        site.store.cannot_read = None;
        for (device, counts_as) in [(Replaced, NetworkTold::Down), (Online, NetworkTold::Up)] {
            site.does(&Step::Network(NetworkState::Up, counts_as));
            (0..DEVICES).for_each(|number| site.says(number, device));
            site.run(11 * MINUTE, 30 * SECOND);
        }
        let told = site.told();
        prop_assert_eq!(site.store.kept.rows(), []);
        let counts = site.health.devices.iter().map(|it| (it.device.to_string(), it.changes));
        for (subject, changes) in counts.chain([(network_id().to_string(), site.changes)]) {
            let of_it = told.iter().filter(|it| it.subject == subject);
            let sum: u64 = of_it.map(|it| it.says().3).sum();
            // What a start forgets is in no entry.
            prop_assert!(sum == changes || !is_one_run, "{sum} of {changes} of {subject}: {told:?}");
        }
    }
}
