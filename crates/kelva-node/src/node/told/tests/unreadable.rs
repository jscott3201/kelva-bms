//! Rows that say nothing, rows with a wrong number, and a table that cannot be read.

use DeviceState::{Offline, Online};

use super::*;

const SPOILED: &str = "cannot be read and is taken away";
const CLOSED: &str = "what was told of the networks and devices cannot be read";

/// A site whose device 0 was told as lost before this start, and somebody did this to its row.
fn starts_after(does: &str) -> Site {
    let mut site = Site::new(2);
    site.becomes(Offline);
    site.store.kept.by_hand(does);
    site.starts_again();
    (site.store.readings, site.store.tries) = (0, 0);
    site
}

/// By its subject, which is very long or no text at all, and by its state.
fn spoiled() -> [String; 3] {
    [
        "subject = hex(zeroblob(500000))",
        "subject = CAST(x'ff41' AS TEXT)",
        "state = 'lost'",
    ]
    .map(|what| format!("UPDATE node_told_health SET {what}"))
}

#[test]
fn a_row_that_says_nothing_is_taken_away_with_one_line_and_its_device_begins_as_a_new_one() {
    for does in spoiled() {
        for (state, more) in [(Offline, 1), (Online, 0)] {
            let log = Log::new();
            let mut site = starts_after(&does);
            site.says(0, state);
            site.look().unwrap();
            assert_eq!(site.store.kept.rows(), [], "{does}");
            site.run(11 * MINUTE, 30 * SECOND);
            let told = site.store.kept.told();
            assert_eq!(told.len(), 1 + more, "{does}");
            assert!(told[1..].iter().all(|it| it.says().0 == "online"));
            assert_eq!(site.store.kept.rows().len(), more);
            // No start meets it again.
            site.starts_again();
            site.run(MINUTE, SECOND);
            let lines = log.with(SPOILED);
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].len() < 300, "{lines:?}");
        }
    }
}

#[test]
fn as_long_as_such_a_row_may_be_there_nothing_is_told_of_its_device_and_the_log_says_it_once() {
    let [.., by_its_state] = spoiled();
    for answer in [
        Answer::NotStored,
        Answer::LostAndNotStored,
        Answer::LostButStored,
    ] {
        let log = Log::new();
        let mut site = starts_after(&by_its_state);
        site.says(1, Offline);
        site.store.next = answer;
        site.look().unwrap_err();
        let is_gone = answer == Answer::LostButStored;
        assert_eq!(site.store.kept.rows().is_empty(), is_gone);
        if !is_gone {
            site.run(5 * MINUTE, 30 * SECOND);
            // Nothing was stored since, of either device.
            assert_eq!(site.store.kept.rows().len(), 1);
            assert_eq!(site.store.kept.told().len(), 1);
        }
        site.store.next = Answer::Stored;
        site.run(2 * MINUTE, SECOND);
        let told = site.store.kept.told();
        let subjects: BTreeSet<_> = told[1..].iter().map(|it| it.subject.clone()).collect();
        assert_eq!(
            subjects,
            [0, 1].map(|device| device_id(device).to_string()).into()
        );
        // The rule went on meanwhile, so the trouble has its own time.
        assert!(told[1..].iter().all(|it| it.says().2 == 660), "{told:?}");
        assert_eq!((told.len(), site.store.kept.rows().len()), (3, 2));
        assert_eq!(log.with(SPOILED).len(), 1);
    }
}

#[test]
fn a_row_that_the_store_never_lets_go_holds_up_no_other_device() {
    let log = Log::new();
    let [.., by_its_state] = spoiled();
    let refuses = "CREATE TRIGGER stays BEFORE DELETE ON node_told_health
        BEGIN SELECT RAISE(ABORT, 'no'); END";
    let mut site = starts_after(&by_its_state);
    site.store.kept.by_hand(refuses);
    site.says(1, Offline);
    site.run(2 * MINUTE, SECOND);
    // Each look tries it once, and the store took one change beside that.
    assert_eq!(site.store.tries, 120 + 1);
    let told = site.store.kept.told();
    assert_eq!(
        (told.len(), &told[1].subject),
        (2, &device_id(1).to_string())
    );
    site.store.kept.by_hand("DROP TRIGGER stays");
    site.look().unwrap();
    let told = site.store.kept.told();
    assert_eq!(
        (told.len(), &told[2].subject),
        (3, &device_id(0).to_string())
    );
    assert_eq!(log.with(SPOILED).len(), 1);
}

/// The first, the one in between or the last of three.
#[test]
fn a_row_that_the_store_never_lets_go_holds_up_no_other_one_that_cannot_be_read() {
    for stays in 0..3 {
        let mut site = Site::new(3);
        (0..3).for_each(|device| site.says(device, Offline));
        site.run(61 * SECOND, SECOND);
        let [.., by_its_state] = spoiled();
        site.store.kept.by_hand(&by_its_state);
        site.starts_again();
        let subject = device_id(stays.try_into().unwrap()).to_string();
        site.store.kept.by_hand(&format!(
            "CREATE TRIGGER stays BEFORE DELETE ON node_told_health WHEN OLD.subject = '{subject}'
            BEGIN SELECT RAISE(ABORT, 'no'); END"
        ));
        site.store.tries = 0;
        // One refusal is the last removal of its look, and the one after it is the first of the next.
        site.look().unwrap_err();
        site.look().unwrap_err();
        let rows = site.store.kept.rows();
        assert_eq!((rows.len(), &rows[0].0), (1, &subject));
        assert_eq!(site.store.tries, 2 + 2);
        site.run(2 * MINUTE, SECOND);
        let told = site.store.kept.told().split_off(3);
        let told: BTreeSet<_> = told.into_iter().map(|it| it.subject).collect();
        let others = (0..3).filter(|it| *it != stays);
        let others = others.map(|it| device_id(it.try_into().unwrap()).to_string());
        assert_eq!(told, others.collect(), "{stays}");
    }
}

/// The row id of one that is gone is free, and the next row of anybody gets it.
#[test]
fn a_row_that_got_the_place_of_one_that_was_taken_away_stays_while_nobody_can_read_the_table() {
    let [.., by_its_state] = spoiled();
    let mut site = starts_after(&by_its_state);
    site.says(0, Online);
    site.says(1, Offline);
    site.store.next = Answer::NotStored;
    site.run(61 * SECOND, SECOND);
    // Both are stored in one look, and neither has an answer.
    site.store.next = Answer::LostButStored;
    site.look().unwrap_err();
    let rows = site.store.kept.rows();
    assert_eq!((rows.len(), &rows[0].0), (1, &device_id(1).to_string()));
    site.store.next = Answer::Stored;
    site.store.cannot_read = Some(StoreError::Busy);
    site.run(3 * SECOND, SECOND);
    assert_eq!(site.store.kept.rows(), rows);
    site.store.cannot_read = None;
    site.run(3 * SECOND, SECOND);
    assert_eq!(
        (site.store.kept.rows(), site.store.kept.told().len()),
        (rows, 2)
    );
}

/// A number is only ever compared with itself.
#[test]
fn a_row_with_a_wrong_number_still_says_what_was_told() {
    for entry in ["9223372036854775807", "-7"] {
        let does = format!("UPDATE node_told_health SET entry = {entry}");
        let mut site = starts_after(&does);
        site.run(11 * MINUTE, 30 * SECOND);
        assert_eq!(site.store.kept.told().len(), 1, "{entry}");
        site.becomes(Online);
        let expected = [
            ("online", "offline", 30, 1),
            ("offline", "online", 2 * 660 + 30, 1),
        ];
        assert_eq!(site.says_all(), says(&expected), "{entry}");
    }
}

#[test]
fn while_the_table_cannot_be_read_no_row_goes_nothing_is_told_and_one_line_says_so() {
    let log = Log::new();
    let [.., by_its_state] = spoiled();
    let mut site = starts_after(&by_its_state);
    site.says(1, Offline);
    let there = site.store.kept.rows();
    let errors = [
        StoreError::Busy,
        StoreError::OtherShape("node_told_health"),
        StoreError::NoGeneration(Box::new(StoreError::Full)),
    ];
    for looks in 1..=300 {
        site.store.cannot_read = Some(errors[looks % 3].clone());
        site.clock.advance(SECOND);
        site.look().unwrap();
        assert_eq!((site.store.readings, site.store.tries), (looks, 0));
    }
    assert_eq!(site.store.kept.rows(), there);
    assert_eq!(site.store.kept.told().len(), 1);
    assert_eq!(log.with(CLOSED).len(), 1);

    // It can be read once, and then it cannot for another while.
    site.store.cannot_read = None;
    site.store.next = Answer::NotStored;
    site.clock.advance(SECOND);
    site.look().unwrap_err();
    for _ in 0..3 {
        site.store.cannot_read = Some(StoreError::Busy);
        site.look().unwrap();
    }
    assert_eq!(log.with(CLOSED).len(), 2);
    site.store.cannot_read = None;
    site.store.next = Answer::Stored;
    site.run(2 * MINUTE, SECOND);
    assert_eq!(site.store.kept.told().len(), 3);
    assert_eq!(log.with(CLOSED).len(), 2);
}

/// The same with the real store, which finds that out when it is asked.
#[test]
fn a_table_that_somebody_alters_after_the_start_is_left_as_it_is() {
    let log = Log::new();
    let mut site = Site::new(1);
    site.becomes(Offline);
    site.starts_again();
    let alters = "ALTER TABLE node_told_health RENAME COLUMN state TO words";
    site.store.kept.by_hand(alters);
    site.says(0, Online);
    site.run(11 * MINUTE, 30 * SECOND);
    assert_eq!(site.store.kept.told().len(), 1);
    let other = Connection::open(site.store.kept.folder.store()).unwrap();
    let sql = "SELECT words FROM node_told_health";
    let words: String = other.query_row(sql, [], |row| row.get(0)).unwrap();
    assert_eq!(words, "offline");
    assert_eq!(log.with(CLOSED).len(), 1);
}
