//! What the journal has of the changes that a store takes, refuses or has no time for.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use std::fs;
use std::time::{Duration, Instant, UNIX_EPOCH};

use kelva_base::clock::{Clock, SimulatedClock};
use kelva_base::store::Store;
use kelva_base::supervision::ChildState;
use serde_json::{Value as Json, json};

use super::*;
use crate::node::tests::building::{Folder, Log, boot, on_each_line};
use crate::node::{Part, journal, supervisor};

/// Every part, so that the changes of a test can be told apart.
const PARTS: [Part; 7] = [
    Part::Store,
    Part::Driver,
    Part::Commands,
    Part::Collection,
    Part::Recorder,
    Part::Scan,
    Part::Api,
];

fn journal(folder: &Folder) -> Journal {
    let store = Store::open(&folder.store()).unwrap();
    let started = Journal::start(&store, Clock::system(), boot("first"));
    started.unwrap().1
}

fn stalled(part: Part) -> Change {
    Change {
        part,
        before: ChildState::Running,
        after: ChildState::Stalled,
        cause: supervisor::Cause::Silent,
    }
}

fn waiting(journal: &Journal, part: Part) -> Waiting {
    Waiting {
        stamp: journal.stamps().now(),
        change: stalled(part),
        held_back: 0,
        no_room_before: 0,
    }
}

pub fn last() -> Stopped {
    Stopped::of(journal::Cause::Asked, &[], None)
}

/// One whose queue is full. Its thread has no journal yet, so nothing leaves the queue.
pub fn without_room(folder: &Folder) -> Entries {
    let mut all = Entries::start(Clock::system()).unwrap();
    all.stamps = Some(journal(folder).stamps());
    for _ in 0..ROOM {
        all.put(stalled(Part::Scan), 0);
    }
    all
}

/// The kind, whether it is late, and the body of each entry after that of the start.
pub fn entries(folder: &Folder) -> Vec<(String, bool, Json)> {
    let store = rusqlite::Connection::open(folder.store()).unwrap();
    let rows =
        "SELECT kind, recorded_late, body FROM base_journal WHERE sequence > 1 ORDER BY sequence";
    let mut rows = store.prepare(rows).unwrap();
    let rows = rows.query_map([], |row| {
        let body: String = row.get(2)?;
        Ok((
            row.get(0)?,
            row.get(1)?,
            serde_json::from_str(&body).unwrap(),
        ))
    });
    rows.unwrap().map(Result::unwrap).collect()
}

/// The part of each entry of a change, and how many before it are missing.
fn told(folder: &Folder) -> Vec<(String, u64)> {
    let changes = entries(folder).into_iter();
    let changes = changes.filter(|(kind, ..)| kind == "node.part.changed");
    let told = |body: Json| {
        let missing = body["not_stored_before"].as_u64().unwrap();
        (body["part"].as_str().unwrap().to_owned(), missing)
    };
    changes.map(|(.., body)| told(body)).collect()
}

/// Waits until the journal has so many changes.
pub fn until_stored(folder: &Folder, count: usize) {
    let began = Instant::now();
    while told(folder).len() < count {
        assert!(began.elapsed() < Duration::from_secs(30), "not stored");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The store is back as soon as the log says that it refused a change. A second try would find it.
#[test]
fn a_change_that_the_store_refused_is_counted_in_the_next_entry_and_not_tried_again() {
    let folder = Folder::new();
    let journal = journal(&folder);
    let mut keeper = Keeper {
        journal,
        missing: 0,
    };
    let (here, away) = (folder.store(), folder.store().with_file_name("away"));
    let back = (away.clone(), here.clone());
    let log = on_each_line(move |line| {
        if line.contains("the journal misses a change of a part") {
            fs::rename(&back.0, &back.1).unwrap();
        }
    });
    let [first, second, third, fourth, fifth, ..] = PARTS;
    keeper.store(waiting(&keeper.journal, first));
    for part in [second, third] {
        fs::rename(&here, &away).unwrap();
        keeper.store(waiting(&keeper.journal, part));
    }
    drop(log);
    keeper.store(waiting(&keeper.journal, fourth));
    keeper.store(waiting(&keeper.journal, fifth));
    let expected = [(first, 0), (fourth, 2), (fifth, 0)];
    let expected = expected.map(|(part, missing)| (part.code().to_owned(), missing));
    assert_eq!(told(&folder), expected);
}

/// The thread has no journal yet, so nothing leaves the queue until it is full.
#[test]
fn a_change_without_room_is_counted_in_the_next_entry() {
    let folder = Folder::new();
    let journal = journal(&folder);
    let mut all = Entries::start(Clock::system()).unwrap();
    all.stamps = Some(journal.stamps());
    for _ in 0..ROOM + 3 {
        all.put(stalled(Part::Driver), 0);
    }
    all.keep(journal);
    until_stored(&folder, ROOM);
    for (count, part) in (1..).zip([Part::Api, Part::Scan]) {
        all.put(stalled(part), 0);
        until_stored(&folder, ROOM + count);
    }
    assert_eq!(all.stop(last()), Ok(()));
    let mut told = told(&folder);
    assert_eq!(told.pop(), Some(("scan_thread".to_owned(), 0)));
    assert_eq!(told.pop(), Some(("api".to_owned(), 3)));
    assert!(told.iter().all(|(_, missing)| *missing == 0));
}

/// The two causes are told apart, because only one of them passes.
#[test]
fn the_log_says_whether_there_was_no_room_for_a_change_or_nobody_to_store_it() {
    let log = Log::new();
    let folder = Folder::new();
    let mut all = Entries::start(Clock::system()).unwrap();
    all.stamps = Some(journal(&folder).stamps());
    for _ in 0..=ROOM {
        all.put(stalled(Part::Driver), 0);
    }
    // The thread gets no journal any more, and ends.
    all.hand_over = channel().0;
    let began = Instant::now();
    while !all.keeper.is_finished() {
        assert!(began.elapsed() < Duration::from_secs(30));
        thread::sleep(Duration::from_millis(1));
    }
    all.put(stalled(Part::Api), 0);
    let expected = [
        "ERROR too many changes wait, and the journal misses this one part=driver after=stalled",
        "ERROR nobody stores the changes any more, and the journal misses this one part=API after=stalled",
    ];
    assert_eq!(log.with("misses this one"), expected);
    assert!(all.stop(last()).is_err());
}

/// The clock stands still, so a slow disk does not matter. As when the stop begins before the thread has got to the first
/// of them.
#[test]
fn all_that_waits_at_the_stop_is_stored_when_the_store_takes_it() {
    let folder = Folder::new();
    let log = Log::new();
    let journal = journal(&folder);
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let mut all = Entries::start(clock.clock()).unwrap();
    all.stamps = Some(journal.stamps());
    for part in PARTS {
        all.put(stalled(part), 0);
    }
    all.stop.call();
    all.keep(journal);
    assert_eq!(all.stop(last()), Ok(()));
    let expected = PARTS.map(|part| (part.code().to_owned(), 0));
    assert_eq!(told(&folder), expected);
    assert_eq!(entries(&folder).pop().unwrap().0, "node.process.stopped");
    assert_eq!(log.with("misses"), Vec::<String>::new());
}

/// It counts from the call, and an entry that was stored in between changes nothing.
#[test]
fn no_try_begins_later_than_a_second_after_the_stop_was_called() {
    let folder = Folder::new();
    let log = Log::new();
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let mut all = Entries::start(clock.clock()).unwrap();
    all.keep(journal(&folder));
    all.stop.call();
    let [first, second, third, fourth, ..] = PARTS;
    all.put(stalled(first), 0);
    until_stored(&folder, 1);
    clock.advance(LAST_TRY);
    all.put(stalled(second), 0);
    until_stored(&folder, 2);
    clock.advance(Duration::from_nanos(1));
    all.put(stalled(third), 0);
    all.put(stalled(fourth), 0);
    assert_eq!(all.stop(last()), Ok(()));
    let expected = [first, second].map(|part| (part.code().to_owned(), 0));
    assert_eq!(told(&folder), expected);
    assert_eq!(entries(&folder).pop().unwrap().0, "node.process.stopped");
    let missing = "ERROR the journal misses the last changes of the parts missing=2";
    assert_eq!(log.with("misses the last changes"), [missing]);
}

/// The cap on an entry is checked when it is stored.
#[test]
fn a_change_with_every_field_at_its_longest_is_stored() {
    let folder = Folder::new();
    let mut journal = journal(&folder);
    let state = ChildState::ALL.into_iter();
    let state = state.max_by_key(|state| state.code().len()).unwrap();
    let part = PARTS.into_iter().max_by_key(|part| part.code().len());
    let change = Change {
        part: part.unwrap(),
        before: state,
        after: state,
        cause: supervisor::Cause::EndedUnasked,
    };
    let stamp = journal.stamps().now();
    assert_eq!(
        journal.part_changed(stamp, change, u64::MAX, u64::MAX),
        Ok(())
    );
    let expected = json!({
        "part": "command_authority",
        "before": "stopped_by_a_person",
        "after": "stopped_by_a_person",
        "cause": "ended_unasked",
        "held_back": u64::MAX,
        "not_stored_before": u64::MAX,
    });
    let expected = ("node.part.changed".to_owned(), true, expected);
    assert_eq!(entries(&folder), [expected]);
}
