//! What the journal has of a part that hangs and goes on again and again.

use std::ops::Range;

use super::*;
use crate::node::entries::tests::{entries, last, until_stored, without_room};

/// The driver and the API, and a journal that goes by the clock of the looks.
struct Kept {
    watched: Watched,
    driver: Heartbeat,
    api: Heartbeat,
    folder: Folder,
    log: Log,
    second: u32,
}

impl Kept {
    fn new() -> Self {
        let log = Log::new();
        let mut watched = Watched::new();
        let folder = Folder::new();
        let store = Store::open(&folder.store()).unwrap();
        let journal = Journal::start(&store, watched.clock.clock(), boot("first"));
        let mut entries = Entries::start(watched.clock.clock()).unwrap();
        entries.keep(journal.unwrap().1);
        watched.children.entries = Some(entries);
        let driver = watched.watch(Part::Driver, specs::DRIVER);
        let api = watched.watch(Part::Api, specs::API);
        watched.look_after(Duration::ZERO);
        Self {
            watched,
            driver,
            api,
            folder,
            log,
            second: 0,
        }
    }

    /// Looks once a second until `until`. The driver marks before the looks of `marks`, and the API before each but those
    /// of `api_hangs`.
    fn run(&mut self, until: u32, marks: impl Fn(u32) -> bool, api_hangs: Range<u32>) {
        while self.second < until {
            self.second += 1;
            if marks(self.second) {
                self.driver.mark();
            }
            if !api_hangs.contains(&self.second) {
                self.api.mark();
            }
            self.watched.look_after(SECOND);
        }
    }

    /// Closes the journal, which is to have these entries of parts and to miss none. Each of them begins with its second,
    /// and ends with the number of changes that were held back.
    fn has(mut self, expected: &[&str]) -> Log {
        until_stored(&self.folder, expected.len());
        let taken = self.watched.children.take_entries().unwrap();
        assert_eq!(taken.stop(last()), Ok(()));
        assert_eq!(self.log.with("misses"), Vec::<String>::new());
        let bodies = entries(&self.folder).into_iter().map(|(.., body)| body);
        let store = rusqlite::Connection::open(self.folder.store()).unwrap();
        let times = "SELECT boot_ns / 1000000000 FROM base_journal WHERE kind = 'node.part.changed' ORDER BY sequence";
        let mut times = store.prepare(times).unwrap();
        let times = times.query_map([], |row| row.get::<_, u32>(0)).unwrap();
        let now = self.watched.clock.clock().now().monotonic().since_origin();
        let began = u32::try_from(now.as_secs()).unwrap() - self.second;
        let told = times.zip(bodies).map(|(time, body)| {
            let words = ["part", "before", "after", "cause"]
                .map(|field| body[field].as_str().unwrap().to_owned());
            format!(
                "{} {} {}",
                time.unwrap() - began,
                words.join(" "),
                body["held_back"]
            )
        });
        let told: Vec<_> = told.collect();
        assert_eq!(told, expected);
        self.log
    }
}

/// It falls silent and marks once each 12 seconds, so it is stalled in second 10, runs again in second 12, and so on.
#[test]
fn a_part_that_changes_every_few_seconds_has_one_entry_a_minute_with_the_count_and_the_state_that_holds()
 {
    let mut kept = Kept::new();
    kept.run(600, |second| second % 12 == 0, 0..0);
    // It is well from here on, but for once.
    kept.run(800, |second| !(700..715).contains(&second), 0..0);

    let mut expected = vec!["10 driver running stalled silent 0".to_owned()];
    let each_minute =
        (1..=9).map(|minute| format!("{} driver stalled stalled silent 9", 10 + 60 * minute));
    expected.extend(each_minute);
    expected.extend([
        "610 driver stalled running moved_again 9".to_owned(),
        // The count begins again with each entry, and so does the minute.
        "709 driver running stalled silent 0".to_owned(),
        "769 driver stalled running moved_again 1".to_owned(),
    ]);
    let expected: Vec<_> = expected.iter().map(String::as_str).collect();
    let log = kept.has(&expected);
    // The log has every change.
    assert_eq!(log.with("part=driver before=").len(), 1 + 2 * 50 + 2);
}

#[test]
fn a_change_back_to_the_state_of_the_newest_entry_has_an_entry_for_the_count() {
    let mut kept = Kept::new();
    kept.run(200, |second| second == 12, 0..0);
    kept.run(210, |second| second == 205, 0..0);
    let expected = [
        "10 driver running stalled silent 0",
        "70 driver stalled stalled silent 2",
        "205 driver stalled running moved_again 0",
    ];
    let _ = kept.has(&expected);
}

/// The entry tells of the change that was held back, so that one has an entry after all.
#[test]
fn a_single_change_that_was_held_back_has_the_entry_when_the_minute_is_over_and_counts() {
    let mut kept = Kept::new();
    kept.run(200, |second| second >= 12, 0..0);
    let expected = [
        "10 driver running stalled silent 0",
        "70 driver stalled running moved_again 1",
    ];
    let _ = kept.has(&expected);
}

/// The first look after that has the entry.
#[test]
fn the_minute_is_over_when_the_machine_slept_through_it() {
    let mut kept = Kept::new();
    kept.run(12, |second| second == 12, 0..0);
    kept.driver.mark();
    kept.api.mark();
    kept.watched.look_after(3600 * SECOND);
    kept.second += 3600;
    let expected = [
        "10 driver running stalled silent 0",
        "3612 driver stalled running moved_again 1",
    ];
    let _ = kept.has(&expected);
}

#[test]
fn two_parts_that_keep_changing_have_a_minute_each() {
    let mut kept = Kept::new();
    kept.run(80, |second| second % 12 == 0, 20..32);
    let expected = [
        "10 driver running stalled silent 0",
        "29 api running stalled silent 0",
        "70 driver stalled stalled silent 9",
    ];
    let _ = kept.has(&expected);
}

/// The driver ends while it is stalled, with changes that were held back. The API was found only at its stop, and it was
/// stalled as well.
#[test]
fn a_part_that_ends_without_being_asked_has_its_entry_at_once_with_the_state_from_before_and_the_count()
 {
    let mut kept = Kept::new();
    kept.run(35, |second| second % 12 == 0, 20..40);
    let children = &mut kept.watched.children;
    let now = kept.watched.clock.clock().now().monotonic();
    assert_eq!(children.ended(Part::Driver, now), Some(ChildState::Stalled));
    children.go(Part::Api, ChildState::Stopping, Cause::NodeStops);
    assert_eq!(children.ended(Part::Api, now), Some(ChildState::Stalled));
    let stops = kept.log.with("cause=\"node_stops\"");
    assert_eq!(stops.len(), 1);
    assert!(stops[0].contains("part=API before=stalled after=stopping"));
    let expected = [
        "10 driver running stalled silent 0",
        "29 api running stalled silent 0",
        "35 driver stalled stopping ended_unasked 4",
        "35 api stalled stopping ended_unasked 0",
    ];
    let log = kept.has(&expected);
    assert_eq!(log.with("held_back="), Vec::<String>::new());
}

/// The minute is over while the part stops, which can take three minutes.
#[test]
fn what_is_held_back_when_the_node_stops_is_in_the_log_only() {
    let mut kept = Kept::new();
    kept.run(30, |second| second % 12 == 0, 0..0);
    let children = &mut kept.watched.children;
    children.go(Part::Driver, ChildState::Stopping, Cause::NodeStops);
    kept.run(200, |_| false, 0..0);
    let log = kept.has(&["10 driver running stalled silent 0"]);
    let told =
        "INFO the last changes of a part have no entry in the journal part=driver held_back=3";
    assert_eq!(log.with("held_back="), [told]);
}

/// It is not asked more often either, so the log has one line of it a minute.
#[test]
fn an_entry_that_is_refused_begins_the_minute_all_the_same() {
    let mut kept = Kept::new();
    kept.watched.children.entries = Some(without_room(&kept.folder));
    let is_marked = |second| second % 12 == 0;
    for (until, expected) in [(10, 1), (69, 1), (70, 2), (129, 2), (130, 3)] {
        kept.run(until, is_marked, 0..0);
        let refused = kept.log.with("too many changes wait");
        assert_eq!(refused.len(), expected, "{until}");
    }
}

/// This is of the type alone. In a node that runs nothing follows an entry that was written at once: the part has ended,
/// none is started again in place, and the node stops.
#[test]
fn the_minute_begins_with_an_entry_that_was_written_at_once_too() {
    let clock = SimulatedClock::starting_at(std::time::UNIX_EPOCH);
    let now = || clock.clock().now().monotonic();
    let change = Change {
        part: Part::Driver,
        before: ChildState::Running,
        after: ChildState::Stalled,
        cause: Cause::Silent,
    };
    let mut pace = Pace::default();
    assert_eq!(pace.at_once(change, now()), 0);
    clock.advance(59 * SECOND);
    assert_eq!(pace.look(Some(change), now()), None);
    clock.advance(SECOND);
    let (_, held_back) = pace.look(None, now()).unwrap();
    assert_eq!(held_back, 1);
}
