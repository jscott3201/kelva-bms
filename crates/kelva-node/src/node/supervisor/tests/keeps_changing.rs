//! What the journal has of a part that hangs and goes on again and again.

use std::ops::Range;

use super::*;
use crate::node::entries::tests::{ByHand, entries, last, without_room, without_room_so_far};

/// The driver and the API, and a journal that goes by the clock of the looks. The test stores the entries itself.
pub struct Kept {
    pub watched: Watched,
    pub driver: Heartbeat,
    pub api: Heartbeat,
    pub by_hand: ByHand,
    pub store: Store,
    pub folder: Folder,
    pub log: Log,
    second: u32,
}

impl Kept {
    pub fn new() -> Self {
        let log = Log::new();
        let mut watched = Watched::new();
        let folder = Folder::new();
        let store = Store::open(&folder.store()).unwrap();
        let journal = Journal::start(
            &store,
            watched.clock.clock(),
            untrusted(),
            boot("first"),
            None,
        );
        let (entries, by_hand) = ByHand::start(journal.unwrap().1, watched.clock.clock());
        watched.children.entries = Some(entries);
        let driver = watched.watch(Part::Driver, specs::DRIVER);
        // As soon as the driver, so that a test can let them stall together.
        let api = ChildSpec {
            stall_limit: specs::DRIVER.stall_limit,
            ..specs::API
        };
        let api = watched.watch(Part::Api, api);
        watched.look_after(Duration::ZERO);
        Self {
            watched,
            driver,
            api,
            by_hand,
            store,
            folder,
            log,
            second: 0,
        }
    }

    /// Looks once a second until `until`. The driver marks before the looks of `marks`, and the API before each but those
    /// of `api_hangs`.
    pub fn run(&mut self, until: u32, marks: impl Fn(u32) -> bool, api_hangs: Range<u32>) {
        while self.second < until {
            self.second += 1;
            if marks(self.second) {
                self.driver.mark();
            }
            if !api_hangs.contains(&self.second) {
                self.api.mark();
            }
            self.watched.look_after(SECOND);
            while self.by_hand.store_next().is_some() {}
        }
    }

    /// Ends the journal, and gives the lines of the log on what it does not have.
    pub fn close(&mut self) -> Vec<String> {
        self.by_hand.end();
        let entries = self.watched.children.entries.take().unwrap();
        assert_eq!(entries.stop(last()), Ok(()));
        self.watched.children.tell_of_the_untold();
        self.log.with("have no entry")
    }

    /// Closes the journal, which is to have these entries of parts and to miss none. Each of them begins with its second,
    /// and ends with the number of changes that were held back.
    fn has(mut self, expected: &[&str]) -> Log {
        while self.by_hand.store_next().is_some() {}
        self.close();
        assert_eq!(self.log.with("misses"), Vec::<String>::new());
        let now = self.watched.clock.clock().now().monotonic().since_origin();
        assert_eq!(told(&self.folder, now - self.second * SECOND), expected);
        self.log
    }
}

/// Each entry of a part, as the second since `began`, the change, and how many changes were held back.
pub fn told(folder: &Folder, began: Duration) -> Vec<String> {
    let changes = entries(folder).into_iter();
    let changes = changes.filter(|(kind, ..)| kind == "node.part.changed");
    let bodies = changes.map(|(.., body)| body);
    let store = rusqlite::Connection::open(folder.store()).unwrap();
    let times = "SELECT boot_ns / 1000000000 FROM base_journal WHERE kind = 'node.part.changed' ORDER BY sequence";
    let mut times = store.prepare(times).unwrap();
    let times = times.query_map([], |row| row.get::<_, u32>(0)).unwrap();
    let told = times.zip(bodies).map(|(time, body)| {
        let words = ["part", "before", "after", "cause"]
            .map(|field| body[field].as_str().unwrap().to_owned());
        format!(
            "{} {} {}",
            u64::from(time.unwrap()) - began.as_secs(),
            words.join(" "),
            body["held_back"]
        )
    });
    told.collect()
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

/// The API falls silent with its runtime, and nobody says that it does. The driver is a core part. What was held back of the
/// API has its entry all the same.
#[test]
fn while_the_runtime_of_the_services_does_nothing_the_api_is_not_judged_and_what_was_held_back_is_told()
 {
    let mut kept = Kept::new();
    kept.run(12, |_| true, 2..12);
    kept.watched.children.answers.services = Some(Answer::Nothing);
    kept.run(100, |_| false, 13..101);
    let expected = [
        "11 api running stalled silent 0",
        "22 driver running stalled silent 0",
        "71 api stalled running moved_again 1",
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
    assert_eq!(log.with("have no entry"), Vec::<String>::new());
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
    let told = "INFO the last changes of a part have no entry in the journal part=driver count=3";
    assert_eq!(log.with("have no entry"), [told]);
}

/// The store is asked no more often, and the log has one line for all of them.
#[test]
fn an_entry_that_is_refused_begins_the_minute_all_the_same() {
    let mut kept = Kept::new();
    kept.watched.children.entries = Some(without_room(&kept.folder));
    let is_marked = |second| second % 12 == 0;
    for (until, expected) in [(10, 1), (69, 1), (70, 2), (129, 2), (130, 3)] {
        kept.run(until, is_marked, 0..0);
        let entries = kept.watched.children.entries.as_ref().unwrap();
        assert_eq!(without_room_so_far(entries), expected, "{until}");
        assert_eq!(kept.log.with("too many changes wait").len(), 1);
    }
}

const A_FAILURE: Change = Change {
    part: Part::Api,
    before: ChildState::Running,
    after: ChildState::BackingOff,
    cause: Cause::EndedUnasked,
};

/// This is of the type alone, and so are the next two. The seconds are those of the failures, and the last one is that of the
/// question.
#[test]
fn a_part_keeps_failing_from_its_fourth_failure_in_an_hour_until_it_had_none_for_an_hour() {
    let at = |second| MonotonicTime::from_origin(second * SECOND);
    let keeps_failing = |failures: &[u32], now| {
        let mut pace = Pace::<Change>::default();
        failures
            .iter()
            .for_each(|second| pace.fails_again(at(*second)));
        pace.keeps_failing(at(now))
    };
    let rows: [(&[u32], u32, bool); 9] = [
        (&[], 0, false),
        (&[1, 2, 3], 3, false),
        (&[1, 2, 3, 4], 4, true),
        (&[1, 1200, 2400, 3600], 3600, true),
        (&[1, 1200, 2400, 3601], 3601, false),
        (&[1, 2, 3, 4], 3603, true),
        (&[1, 2, 3, 4], 3604, false),
        // It goes on with one failure an hour, and with a pause of an hour everything begins again.
        (&[1, 2, 3, 4, 3603, 7202], 7202, true),
        (&[1, 2, 3, 4, 3604, 3605, 3606], 3606, false),
    ];
    for (failures, now, expected) in rows {
        assert_eq!(keeps_failing(failures, now), expected, "{failures:?} {now}");
    }
}

/// The seconds are those of the failures that nothing parks the part for, and of one that counts toward its limit.
#[test]
fn a_failure_that_counts_waits_for_nothing_in_the_hour_after_one_that_does_not() {
    let at = |second| MonotonicTime::from_origin(second * SECOND);
    let rows: [(&[u32], u32, bool); 6] = [
        (&[], 5, false),
        (&[1], 1, true),
        (&[1], 3600, true),
        (&[1], 3601, false),
        (&[1, 3000], 6599, true),
        (&[1, 3000], 6600, false),
    ];
    for (failures, counts, expected) in rows {
        let mut pace = Pace::<Change>::default();
        failures
            .iter()
            .for_each(|second| pace.fails_again(at(*second)));
        assert!(!pace.hurries(false, at(counts)), "{failures:?} {counts}");
        let hurries = pace.hurries(true, at(counts));
        assert_eq!(hurries, expected, "{failures:?} {counts}");
        // One that has to wait does so until the first of the others, and none waits after the entry of that.
        pace.fails_again(at(counts + 1));
        assert!(pace.hurries(false, at(counts + 1)));
        pace.at_once(A_FAILURE, at(counts + 1)).confirm();
        assert!(!pace.hurries(false, at(counts + 2)));
    }
}

/// The one that it takes the place of was never stored, so there is still one an hour.
#[test]
fn a_part_that_keeps_failing_has_the_next_entry_a_minute_after_one_that_was_refused() {
    let at = |second| MonotonicTime::from_origin(second * SECOND);
    let change = A_FAILURE;
    let mut pace = Pace::default();
    (0..4).for_each(|second| pace.fails_again(at(second)));
    pace.look(Some(change), at(3)).unwrap().confirm();
    pace.fails_again(at(3000));
    assert!(pace.look(Some(change), at(3602)).is_none());
    drop(pace.look(Some(change), at(3603)).unwrap());
    assert!(pace.look(Some(change), at(3662)).is_none());
    let entry = pace.look(Some(change), at(3663)).unwrap();
    assert_eq!((entry.untold().count, entry.untold().refused), (4, 1));
    entry.confirm();
    pace.fails_again(at(3663));
    assert!(pace.look(Some(change), at(7262)).is_none());
    assert!(pace.look(Some(change), at(7263)).is_some());
}

/// This is of the type alone, with a part that ends and hangs in turn.
#[test]
fn the_minute_begins_with_an_entry_at_once_too_and_none_follows_while_one_is_on_its_way() {
    let clock = SimulatedClock::starting_at(std::time::UNIX_EPOCH);
    let now = || clock.clock().now().monotonic();
    let change = Change {
        part: Part::Driver,
        before: ChildState::Running,
        after: ChildState::Stalled,
        cause: Cause::Silent,
    };
    let mut pace = Pace::default();
    pace.at_once(change, now()).confirm();
    clock.advance(59 * SECOND);
    assert!(pace.look(Some(change), now()).is_none());
    clock.advance(SECOND);
    let entry = pace.look(None, now()).unwrap();
    assert_eq!(entry.untold().held_back(), 1);

    // The store takes ten minutes for that one, and then it was refused.
    for _ in 0..10 {
        clock.advance(60 * SECOND);
        assert!(pace.look(Some(change), now()).is_none());
    }
    drop(entry);
    let untold = pace.look(None, now()).unwrap().untold();
    assert_eq!((untold.held_back(), untold.refused), (11, 1));
}
