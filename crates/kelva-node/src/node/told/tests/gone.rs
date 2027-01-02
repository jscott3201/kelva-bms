//! Networks and devices that the site has no longer.

use DeviceState::Offline;
use kelva_base::journal::last_of_kind;

use super::*;

/// The node is stopped while this device and its network are in trouble, and starts without the device.
fn starts_without_it() -> Site {
    let mut site = Site::new(2);
    site.says(1, Offline);
    site.becomes(Offline);
    site.health.devices.remove(0);
    site.starts_again();
    site
}

/// Nobody knows any more which network it was on, or how it is.
fn ends_once(site: &Site, at: i64) {
    let told = site.told();
    assert_eq!(told.len(), 3);
    assert_eq!(told[2].subject, device_id(0).to_string());
    assert_eq!(told[2].says(), ("offline", "online", at, 0));
    assert_eq!(told[2].body["reason"], "no_longer_in_the_site");
    assert_eq!(told[2].body["last_error"], Json::Null);
    assert!(told[..2].iter().all(|it| it.body.get("reason").is_none()));
}

/// The last entry of a device.
fn names_no_network(site: &mut Site) {
    let kind = "node.device.health_changed";
    let writer = &mut site.store.kept.writer;
    let entry = writer.read(|moment| last_of_kind(moment, kind, u64::MAX));
    assert_eq!(entry.unwrap().unwrap().others, []);
}

#[test]
fn the_trouble_of_a_device_that_is_no_longer_in_the_site_ends_once_whatever_the_store_answers() {
    for answer in [
        Answer::Stored,
        Answer::NotStored,
        Answer::LostButStored,
        Answer::LostAndNotStored,
    ] {
        let mut site = starts_without_it();
        site.store.next = answer;
        let _ = site.look();
        site.store.next = Answer::Stored;
        site.run(3 * SECOND, SECOND);
        ends_once(&site, 660);
        names_no_network(&mut site);
        // Nothing of it is left, for the next start either.
        site.starts_again();
        site.run(11 * MINUTE, 30 * SECOND);
        ends_once(&site, 660);
    }
}

#[test]
fn a_node_that_dies_before_or_after_the_end_is_stored_ends_it_at_the_next_start_and_not_twice() {
    for answer in [
        Answer::NotStored,
        Answer::LostButStored,
        Answer::LostAndNotStored,
    ] {
        let mut site = starts_without_it();
        site.store.next = answer;
        assert!(site.look().is_err());
        site.starts_again();
        site.store.next = Answer::Stored;
        site.run(3 * SECOND, SECOND);
        // Nothing but the row knew of the end that was not stored, so that start ends it itself.
        let is_stored = answer == Answer::LostButStored;
        ends_once(&site, if is_stored { 660 } else { 661 });
    }
}

#[test]
fn a_device_that_was_well_goes_without_an_entry_and_one_that_comes_back_begins_as_a_new_one() {
    let mut site = Site::new(2);
    site.says(1, Offline);
    site.run(30 * SECOND, SECOND);
    let gone = site.health.devices.split_off(1);
    site.run(MINUTE, SECOND);
    assert_eq!(site.says_all(), []);
    site.health.devices.extend(gone);
    site.run(61 * SECOND, SECOND);
    assert_eq!(site.says_all(), says(&[("online", "offline", 91, 1)]));
    // While the node runs too.
    site.health.devices.truncate(1);
    site.look().unwrap();
    assert_eq!(
        site.says_all()[1],
        says(&[("offline", "online", 151, 0)])[0]
    );
    names_no_network(&mut site);
}

/// Nobody knows that its trouble is stored, and it goes before anybody can look.
#[test]
fn a_device_that_goes_while_its_beginning_has_no_answer_ends_when_that_was_stored_and_is_forgotten_otherwise()
 {
    for (answer, entries) in [(Answer::LostButStored, 2), (Answer::LostAndNotStored, 0)] {
        let log = Log::new();
        let mut site = Site::new(2);
        site.run(2 * MINUTE, SECOND);
        site.says(1, Offline);
        site.store.next = answer;
        site.look().unwrap_err();
        site.store.next = Answer::Stored;
        site.store.cannot_read = Some(StoreError::Busy);
        site.health.devices.truncate(1);
        site.run(3 * SECOND, SECOND);
        site.store.cannot_read = None;
        site.run(3 * SECOND, SECOND);
        let told = [("online", "offline", 120, 1), ("offline", "online", 121, 0)];
        assert_eq!(site.says_all(), says(&told[..entries]), "{answer:?}");
        assert_eq!(log.with("somebody has changed the row").len(), 0);
    }
}

#[test]
fn the_trouble_of_a_network_that_is_no_longer_in_the_site_ends_too() {
    let mut site = Site::new(0);
    (site.counts_as, site.changes) = (Some(NetworkTold::Down), 1);
    site.run(61 * SECOND, SECOND);
    site.starts_again();
    site.health.network = NetworkId::mint(UNIX_EPOCH, [2; 10]).unwrap();
    site.counts_as = Some(NetworkTold::Up);
    site.look().unwrap();
    let expected = [("up", "down", 1, 1), ("down", "up", 61, 0)];
    assert_eq!(site.says_all(), says(&expected));
    let told = site.told();
    assert_eq!(told[1].subject, network_id().to_string());
    assert_eq!(told[1].body["reason"], "no_longer_in_the_site");
}
