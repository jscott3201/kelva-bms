//! A store that takes no change for a while. The rule goes on meanwhile.

use DeviceState::{Offline, Online, Replaced};

use kelva_drivers::contract::LastError;

use super::*;

#[test]
fn a_trouble_that_comes_back_while_the_store_is_closed_has_one_entry_with_the_sum_and_says_it_is_late()
 {
    let mut site = Site::new(1);
    site.run(2 * MINUTE, SECOND);
    site.store.next = Answer::NotStored;
    site.becomes(Offline);
    site.becomes(Online);
    let fails = |site: &mut Site, text: &str| {
        let (at, text) = (site.clock.clock().now(), text.to_owned());
        site.health.devices[0].last_error = Some(LastError { at, text });
    };
    fails(&mut site, "no answer");
    site.becomes(Offline);
    fails(&mut site, "something of later");
    assert_eq!(site.says_all(), []);
    site.store.next = Answer::Stored;
    site.look().unwrap();
    let begun = 120 + 22 * 60 + 30;
    assert_eq!(site.says_all(), says(&[("online", "offline", begun, 3)]));
    // It has the time at which that was told and what the driver said then, and nothing of when the store took it.
    let [entry] = &site.told()[..] else {
        panic!("one entry")
    };
    assert_eq!((entry.at, entry.is_late), (begun, true));
    assert_eq!(entry.body["last_error"]["text"], "no answer");
    site.becomes(Online);
    assert!(!site.told()[1].is_late);
}

#[test]
fn a_trouble_that_ends_and_comes_back_while_the_store_is_closed_has_no_entry_and_the_next_has_the_sum()
 {
    let mut site = Site::new(1);
    site.becomes(Offline);
    site.store.next = Answer::NotStored;
    site.becomes(Online);
    site.becomes(Offline);
    site.store.next = Answer::Stored;
    let tries = site.store.tries;
    site.run(MINUTE, SECOND);
    assert_eq!((site.says_all().len(), site.store.tries), (1, tries));
    site.becomes(Online);
    let ended = 3 * 660 + 60 + 30;
    assert_eq!(
        site.says_all()[1],
        says(&[("offline", "online", ended, 3)])[0]
    );
}

/// The one entry goes from replaced to online, so it is about the other device.
#[test]
fn the_end_of_a_replaced_device_that_was_lost_while_the_store_is_closed_names_the_other_one() {
    let mut site = Site::new(1);
    site.run(2 * MINUTE, SECOND);
    site.is_replaced();
    site.look().unwrap();
    site.store.next = Answer::NotStored;
    site.becomes(Offline);
    site.becomes(Online);
    site.store.next = Answer::Stored;
    site.look().unwrap();
    // It was no longer replaced from the first look on that saw it lost.
    let expected = [
        ("online", "replaced", 120, 1),
        ("replaced", "online", 150, 2),
    ];
    assert_eq!(site.says_all(), says(&expected));
    assert_eq!(site.others(), [77, 77]);
}

/// What was told in between is only in the log. A worse state has the time of its own. A better one has that at which the one of
/// the row, or one as bad, was last over.
#[test]
fn whatever_was_told_while_the_store_was_closed_has_one_entry_with_the_one_time_of_the_trouble() {
    for (before, meanwhile, expected) in [
        (Replaced, &[Offline, Online][..], ("replaced", "online", 1)),
        (Offline, &[Online, Replaced], ("offline", "replaced", 2)),
        (Offline, &[Replaced, Online], ("offline", "online", 2)),
        (
            Offline,
            &[Online, Replaced, Online],
            ("offline", "online", 3),
        ),
        (
            Replaced,
            &[Online, Offline, Online],
            ("replaced", "online", 1),
        ),
    ] {
        let mut site = Site::new(1);
        site.becomes(before);
        site.store.next = Answer::NotStored;
        meanwhile.iter().for_each(|state| site.becomes(*state));
        site.store.next = Answer::Stored;
        site.look().unwrap();
        let (from, to, place) = expected;
        let changes = meanwhile.len().try_into().unwrap();
        let expected = [
            ("online", from, 30, 1),
            (from, to, place * 660 + 30, changes),
        ];
        assert_eq!(site.says_all(), says(&expected));
    }
}

/// The same with a state that the driver does not have yet.
#[test]
fn a_lost_device_that_is_slow_and_then_well_while_the_store_is_closed_goes_from_offline_to_online()
{
    use Answer::{NotStored, Stored};
    let mut site = Site::new(1);
    let mut trouble = Trouble::<DeviceTold>::new(device_id(0), None, 0);
    for (state, changes, answer) in [
        (DeviceTold::Offline, 1, Stored),
        (DeviceTold::Slow, 2, NotStored),
        (DeviceTold::Online, 3, NotStored),
        (DeviceTold::Online, 3, Stored),
    ] {
        site.store.next = answer;
        for _ in 0..22 {
            site.clock.advance(30 * SECOND);
            let at = site.clock.clock().now();
            let seen = Seen {
                of: device_id(0),
                state: Some(state),
                changes,
                network: Some(network_id()),
                health: &site.health.devices[0],
            };
            trouble.sees(at, &seen, &site.telling.stamps);
            let _ = trouble.tell(&mut site.store, site.telling.by, at);
        }
    }
    let expected = [
        ("online", "offline", 30, 1),
        ("offline", "online", 660 + 30, 2),
    ];
    assert_eq!(site.says_all(), says(&expected));
}

/// Nobody knows of it any more, and the promise leaves that out.
#[test]
fn a_service_that_starts_again_while_the_store_is_closed_goes_on_from_the_row() {
    let mut site = Site::new(2);
    site.becomes(Offline);
    site.store.next = Answer::NotStored;
    site.says(1, Offline);
    site.becomes(Online);
    site.says(1, Online);
    site.becomes(Offline);
    site.service_starts_again();
    site.store.next = Answer::Stored;
    site.run(11 * MINUTE, 30 * SECOND);
    assert_eq!(site.says_all().len(), 1);
    // What the driver had counted by then was told or is gone, and is not told a second time.
    site.becomes(Online);
    let started = 4 * 660;
    assert_eq!(
        site.says_all()[1],
        says(&[("offline", "online", started + 30, 1)])[0]
    );
}

/// Each change may wait for seconds, and a look is to be over soon.
#[test]
fn a_look_makes_no_second_try_after_one_that_was_refused_and_no_one_that_always_is_holds_up_another()
 {
    let mut site = Site::new(4);
    site.run(2 * MINUTE, SECOND);
    site.store.next = Answer::NotStored;
    for device in 0..4 {
        site.says(device, Offline);
    }
    for tries in 1..=8 {
        assert!(matches!(site.look(), Err(ChangeError::NotStored(_))));
        assert_eq!(site.store.tries, tries);
    }
    // The store takes changes again, but for the row of the second device and the entry of the third one.
    for (table, device) in [("node_told_health", 1), ("base_journal", 2)] {
        site.store.kept.by_hand(&format!(
            "CREATE TRIGGER {table}_refuses BEFORE INSERT ON {table} WHEN NEW.subject = '{}'
            BEGIN SELECT RAISE(ABORT, 'no'); END",
            device_id(device)
        ));
    }
    site.store.next = Answer::Stored;
    for _ in 0..3 {
        assert!(matches!(site.look(), Err(ChangeError::NotStored(_))));
    }
    // Neither of the two has a row without its entry, or the reverse.
    let told = site.told();
    let subjects: BTreeSet<_> = told.iter().map(|it| it.subject.clone()).collect();
    assert_eq!(
        subjects,
        [0, 3].map(|device| device_id(device).to_string()).into()
    );
}
