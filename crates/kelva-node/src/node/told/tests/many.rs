//! A network with 250 devices, on copies of the health that are made up.

use DeviceState::{NotAsked, Offline, Online};

use super::*;

const MANY: u16 = 250;

/// A look a second in the first minutes and then one each ten, for an hour.
fn an_hour(site: &mut Site) {
    site.run(2 * MINUTE, SECOND);
    site.run(58 * MINUTE, 10 * SECOND);
}

/// The driver opens the link again each minute, and the network stays up. So the first minute does not begin again.
#[test]
fn every_device_of_a_silent_network_is_told_after_the_first_minute_and_no_start_tells_it_again() {
    let mut site = Site::new(MANY);
    for device in 0..MANY.into() {
        site.says(device, Offline);
    }
    site.look().unwrap();
    for minute in 0..60 {
        let count = if minute == 0 { 0 } else { MANY };
        assert_eq!(site.store.kept.rows().len(), usize::from(count));
        site.health.reopened += 1;
        site.run(MINUTE, if minute < 2 { SECOND } else { 10 * SECOND });
    }
    let told = site.says_all();
    assert_eq!(told.len(), usize::from(MANY));
    let (before, after) = ("online".to_owned(), "offline".to_owned());
    assert!(
        told.iter()
            .all(|it| *it == (before.clone(), after.clone(), 0, 1))
    );

    // One of them is back when the node starts, and nobody saw when that was.
    site.starts_again();
    site.health.devices[5].state = Online;
    an_hour(&mut site);
    site.service_starts_again();
    an_hour(&mut site);
    let told = site.told();
    assert_eq!(told.len(), usize::from(MANY) + 1);
    assert_eq!(told[250].subject, device_id(5).to_string());
    assert_eq!(told[250].says(), ("offline", "online", 3601, 0));
    // The others were told from their rows, so the end of each is told.
    site.becomes(Online);
    let told = site.told();
    assert_eq!(told.len(), usize::from(MANY) + 2);
    assert_eq!(told[251].says().1, "online");
}

#[test]
fn a_first_start_with_many_devices_of_which_one_never_answers_has_one_entry() {
    let mut site = Site::new(MANY);
    for device in 0..MANY.into() {
        site.says(device, NotAsked);
    }
    site.health.state = NetworkState::Starting;
    site.run(5 * SECOND, SECOND);
    site.health.state = NetworkState::Degraded;
    site.run(5 * SECOND, SECOND);
    for device in 0..MANY.into() {
        site.says(device, if device == 117 { Offline } else { Online });
    }
    an_hour(&mut site);
    assert_eq!(site.says_all(), says(&[("online", "offline", 11, 2)]));
    assert_eq!(site.told()[0].subject, device_id(117).to_string());
}

#[test]
fn a_device_that_comes_and_goes_for_an_hour_has_one_entry_and_the_last_one_counts_all_of_it() {
    let mut site = Site::new(MANY);
    for half_minute in 0..120 {
        site.says(
            3,
            if half_minute % 2 == 0 {
                Offline
            } else {
                Online
            },
        );
        site.run(30 * SECOND, SECOND);
    }
    let [(_, after, since, changes)] = &site.says_all()[..] else {
        panic!("{:?}", site.says_all());
    };
    assert_eq!((after.as_str(), *since, *changes), ("offline", 61, 3));
    site.run(10 * MINUTE, SECOND);
    assert_eq!(
        site.says_all()[1],
        says(&[("offline", "online", 3571, 117)])[0]
    );
}
