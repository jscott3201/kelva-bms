//! What the journal has of the changes that a store takes, refuses or has no time for.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod dying;
pub mod last_entries;

use std::fs;
use std::mem::replace;
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use kelva_base::clock::{Clock, SimulatedClock};
use kelva_base::store::{Store, StoreError, Writer};
use kelva_base::supervision::ChildState;
use kelva_runtime::scan::Stage;
use serde_json::{Value as Json, json};

use super::*;
use crate::node::tests::building::{Folder, Log, boot, on_each_line, untrusted};
use crate::node::{journal, supervisor};

/// Every part, so that the changes of a test can be told apart.
const PARTS: [Part; 9] = [
    Part::Store,
    Part::Driver,
    Part::Commands,
    Part::Collection,
    Part::Recorder,
    Part::Scan,
    Part::Loader,
    Part::StateWriter,
    Part::Api,
];

fn journal(folder: &Folder) -> Journal {
    let store = Store::open(&folder.store()).unwrap();
    let started = Journal::start(&store, Clock::system(), untrusted(), boot("first"), None);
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

/// The entry of a part that nobody asks for again when it is refused.
fn message(part: Part) -> Telling {
    Telling::Part(Message::of(Untold::of(stalled(part)), Vec::new()).0)
}

/// A scan thread has lost one frame.
const OVERRAN: Overran = Overran {
    run: Stage::Ended,
    runs: 1,
    frames: 1,
    longest_delay: Duration::ZERO,
    began: MonotonicTime::from_origin(Duration::ZERO),
};

/// The same for the overruns of a scan thread.
fn overruns() -> Telling {
    let message = Message::of(Untold::of(OVERRAN), Vec::new()).0;
    Telling::Scan("kelva-scan-0".to_owned(), message)
}

fn waiting(journal: &Journal, part: Part) -> Waiting {
    Waiting {
        stamp: journal.stamps().now(),
        telling: message(part),
        no_room_before: 0,
        failed_before: 0,
    }
}

fn keeper(journal: Journal) -> Keeper {
    Keeper {
        journal,
        missing: Missing::default(),
        failed: Arc::default(),
    }
}

pub fn last() -> Stopped {
    Stopped::of(journal::Cause::Asked, &[], None)
}

/// One whose queue is full. Its thread has no journal yet, so nothing leaves the queue.
pub fn without_room(folder: &Folder) -> Entries {
    let mut all = Entries::start(Clock::system()).unwrap();
    all.stamps = Some(journal(folder).stamps());
    fill(&mut all, 0);
    all
}

/// Fills a queue in which so many entries wait.
pub fn fill(all: &mut Entries, waiting: usize) {
    for _ in waiting..ROOM {
        all.put(message(Part::Scan));
    }
}

/// The thread that stores, for a test that does its work itself: when it wants to, and with the log of its own thread.
pub struct ByHand {
    /// `None` after the [end](Self::end).
    keeper: Option<Keeper>,
    waiting: Receiver<Waiting>,
    /// How many entries the queue holds from the next [`run`](Self::run) on.
    room: usize,
    give_back: Sender<Keeper>,
    /// How many changes of parts the entries tell of that were stored by [`store_next`](Self::store_next).
    pub changes_told: u64,
}

impl ByHand {
    pub fn start(journal: Journal, clock: Clock) -> (Entries, Self) {
        let (queue, waiting) = sync_channel(ROOM);
        let (give_back, back) = channel();
        let keeper = keeper(journal);
        let entries = Entries {
            hand_over: channel().0,
            stamps: Some(keeper.journal.stamps()),
            queue,
            no_room: Missing::default(),
            failed: Arc::clone(&keeper.failed),
            without_keeper: Vec::new(),
            stop: Arc::new(Stop {
                clock,
                called: OnceLock::new(),
            }),
            thread: Thread::spawn("by hand", || ()).unwrap(),
            keeper: back,
        };
        let by_hand = Self {
            keeper: Some(keeper),
            waiting,
            room: ROOM,
            give_back,
            changes_told: 0,
        };
        (entries, by_hand)
    }

    /// Tries to store the next entry. Gives the part, or [`Part::Scan`] for the overruns of a scan thread and
    /// [`Part::Store`] for what becomes of the clock, when the entry was made, in microseconds, and whether it is stored. `None` when none waits.
    pub fn store_next(&mut self) -> Option<(Part, i64, bool)> {
        let next = self.waiting.try_recv().ok()?;
        let (part, changes) = match &next.telling {
            Telling::Part(message) => (message.untold().news.part, message.untold().count),
            Telling::Scan(..) => (Part::Scan, 0),
            Telling::Steps(_) | Telling::Trust(_) => (Part::Store, 0),
        };
        let at = next.stamp.at_utc_us();
        let is_stored = self.keeper.as_mut()?.store(next);
        self.changes_told += if is_stored { changes } else { 0 };
        Some((part, at, is_stored))
    }

    /// Does with all that waits now what the thread does, and comes back. What is put in after that waits for the next call.
    fn run(&mut self, entries: &mut Entries) {
        let (queue, waiting) = sync_channel(self.room);
        drop(replace(&mut entries.queue, queue));
        let waited = replace(&mut self.waiting, waiting);
        self.keeper.as_mut().unwrap().run(&waited, &entries.stop);
    }

    /// Ends as the thread does when it panics. What waits is gone with it.
    pub fn die(&mut self) {
        self.waiting = sync_channel(0).1;
    }

    /// The writer of the journal, to do something to its connection.
    pub fn writer(&mut self) -> &mut Writer {
        &mut self.keeper.as_mut().unwrap().journal.writer
    }

    /// Leaves the store room for this many pages more. With none it is filled until no entry fits.
    pub fn leave_room(&mut self, pages: i64) {
        let keeper = self.keeper.as_mut().unwrap();
        let limited = keeper.journal.writer.change(|change| {
            let now: i64 = change.pragma_query_value(None, "page_count", |row| row.get(0))?;
            change.pragma_update_and_check(None, "max_page_count", now + pages, |_| Ok(()))?;
            Ok::<_, StoreError>(())
        });
        limited.unwrap();
        while pages == 0 && keeper.store(waiting(&keeper.journal, Part::Store)) {}
    }

    /// Gives the journal back, as the thread does at the stop.
    pub fn end(&mut self) {
        let keeper = self.keeper.take().unwrap();
        assert!(self.give_back.send(keeper).is_ok(), "nobody wants it");
    }
}

/// How many entries found no room since the last one of their source that did.
pub fn without_room_so_far(entries: &Entries) -> u64 {
    entries.no_room.sum()
}

/// How many tries have failed.
pub fn failed_so_far(entries: &Entries) -> u64 {
    entries.failed.load(Ordering::Acquire)
}

/// The same for whoever asks when the entries are somewhere else.
pub fn failures(entries: &Entries) -> impl Fn() -> u64 + Send + use<> {
    let failed = Arc::clone(&entries.failed);
    move || failed.load(Ordering::Acquire)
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
    let mut keeper = keeper(journal);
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

/// What is missing is said of the parts alone.
#[test]
fn overruns_that_the_store_refused_are_none_of_what_the_next_part_misses() {
    let folder = Folder::new();
    let mut keeper = keeper(journal(&folder));
    let (here, away) = (folder.store(), folder.store().with_file_name("away"));
    let refused = Waiting {
        telling: overruns(),
        ..waiting(&keeper.journal, Part::Scan)
    };
    fs::rename(&here, &away).unwrap();
    assert!(!keeper.store(refused));
    fs::rename(&away, &here).unwrap();
    assert!(keeper.store(waiting(&keeper.journal, Part::Api)));
    assert_eq!(told(&folder), [("api".to_owned(), 0)]);
}

/// The store is back as soon as the log says that it refused the first change. Only a stop ends with a try that fails.
#[test]
fn the_changes_after_a_refused_one_are_stored_while_nobody_stops_the_node() {
    let folder = Folder::new();
    let journal = journal(&folder);
    let [first, second, third, ..] = PARTS;
    let (queue, waits) = sync_channel(3);
    for part in [first, second, third] {
        queue.send(waiting(&journal, part)).unwrap();
    }
    drop(queue);
    let (here, away) = (folder.store(), folder.store().with_file_name("away"));
    fs::rename(&here, &away).unwrap();
    let log = on_each_line(move |line| {
        if line.contains("the journal misses a change of a part") {
            fs::rename(&away, &here).unwrap();
        }
    });
    let mut keeper = keeper(journal);
    // On this thread, because the log of another one does not get here.
    let stop = Stop {
        clock: Clock::system(),
        called: OnceLock::new(),
    };
    keeper.run(&waits, &stop);
    drop(log);
    let expected = [(second, 1), (third, 0)];
    let expected = expected.map(|(part, missing)| (part.code().to_owned(), missing));
    assert_eq!(told(&folder), expected);
}

/// The queue is full, and three changes found no room. Nothing leaves it before the thread has the journal.
fn three_too_many(journal: &Journal, clock: Clock) -> Entries {
    let mut all = Entries::start(clock).unwrap();
    all.stamps = Some(journal.stamps());
    for _ in 0..ROOM + 3 {
        all.put(message(Part::Driver));
    }
    all
}

#[test]
fn a_change_without_room_is_counted_in_the_next_entry() {
    let folder = Folder::new();
    let journal = journal(&folder);
    let mut all = three_too_many(&journal, Clock::system());
    all.keep(journal);
    until_stored(&folder, ROOM);
    for (count, part) in (1..).zip([Part::Api, Part::Scan]) {
        all.put(message(part));
        until_stored(&folder, ROOM + count);
    }
    assert_eq!(all.stop(last()), Ok(()));
    let mut told = told(&folder);
    assert_eq!(told.pop(), Some(("scan_thread".to_owned(), 0)));
    assert_eq!(told.pop(), Some(("api".to_owned(), 3)));
    assert!(told.iter().all(|(_, missing)| *missing == 0));
}

/// Nothing was tried for it. What waits then has waited for no failed try, and neither has the next one.
#[test]
fn an_entry_that_finds_no_room_makes_no_other_one_late() {
    let folder = Folder::new();
    let (mut all, mut by_hand) = ByHand::start(journal(&folder), Clock::system());
    fill(&mut all, 0);
    all.put(message(Part::Api));
    assert_eq!(without_room_so_far(&all), 1);
    while by_hand.store_next().is_some() {}
    all.put(message(Part::Api));
    while by_hand.store_next().is_some() {}
    let entries = entries(&folder).into_iter();
    let is_late: Vec<_> = entries.map(|(_, is_late, _)| is_late).collect();
    assert_eq!(is_late, [false; ROOM + 1]);
}

/// The two causes are told apart, because only one of them passes.
#[test]
fn the_log_says_whether_there_was_no_room_for_a_change_or_nobody_to_store_it() {
    let log = Log::new();
    let folder = Folder::new();
    let mut all = Entries::start(Clock::system()).unwrap();
    all.stamps = Some(journal(&folder).stamps());
    for _ in 0..=ROOM {
        all.put(message(Part::Driver));
    }
    // The thread gets no journal any more, and ends.
    all.hand_over = channel().0;
    let began = Instant::now();
    while !all.thread.has_ended() {
        assert!(began.elapsed() < Duration::from_secs(30));
        thread::sleep(Duration::from_millis(1));
    }
    all.put(message(Part::Api));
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
        all.put(message(part));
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
    let journal = journal(&folder);
    all.keep(journal);
    all.stop.call();
    let [first, second, third, fourth, ..] = PARTS;
    all.put(message(first));
    until_stored(&folder, 1);
    clock.advance(LAST_TRY);
    all.put(message(second));
    until_stored(&folder, 2);
    clock.advance(Duration::from_nanos(1));
    all.put(message(third));
    all.put(overruns());
    all.put(message(fourth));
    assert_eq!(all.stop(last()), Ok(()));
    let expected = [first, second].map(|part| (part.code().to_owned(), 0));
    assert_eq!(told(&folder), expected);
    let kinds = entries(&folder).into_iter().map(|(kind, ..)| kind);
    let kinds: Vec<_> = kinds.skip(expected.len()).collect();
    assert_eq!(kinds, ["node.process.stopped"]);
    let missing = "ERROR the journal misses the last entries missing=3";
    assert_eq!(log.with("misses the last entries"), [missing]);
}

/// What found no room is counted where the changes are put in when no other comes, and with the next one when it does.
#[test]
fn what_found_no_room_before_the_stop_is_among_the_missing() {
    for (is_stored, missing) in [(false, ROOM + 3), (true, 3 + 1)] {
        let folder = Folder::new();
        let log = Log::new();
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let journal = journal(&folder);
        let mut all = three_too_many(&journal, clock.clock());
        let too_late = |all: &Entries| {
            all.stop.call();
            clock.advance(2 * LAST_TRY);
        };
        if is_stored {
            all.keep(journal);
            until_stored(&folder, ROOM);
            too_late(&all);
            all.put(message(Part::Api));
        } else {
            too_late(&all);
            all.keep(journal);
        }
        assert_eq!(all.stop(last()), Ok(()));
        let expected = format!("ERROR the journal misses the last entries missing={missing}");
        assert_eq!(log.with("misses the last entries"), [expected]);
    }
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
        journal.write(stamp, true, PartChanged::of(change, u64::MAX, u64::MAX)),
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
