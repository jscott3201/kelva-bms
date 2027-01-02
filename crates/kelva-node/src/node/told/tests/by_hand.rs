//! Rows that somebody changes while the node runs. Only a try without an answer makes the node read them then, and here that is
//! one of another device.

use DeviceState::{Offline, Online, Replaced};

use super::*;

const CHANGED: &str = "somebody has changed the row";
const SPOILED: &str = "cannot be read and is taken away";

/// Device 0 and the network are in trouble, and so is device 1, which then comes and goes.
fn in_trouble() -> Site {
    let mut site = Site::new(2);
    site.says(1, Offline);
    site.network_is(NetworkTold::Down);
    site.becomes(Offline);
    for state in [Online, Offline, Online, Offline] {
        site.says(1, state);
        site.run(MINUTE, SECOND);
    }
    site
}

/// Device 1 gets worse, and nobody knows whether that was stored. The store takes everything again after it.
fn loses_a_try(site: &mut Site, answer: Answer) {
    site.says(1, Replaced);
    site.store.next = answer;
    site.look().unwrap_err();
    site.store.next = Answer::Stored;
}

#[test]
fn one_whose_row_nobody_can_read_any_more_is_told_again_and_ends_and_all_others_go_on_as_they_were()
{
    let (device, other) = (device_id(0).to_string(), device_id(1).to_string());
    let network = network_id().to_string();
    for (subject, best, worse) in [(&device, "online", "offline"), (&network, "up", "down")] {
        for answer in [Answer::LostAndNotStored, Answer::LostButStored] {
            let what = format!("{subject} {answer:?}");
            let log = Log::new();
            let mut site = in_trouble();
            site.spoils(subject, "state = 'lost'");
            loses_a_try(&mut site, answer);
            // It is found at the next look, and the store keeps it for a while.
            let found = 660 + 4 * 60 + 1;
            site.store.next = Answer::NotStored;
            site.run(30 * SECOND, SECOND);
            site.store.next = Answer::Stored;
            let all = [
                (best, worse, 30, 1),
                (best, worse, found, 0),
                (worse, best, found + 90, 1),
            ];
            site.run(30 * SECOND, SECOND);
            assert_eq!(site.says_of(subject), says(&all[..1]), "{what}");
            site.run(SECOND, SECOND);
            assert_eq!(site.says_of(subject), says(&all[..2]), "{what}");

            site.says(0, Online);
            site.network_is(NetworkTold::Up);
            site.run(11 * MINUTE, 30 * SECOND);
            assert_eq!(site.says_of(subject), says(&all), "{what}");
            // The other one has each of its changes once.
            let of_other = [
                ("online", "offline", 30, 1),
                ("offline", "replaced", 900, 5),
            ];
            assert_eq!(site.says_of(&other), says(&of_other), "{what}");
            let lines = (log.with(CHANGED).len(), log.with(SPOILED).len());
            assert_eq!(lines, (0, 1), "{what}");
        }
    }
}

/// Its end is told and the store has not taken it yet.
#[test]
fn one_that_is_well_when_nobody_can_read_its_row_any_more_has_no_further_entry_and_the_others_go_on()
 {
    let (device, other) = (device_id(0).to_string(), device_id(1).to_string());
    for answer in [Answer::LostAndNotStored, Answer::LostButStored] {
        let log = Log::new();
        let mut site = in_trouble();
        site.says(0, Online);
        site.store.next = Answer::NotStored;
        site.run(11 * MINUTE, SECOND);
        site.spoils(&device, "state = 'lost'");
        loses_a_try(&mut site, answer);
        site.run(11 * MINUTE, SECOND);
        let once = [("online", "offline", 30, 1)];
        assert_eq!(site.says_of(&device), says(&once), "{answer:?}");
        let of_other = [once[0], ("offline", "replaced", 900 + 660, 5)];
        assert_eq!(site.says_of(&other), says(&of_other), "{answer:?}");
        let lines = (log.with(CHANGED).len(), log.with(SPOILED).len());
        assert_eq!(lines, (0, 1), "{answer:?}");
    }
}

/// Taken away, with another state, or put in for one that had none: a device of the site, and one that it does not have.
#[test]
fn a_row_that_is_gone_or_another_one_makes_everything_go_on_from_the_rows_with_one_line() {
    let (device, other) = (device_id(0).to_string(), device_id(1).to_string());
    let (network, stranger) = (network_id().to_string(), device_id(7).to_string());
    let goes = |of: &str| format!("DELETE FROM node_told_health WHERE subject = '{of}'");
    let becomes = |of: &str, state: &str| {
        format!("UPDATE node_told_health SET state = '{state}' WHERE subject = '{of}'")
    };
    let begins = format!("INSERT INTO node_told_health VALUES ('{stranger}', 'moved', 1)");
    for (subject, does, (before, after)) in [
        (&device, goes(&device), ("online", "offline")),
        (&device, becomes(&device, "moved"), ("moved", "offline")),
        (&network, goes(&network), ("up", "down")),
        (
            &network,
            becomes(&network, "degraded"),
            ("degraded", "down"),
        ),
        (&stranger, begins, ("moved", "online")),
    ] {
        for answer in [Answer::LostAndNotStored, Answer::LostButStored] {
            let what = format!("{does} {answer:?}");
            let log = Log::new();
            let mut site = in_trouble();
            site.store.kept.by_hand(&does);
            let entries = site.says_of(subject).len();
            loses_a_try(&mut site, answer);
            site.run(2 * MINUTE, SECOND);
            let expected = [(before, after, 901, 0)];
            assert_eq!(site.says_of(subject)[entries..], says(&expected), "{what}");
            // What the other one had counted is gone too, unless that was stored.
            let is_stored = answer == Answer::LostButStored;
            let (since, changes) = if is_stored { (900, 5) } else { (901, 0) };
            let of_other = [
                ("online", "offline", 30, 1),
                ("offline", "replaced", since, changes),
            ];
            assert_eq!(site.says_of(&other), says(&of_other), "{what}");
            let lines = log.with(CHANGED);
            assert_eq!(lines.len(), 1, "{what}: {lines:?}");
            assert!(lines[0].contains(subject), "{what}: {lines:?}");
            assert_eq!(log.with(SPOILED).len(), 0, "{what}");
        }
    }
}
