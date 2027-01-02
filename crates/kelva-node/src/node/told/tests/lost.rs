//! A try of which nobody knows whether it was stored, and a row that somebody else has changed.

use std::fs;

use DeviceState::{Offline, Online, Replaced};
use kelva_base::store::faults::At;
use kelva_drivers::contract::{DeviceIdentity, Replacement};

use super::*;

const STATES: [DeviceState; 3] = [Online, Offline, Replaced];

/// A row that is new, one that changes and one that goes. The try is lost, and before anybody can look what became of it the
/// device is told in the state from before, in the one of the try, or in a third one. And then each answer to the next try.
///
/// That every entry goes on from the one before it and that the rows agree with the last ones is looked at too.
#[test]
fn a_try_without_an_answer_is_neither_stored_twice_nor_forgotten_whatever_is_told_by_then() {
    use Answer::{LostAndNotStored, LostButStored, NotStored, Stored};
    let mut site = Site::new(1);
    let mut sum = 0;
    let mut cases = 0;
    for before in STATES {
        for wanted in STATES.into_iter().filter(|it| *it != before) {
            for by_then in STATES {
                for (first, second) in [
                    (LostButStored, Stored),
                    (LostAndNotStored, Stored),
                    (LostButStored, LostButStored),
                    (LostAndNotStored, LostButStored),
                    (LostAndNotStored, LostAndNotStored),
                    (LostButStored, NotStored),
                ] {
                    site.becomes(before);
                    let entries = site.told().len();
                    site.store.next = first;
                    site.says(0, wanted);
                    let is_lost = (0..22).any(|_| {
                        site.clock.advance(30 * SECOND);
                        site.look().is_err()
                    });
                    assert!(is_lost);
                    let is_stored = first == LostButStored;
                    assert_eq!(site.told().len(), entries + usize::from(is_stored));

                    // Nobody can look what became of it, so nothing is tried.
                    site.store.cannot_read = Some(StoreError::Busy);
                    let tries = site.store.tries;
                    site.becomes(by_then);
                    assert_eq!(site.store.tries, tries);
                    site.store.cannot_read = None;
                    site.store.next = second;
                    let _ = site.look();
                    site.store.next = Stored;
                    site.run(2 * SECOND, SECOND);

                    let word = json_word(by_then);
                    let told = site.told();
                    let what = format!("{before:?} {wanted:?} {by_then:?} {first:?} {second:?}");
                    assert_eq!(
                        told.last().map_or("online", |it| it.says().1),
                        word,
                        "{what}"
                    );
                    // It goes on from the state of the lost try when that was stored, and from the one before otherwise.
                    let is_from = if is_stored { wanted } else { before };
                    let more = usize::from(is_stored) + usize::from(is_from != by_then);
                    assert_eq!(told.len(), entries + more, "{what}");
                    sum = told.iter().map(|it| it.says().3).sum();
                    cases += 1;
                }
            }
        }
    }
    // A sum that no entry has yet is in the next one. So each change of the device is in one entry and in no second one.
    assert_eq!(cases, 108);
    assert!(sum <= site.health.devices[0].changes);
    for state in STATES {
        site.becomes(state);
    }
    let told = site.told();
    let sum: u64 = told.iter().map(|it| it.says().3).sum();
    assert_eq!(sum, site.health.devices[0].changes);
}

fn json_word(state: DeviceState) -> &'static str {
    counts_as(NetworkState::Up, state).unwrap().word()
}

/// The log of the real store goes away in the last step of the change, and is back a while later.
#[test]
fn an_answer_that_the_store_itself_has_lost_makes_no_second_entry() {
    let mut site = Site::new(1);
    site.run(2 * MINUTE, SECOND);
    let store = site.store.kept.store.clone();
    let from = site.store.kept.folder.0.join("node.db-wal");
    let to = site.store.kept.folder.0.join("away");
    let goes = (from.clone(), to.clone());
    store.put_in(At::TheCommit, move || {
        let _ = fs::rename(&goes.0, &goes.1);
    });
    site.says(0, Offline);
    assert_eq!(site.look(), Err(ChangeError::NotKnown(StoreError::Gone)));
    store.put_in(At::TheCommit, || ());
    // What this connection still reads says nothing of what the next start will find.
    let tries = site.store.tries;
    assert_eq!(site.look(), Ok(()));
    assert_eq!((site.store.readings, site.store.tries), (2, tries));
    fs::rename(&to, &from).unwrap();
    assert_eq!(site.look(), Ok(()));
    assert_eq!((site.store.readings, site.store.tries), (3, tries));
    assert_eq!(site.says_all(), says(&[("online", "offline", 120, 1)]));
}

/// Nobody knows that the beginning of it is stored when the end is told.
#[test]
fn the_end_of_a_replaced_device_names_the_other_one_also_when_its_beginning_had_no_answer() {
    let mut site = Site::new(1);
    site.run(2 * MINUTE, SECOND);
    site.says(0, Replaced);
    site.health.devices[0].last_replacement = Some(Replacement {
        at: site.clock.clock().now(),
        by: Some(DeviceIdentity::Bacnet(77)),
    });
    site.store.next = Answer::LostButStored;
    site.look().unwrap_err();
    site.store.cannot_read = Some(StoreError::Busy);
    site.becomes(Online);
    site.store.cannot_read = None;
    site.store.next = Answer::Stored;
    site.look().unwrap();
    let told = site.told();
    assert_eq!(told[1].says().1, "online");
    for entry in &told {
        assert_eq!(entry.body["other_device"]["bacnet_instance"], 77);
    }
}

/// The same as for a device. Once the answer is found out, nobody reads the rows again.
#[test]
fn a_try_of_a_network_without_an_answer_is_neither_stored_twice_nor_forgotten() {
    for answer in [Answer::LostAndNotStored, Answer::LostButStored] {
        let log = Log::new();
        let mut site = Site::new(1);
        site.network_is(NetworkTold::Up);
        site.run(2 * MINUTE, SECOND);
        site.network_is(NetworkTold::Degraded);
        site.store.next = answer;
        site.look().unwrap_err();
        site.store.next = Answer::Stored;
        site.store.readings = 0;
        site.run(3 * SECOND, SECOND);
        assert_eq!(site.says_all(), says(&[("up", "degraded", 120, 2)]));
        assert_eq!(site.store.readings, 1, "{answer:?}");
        site.network_is(NetworkTold::Down);
        site.run(SECOND, SECOND);
        assert_eq!(site.says_all()[1..], says(&[("degraded", "down", 124, 1)]));
        assert_eq!(log.with("somebody has changed the row").len(), 0);
    }
}

/// Once after a lost try, and once where nobody expects it.
#[test]
fn a_row_that_somebody_changes_by_hand_is_told_in_the_log_and_everything_goes_on_from_it() {
    let (device, other) = (device_id(0), device_id(1));
    let begins = format!("UPDATE node_told_health SET state = 'moved' WHERE subject = '{device}'");
    let another = format!("UPDATE node_told_health SET entry = 999 WHERE subject = '{device}'");
    let goes = format!("DELETE FROM node_told_health WHERE subject = '{device}'");
    let garbled = format!("UPDATE node_told_health SET state = 'lost' WHERE subject = '{device}'");
    for (answer, does, before) in [
        (Answer::LostAndNotStored, &begins, "moved"),
        (Answer::LostButStored, &begins, "moved"),
        (Answer::LostAndNotStored, &another, "offline"),
        (Answer::LostAndNotStored, &goes, "online"),
        (Answer::LostAndNotStored, &garbled, "online"),
        (Answer::Stored, &begins, "moved"),
        (Answer::Stored, &goes, "online"),
    ] {
        let log = Log::new();
        let mut site = Site::new(2);
        site.says(1, Offline);
        site.becomes(Offline);
        site.says(0, Replaced);
        let is_lost = answer != Answer::Stored;
        if is_lost {
            site.store.next = answer;
            assert!(site.look().is_err());
            site.store.next = Answer::Stored;
        }
        let count = site.store.kept.told().len();
        site.store.kept.by_hand(does);
        // It writes nothing to this row, and what it begins with has its first minute.
        site.look().unwrap();
        let lines = log.with("somebody has changed the row");
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains(&device.to_string()), "{lines:?}");
        site.run(59 * SECOND, SECOND);
        assert_eq!(site.store.kept.told().len(), count, "{answer:?} {does}");
        site.run(2 * SECOND, SECOND);
        let told = site.store.kept.told();
        assert_eq!(told.len(), count + 1, "{answer:?} {does}");
        // What the driver had counted until then is not told again.
        let (from, to, _, changes) = told[count].says();
        let said = (from, to, changes);
        assert_eq!(said, (before, "replaced", 0), "{answer:?} {does}");
        let rows = site.store.kept.rows();
        let other = (other.to_string(), "offline".to_owned(), rows[1].2);
        let replaced = (
            device.to_string(),
            "replaced".to_owned(),
            told[count].number,
        );
        assert_eq!(rows, [replaced, other]);
        assert_eq!(log.with("somebody has changed the row").len(), 1);
    }
}

/// The row says what a try without an answer wanted, and has not its number. Or nobody can read what it says.
#[test]
fn a_row_that_somebody_changes_to_look_like_a_lost_try_is_not_taken_for_it() {
    use Answer::{LostAndNotStored, LostButStored};
    let changed = "somebody has changed the row";
    let mut site = Site::new(1);
    site.becomes(Offline);
    let log = Log::new();
    site.says(0, Replaced);
    site.store.next = LostAndNotStored;
    site.look().unwrap_err();
    let by_hand = "UPDATE node_told_health SET state = 'replaced'";
    site.store.kept.by_hand(by_hand);
    site.store.next = Answer::Stored;
    site.run(MINUTE, SECOND);
    assert_eq!(
        (log.with(changed).len(), site.store.kept.told().len()),
        (1, 1)
    );

    let mut site = Site::new(1);
    site.run(2 * MINUTE, SECOND);
    site.says(0, Offline);
    site.store.next = LostButStored;
    site.look().unwrap_err();
    site.store
        .kept
        .by_hand("UPDATE node_told_health SET state = 'lost'");
    site.store.next = Answer::Stored;
    site.run(MINUTE, SECOND);
    // It is as a new one, so it has its first minute and nothing of what was counted before.
    assert_eq!(
        (log.with(changed).len(), site.store.kept.told().len()),
        (2, 1)
    );
    site.run(SECOND, SECOND);
    let told = site.store.kept.told();
    assert_eq!(told[1].says(), ("online", "offline", 121, 0));
}
