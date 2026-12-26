//! That the flag comes for three starts within an hour, whatever the time of day does and whatever is damaged.

#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

mod damaged;
mod never_too_late;
mod real_node;

use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kelva_base::clock::trust::{ClockTrust, SimulatedTrust};
use kelva_base::clock::{BootId, Clock, SimulatedClock};
use kelva_base::id::Id;
use kelva_base::journal::{SHAPE, SUBJECT_SHAPE, Stamps, append};
use kelva_base::meter::{Reason, Starts};
use kelva_base::store::Store;

use super::{AN_HOUR, RecentStarts, START};
use crate::node::journal::{Cause, Journal, Stopped, entry};
use crate::node::tests::building::{Folder, Log};

const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(86_400);

/// Another moment than an hour, and as near to it as the journal can tell.
const A_MOMENT: Duration = Duration::from_nanos(1);

/// A box whose node starts, runs and ends. Every node trusts its clock.
struct House {
    store: Store,
    folder: Folder,
    /// How long the test has gone on by true time.
    passed: Duration,
    /// How many times the box was started, and its clock since then.
    boots: u32,
    clock: SimulatedClock,
    running: Option<Journal>,
    /// The entry of each start, and when it was.
    starts: Vec<(u64, Duration)>,
    /// The number of the last one.
    number: u64,
}

/// The time of day of a clock that is right, when the test begins.
fn noon() -> SystemTime {
    UNIX_EPOCH + 20_000 * DAY + 12 * AN_HOUR
}

impl House {
    /// The box is on, its clock is right, and no node has run yet.
    fn new() -> Self {
        let folder = Folder::new();
        Self {
            store: Store::open(&folder.store()).unwrap(),
            folder,
            passed: Duration::ZERO,
            boots: 1,
            clock: SimulatedClock::starting_at(noon()),
            running: None,
            starts: Vec::new(),
            number: 0,
        }
    }

    /// The node starts, whatever has become of the one before.
    fn start(&mut self) {
        let (clock, trust, boot) = self.now();
        let (number, journal) = Journal::start(&self.store, clock, trust, boot, None).unwrap();
        self.starts.push((journal.began(), self.passed));
        (self.number, self.running) = (number, Some(journal));
    }

    fn now(&self) -> (Clock, ClockTrust, BootId) {
        let boot = BootId::new(&format!("boot-{}", self.boots)).unwrap();
        let trust = SimulatedTrust::trusted().trust();
        (self.clock.clock(), trust, boot)
    }

    /// A step of the command line writes an entry while no node runs. It has no start.
    fn step(&self) {
        let (clock, trust, boot) = self.now();
        let stamps = Stamps::new(clock, trust, boot, None).unwrap();
        let by = Id::mint(noon(), [1; 10]).unwrap();
        let entry = entry(stamps.now(), by, anything()).unwrap();
        let mut writer = self.store.writer(&[SHAPE, SUBJECT_SHAPE]).unwrap();
        writer.change(|change| append(change, &entry)).unwrap();
    }

    /// Somebody takes the counted starts away, so the numbers begin again.
    fn numbers_begin_again(&self) {
        self.tamper(
            "DELETE FROM base_start; DELETE FROM sqlite_sequence WHERE name = 'base_start'",
        );
    }

    /// Time passes, whether a node runs or not.
    fn wait(&mut self, time: Duration) {
        self.clock.advance(time);
        self.passed += time;
    }

    /// The node that runs writes an entry of anything.
    fn note(&mut self) {
        let journal = self.running.as_mut().unwrap();
        journal
            .write(journal.stamps().now(), false, anything())
            .unwrap();
    }

    /// The node ends in order.
    fn stop(&mut self) {
        self.running.take().unwrap().stop(anything()).unwrap();
    }

    /// The box has no power for this long. A node that runs loses it too. The clock is right after that.
    fn is_off(&mut self, time: Duration) {
        self.running = None;
        self.passed += time;
        self.boots += 1;
        self.clock = SimulatedClock::starting_at(noon() + self.passed);
    }

    /// What the node that has started last says of the starts, right after that.
    fn look(&self) -> Result<Starts, Reason> {
        self.at_the_last_start().look()
    }

    fn at_the_last_start(&self) -> RecentStarts {
        let (entry, _) = *self.starts.last().unwrap();
        let clock = self.clock.clock();
        let start = (self.number, entry);
        RecentStarts::before(start, self.store.clone(), clock.now().monotonic(), clock)
    }

    /// Does something to the store that no node does.
    fn tamper(&self, does: &str) {
        let other = rusqlite::Connection::open(self.folder.store()).unwrap();
        let rules = "PRAGMA ignore_check_constraints = ON; PRAGMA foreign_keys = OFF";
        other.execute_batch(&format!("{rules}; {does}")).unwrap();
    }

    /// Alters what the entry says, so that it has no longer the hash of it.
    fn damage(&self, entry: u64) {
        let alter = "UPDATE base_journal SET at_utc_us = at_utc_us + 1 WHERE sequence =";
        self.tamper(&format!("{alter} {entry}"));
    }

    /// Takes the entry out of the journal, also out of its indexes.
    fn lose(&self, entry: u64) {
        self.tamper(&format!(
            "DELETE FROM base_journal WHERE sequence = {entry}"
        ));
    }

    /// Makes it an error of the disk to read the page that has the entry. The log of the store has that page alone then, and
    /// its last byte is not there.
    fn break_the_disk_under(&self, entry: u64) {
        into_the_file(&self.folder.store());
        // SQLite writes no page for a row that it finds as it is to be.
        let add = |some| {
            format!(
                "UPDATE base_journal SET at_utc_us = at_utc_us + {some} WHERE sequence = {entry}"
            )
        };
        self.tamper(&format!("BEGIN; {}; {}; COMMIT", add(1), add(-1)));
        let log = self.folder.store().with_file_name("node.db-wal");
        let log = File::options().write(true).open(log).unwrap();
        // One page with its header, and the header of the log.
        assert_eq!(log.metadata().unwrap().len(), 32 + 24 + 4096);
        log.set_len(32 + 24 + 4095).unwrap();
    }

    /// The number of the last entry.
    fn last_entry(&self) -> u64 {
        let other = rusqlite::Connection::open(self.folder.store()).unwrap();
        let last = "SELECT max(sequence) FROM base_journal";
        let last: i64 = other.query_row(last, [], |row| row.get(0)).unwrap();
        last.unsigned_abs()
    }
}

/// Moves everything from the log of the store into its file.
fn into_the_file(store: &Path) {
    let other = rusqlite::Connection::open(store).unwrap();
    let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
    let left = other.query_row(checkpoint, [], |row| row.get::<_, i64>(0));
    assert_eq!(left, Ok(0), "somebody reads");
}

/// Has the index by the kinds of the journal say a wrong number for the entry with which a start begins, as after a fault of the
/// disk: that of the entry behind it, which is of another kind.
fn spoil_the_index(store: &Path, start: u64) {
    into_the_file(store);
    // A record is the kind and then the number twice, which has a byte of its own from 2 to 127. A page of an index begins
    // with 10.
    let number = u8::try_from(start).unwrap();
    assert!((2..127).contains(&number));
    let record = |number| [START.name().as_bytes(), &[number, number]].concat();
    let (right, wrong) = (record(number), record(number + 1));
    let mut file = fs::read(store).unwrap();
    let mut spoilt = 0;
    for page in file.chunks_mut(4096).filter(|page| page[0] == 10) {
        while let Some(at) = page.windows(right.len()).position(|it| it == right) {
            page[at..][..wrong.len()].copy_from_slice(&wrong);
            spoilt += 1;
        }
    }
    assert!(spoilt > 0, "the index does not have the entry {start}");
    fs::write(store, file).unwrap();
}

/// The body of an entry. It does not matter which.
fn anything() -> Stopped {
    Stopped::of(Cause::Asked, &[], None)
}

/// So many of them, all counted, in a run that is young.
fn all_of(within_an_hour: u32, across_reboots: u32) -> Result<Starts, Reason> {
    Ok(Starts {
        within_an_hour,
        is_at_least: false,
        across_reboots,
        is_flagged: within_an_hour >= 3,
    })
}

/// The clock chip of the box is three hours behind at its first boot, and the node trusts it. Whoever took the time of day for
/// the time between two starts would find more than three hours there.
#[test]
fn three_starts_ten_minutes_apart_are_flagged_whenever_a_clock_that_is_three_hours_behind_is_put_right()
 {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum PutRight {
        InTheRun,
        BetweenTwoRuns,
        Never,
    }
    let behind = 3 * AN_HOUR;
    for put_right in [
        PutRight::InTheRun,
        PutRight::BetweenTwoRuns,
        PutRight::Never,
    ] {
        // The node alone, the whole box in order, and the box when the power goes.
        for (reboots, stops) in [(0, true), (2, true), (2, false)] {
            let mut house = House::new();
            house.clock.set_civil(noon() - behind);
            for run in 1..=2 {
                house.start();
                house.wait(5 * MINUTE);
                if (run, put_right) == (1, PutRight::InTheRun) {
                    house.clock.set_civil(noon() + house.passed);
                }
                house.wait(4 * MINUTE);
                house.note();
                if stops {
                    house.stop();
                }
                if reboots > 0 {
                    house.is_off(MINUTE);
                } else {
                    house.wait(MINUTE);
                }
                let right = noon() + house.passed;
                let is_right = put_right != PutRight::Never;
                house
                    .clock
                    .set_civil(if is_right { right } else { right - behind });
            }
            house.start();
            let expected = all_of(3, reboots);
            assert_eq!(house.look(), expected, "{put_right:?} {reboots} {stops}");
        }
    }
}

/// Each row has the time of each start, and how many of them are within an hour.
#[test]
fn starts_in_one_boot_are_counted_when_they_are_no_more_than_an_hour_before_the_last_one() {
    let [half, whole] = [AN_HOUR / 2, AN_HOUR];
    let two_seconds = Duration::from_secs(2);
    for (starts, expected) in [
        (vec![Duration::ZERO], 1),
        (vec![Duration::ZERO, whole - two_seconds], 2),
        (vec![Duration::ZERO, half, whole - two_seconds], 3),
        (vec![Duration::ZERO, half, whole], 3),
        (vec![Duration::ZERO, half, whole + A_MOMENT], 2),
        (vec![Duration::ZERO, half, whole, whole + half], 3),
        (vec![Duration::ZERO, 2 * whole, 4 * whole], 1),
        (
            vec![
                Duration::ZERO,
                3 * whole,
                3 * whole + half,
                3 * whole + half,
            ],
            3,
        ),
    ] {
        // It does not matter whether a run ends in order.
        for stops in [true, false] {
            let mut house = House::new();
            for start in &starts {
                house.wait(*start - house.passed);
                house.start();
                if stops {
                    house.stop();
                }
            }
            assert_eq!(house.look(), all_of(expected, 0), "{starts:?} {stops}");
        }
    }
}

/// The hour ends with the start. Nobody looks at the moment of the start, and five seconds later the first of the three would
/// be more than an hour ago.
#[test]
fn a_look_some_seconds_after_the_start_still_finds_the_three_starts() {
    let mut house = House::new();
    house.start();
    house.wait(AN_HOUR / 2);
    house.start();
    house.wait(AN_HOUR / 2 - Duration::from_secs(2));
    house.start();
    let starts = house.at_the_last_start();
    house.wait(Duration::from_secs(5));
    assert_eq!(starts.found(), None);
    assert_eq!(starts.look(), all_of(3, 0));
    assert_eq!(starts.found(), Some(all_of(3, 0)));
}

#[test]
fn the_flag_goes_down_when_the_run_is_an_hour_old_and_the_number_stays() {
    let mut house = House::new();
    (0..3).for_each(|_| house.start());
    let starts = house.at_the_last_start();
    assert_eq!(starts.look(), all_of(3, 0));
    house.wait(AN_HOUR - A_MOMENT);
    assert_eq!(starts.look(), all_of(3, 0));
    house.wait(A_MOMENT);
    let over = all_of(3, 0).map(|starts| Starts {
        is_flagged: false,
        ..starts
    });
    assert_eq!(starts.look(), over);
    assert_eq!(starts.found(), Some(over));
    house.wait(30 * DAY);
    assert_eq!(starts.look(), over);
}

#[test]
fn starts_after_short_runs_are_flagged_over_reboots_however_long_the_box_was_off() {
    let mut house = House::new();
    for _ in 0..2 {
        house.start();
        house.wait(5 * MINUTE);
        house.stop();
        house.is_off(3 * DAY);
    }
    house.start();
    assert_eq!(house.look(), all_of(3, 2));
}

/// Every run has more than one entry, and only the last one says how long it was.
#[test]
fn a_run_of_a_week_that_ended_in_order_keeps_what_was_before_it_out_of_the_hour() {
    let mut house = House::new();
    house.start();
    house.stop();
    house.start();
    house.note();
    house.wait(7 * DAY);
    house.stop();
    house.is_off(MINUTE);
    house.start();
    assert_eq!(house.look(), all_of(1, 0));
    house.wait(MINUTE);
    house.stop();
    house.is_off(MINUTE);
    house.start();
    assert_eq!(house.look(), all_of(2, 1));
}

/// The nodes ran for longer than that, and the journal does not have it.
#[test]
fn a_run_that_a_power_cut_ended_counts_up_to_its_last_entry() {
    for (first, second, expected) in [
        (40 * MINUTE, 20 * MINUTE, all_of(3, 2)),
        (40 * MINUTE, 20 * MINUTE + A_MOMENT, all_of(2, 1)),
        (Duration::ZERO, AN_HOUR + A_MOMENT, all_of(1, 0)),
    ] {
        let mut house = House::new();
        for until_the_note in [first, second] {
            house.start();
            house.wait(until_the_note);
            house.note();
            house.wait(2 * DAY);
            house.is_off(MINUTE);
        }
        house.start();
        assert_eq!(house.look(), expected, "{first:?} {second:?}");
    }
}

/// The clock of the second boot goes on from zero, so its readings say nothing beside those of the first.
#[test]
fn two_starts_before_a_reboot_are_as_far_apart_as_the_clock_of_their_boot_says() {
    for (between, expected) in [(49 * MINUTE, 3), (49 * MINUTE + A_MOMENT, 2)] {
        let mut house = House::new();
        house.start();
        house.stop();
        house.wait(between);
        house.start();
        house.wait(11 * MINUTE);
        house.stop();
        house.is_off(MINUTE);
        house.wait(30 * MINUTE);
        house.start();
        assert_eq!(house.look(), all_of(expected, 1), "{between:?}");
    }
}

#[test]
fn a_start_number_that_comes_twice_counts_twice() {
    let mut house = House::new();
    house.start();
    house.start();
    house.numbers_begin_again();
    house.start();
    house.note();
    house.start();
    assert_eq!(house.look(), all_of(4, 0));
    // One after that is gone, and the numbers do not say so. What it has left does.
    house.lose(house.starts[2].0);
    assert_eq!(house.look(), all_of(4, 0));
}

#[test]
fn no_more_than_a_hundred_starts_are_looked_at_and_then_there_are_at_least_as_many() {
    let mut house = House::new();
    house.start();
    house.is_off(MINUTE);
    (0..98).for_each(|_| house.start());
    assert_eq!(house.look(), all_of(99, 1));
    // The start before the reboot is the hundredth, and after that nobody looks at it.
    for across_reboots in [1, 0, 0] {
        house.start();
        let at_least = all_of(100, across_reboots).map(|starts| Starts {
            is_at_least: true,
            ..starts
        });
        assert_eq!(house.look(), at_least);
    }
}
