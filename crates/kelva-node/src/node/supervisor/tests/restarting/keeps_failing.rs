//! What the journal and the log have of a child that fails again and again and is not parked for it.

use super::super::keeps_changing::told;
use super::*;
use crate::node::entries::tests::{ByHand, last};
use crate::node::start::TABLES;
use crate::node::tests::building::System;
use crate::node::timekeeping::{FirstLook, Watch};

/// It has no limit, and may be silent for as long as any service.
const NEVER_PARKED: ChildSpec = specs::API;

const HOUR: u32 = 3600;
const DAY: u32 = 24 * HOUR;

/// What becomes of each run.
#[derive(Clone, Copy)]
enum Does {
    /// It ends as soon as it runs.
    Ends,
    /// It falls silent at the store as soon as it runs, and comes back when it was given up.
    HangsAtTheStore,
    /// The same anywhere else.
    HangsElsewhere,
    Works,
}

/// The child, and a journal that goes by the clock of the looks.
struct Told {
    tried: Tried,
    by_hand: ByHand,
    /// Whether the store takes what is there for it.
    is_open: bool,
    folder: Folder,
    _store: Store,
    log: Log,
    began: Duration,
    second: u32,
}

impl Told {
    fn new(spec: ChildSpec) -> Self {
        let mut tried = Tried::new(spec);
        let log = Log::new();
        let folder = Folder::new();
        let store = Store::open(&folder.store()).unwrap();
        let clock = tried.watched.clock.clock();
        let journal = Journal::start(&store, clock.clone(), untrusted(), boot("first"), None);
        let (entries, by_hand) = ByHand::start(journal.unwrap().1, clock.clone());
        tried.watched.children.entries = Some(entries);
        Self {
            tried,
            by_hand,
            is_open: true,
            folder,
            _store: store,
            log,
            began: clock.now().monotonic().since_origin(),
            second: 0,
        }
    }

    fn look_after(&mut self, time: Duration) -> ChildState {
        let state = self.tried.look_after(time);
        if self.is_open {
            self.store();
        }
        state
    }

    /// Stores what waits, and gives how much that was.
    fn store(&mut self) -> usize {
        let mut count = 0;
        while let Some((.., is_stored)) = self.by_hand.store_next() {
            assert!(is_stored);
            count += 1;
        }
        count
    }

    /// Looks once a second until `until`. No time passes while a start is under way.
    fn run(&mut self, until: u32, does: Does) {
        loop {
            wait_until("the start is over", || {
                self.look_after(Duration::ZERO) != ChildState::Starting
            });
            let run = self.tried.newest();
            let is_up = self.tried.state() == ChildState::Running;
            match does {
                Does::Ends if is_up => {
                    run.has_ended.store(true, Ordering::Relaxed);
                    self.look_after(Duration::ZERO);
                }
                Does::HangsAtTheStore | Does::HangsElsewhere if is_up => {
                    let is_there = matches!(does, Does::HangsAtTheStore);
                    run.is_at_the_store.store(is_there, Ordering::Relaxed);
                }
                Does::Works => run.heartbeat.mark(),
                _ if !is_up => run.has_ended.store(true, Ordering::Relaxed),
                _ => {}
            }
            if self.second == until {
                return;
            }
            self.second += 1;
            self.look_after(SECOND);
        }
    }

    /// The same until the child is in `state`.
    fn until(&mut self, state: ChildState, does: Does) {
        for _ in 0..200 {
            if self.tried.state() == state {
                return;
            }
            self.run(self.second + 1, does);
        }
        panic!("it is {:?} and never {state:?}", self.tried.state());
    }

    /// Closes the journal and gives its entries. Every change has its line in the log, and is in an entry or in the line on
    /// what has none. None is in two of them.
    fn ends(mut self) -> (Vec<String>, Log) {
        self.store();
        self.by_hand.end();
        let children = &mut self.tried.watched.children;
        let entries = children.entries.take().unwrap();
        assert_eq!(entries.stop(last()), Ok(()));
        children.tell_of_the_untold();
        let left = self.log.with("have no entry");
        let left = left.iter().map(|line| line.rsplit_once('=').unwrap().1);
        let left: u64 = left.map(|count| count.parse::<u64>().unwrap()).sum();
        let changes = self.log.with(" before=").into_iter();
        let changes = changes.filter(|line| line.contains(" part=")).count();
        let changes = u64::try_from(changes).unwrap();
        assert_eq!(self.by_hand.changes_told + left, changes);
        assert!(left < changes);
        (told(&self.folder, self.began), self.log)
    }
}

/// The second of each entry.
fn seconds(told: &[String]) -> Vec<u32> {
    let seconds = told.iter().map(|entry| entry.split_once(' ').unwrap().0);
    seconds.map(|second| second.parse().unwrap()).collect()
}

/// It fails as soon as it runs. Its longest back-off is a minute.
#[test]
fn a_part_without_a_limit_that_fails_all_day_has_three_ends_at_once_and_one_entry_an_hour_then() {
    let mut told = Told::new(NEVER_PARKED);
    told.run(DAY, Does::Ends);
    let (found, _) = told.ends();
    let mut expected = vec![
        "0 api running backing_off ended_unasked 0".to_owned(),
        "1 api backing_off backing_off ended_unasked 2".to_owned(),
        "3 api backing_off backing_off ended_unasked 2".to_owned(),
        // 62 times it was started, ran and ended. The last end was held back too, and counts with the others.
        "3603 api backing_off backing_off ended_unasked 186".to_owned(),
    ];
    let each_hour = (2..24).map(|hour| {
        let second = 3 + hour * HOUR;
        format!("{second} api backing_off backing_off ended_unasked 180")
    });
    expected.extend(each_hour);
    assert_eq!(found, expected);
}

#[test]
fn after_an_hour_without_a_failure_the_next_three_ends_have_their_entries_at_once_again() {
    let mut told = Told::new(NEVER_PARKED);
    told.run(8, Does::Ends);
    // The last one was in second 7. It is up again in second 15.
    told.run(7 + HOUR, Does::Works);
    told.run(8 + HOUR, Does::Ends);
    let (found, _) = told.ends();
    let expected = [
        "0 api running backing_off ended_unasked 0",
        "1 api backing_off backing_off ended_unasked 2",
        "3 api backing_off backing_off ended_unasked 2",
        "3603 api backing_off running started 5",
        "3607 api running backing_off ended_unasked 0",
        "3608 api backing_off backing_off ended_unasked 2",
    ];
    assert_eq!(found, expected);
}

/// Each run of the service is silent for half a minute, and so is each commit. In the middle of the day it panics once.
#[test]
fn a_service_on_a_disk_that_hangs_all_day_has_one_entry_an_hour_and_one_at_once_when_it_panics() {
    let mut told = Told::new(SPEC);
    told.run(DAY / 2, Does::HangsAtTheStore);
    told.until(ChildState::Running, Does::HangsAtTheStore);
    let panics = told.second;
    told.run(panics, Does::Ends);
    told.run(DAY, Does::HangsAtTheStore);
    assert_ne!(told.tried.state(), ChildState::Parked);
    let (found, log) = told.ends();
    assert_eq!(log.with("parked"), Vec::<String>::new());

    let at = seconds(&found);
    let (before, after): (Vec<u32>, Vec<u32>) = at.iter().partition(|second| **second < panics);
    assert_eq!(before[..2], [30, 90]);
    let an_hour_apart = |at: &[u32]| at.windows(2).all(|two| two[1] - two[0] == HOUR);
    assert!(an_hour_apart(&before[1..]) && before.len() == 13, "{at:?}");
    assert!(
        after[0] == panics && an_hour_apart(&after) && after.len() == 13,
        "{panics} {at:?}"
    );
    let panic = &found[before.len()];
    assert!(panic.contains(" backing_off ended_unasked "), "{panic}");
    let held_back = panic.rsplit_once(' ').unwrap().1;
    assert!(held_back.parse::<u32>().unwrap() > 10, "{panic}");
}

/// Each of these but the first counts toward its limit, and the last one parks it.
#[test]
fn what_counts_toward_the_limit_has_its_entry_at_once_also_while_the_disk_hangs_all_the_time() {
    let mut told = Told::new(SPEC);
    told.run(400, Does::HangsAtTheStore);
    told.until(ChildState::Running, Does::HangsAtTheStore);
    let up_to_here = told.second;
    told.until(ChildState::BackingOff, Does::HangsElsewhere);
    seen(&told.tried.shared).starts.push(Way::Fails);
    told.until(ChildState::Running, Does::Works);
    told.tried.newest().own_trips.store(1, Ordering::Relaxed);
    told.look_after(Duration::ZERO);
    told.until(ChildState::Running, Does::Works);
    told.run(told.second, Does::Ends);
    assert_eq!(told.tried.state(), ChildState::Parked);
    let (found, _) = told.ends();
    let since_then = seconds(&found).into_iter().zip(&found);
    let since_then = since_then.filter(|(second, _)| *second > up_to_here);
    let causes = since_then.map(|(_, entry)| entry.split(' ').nth(4).unwrap());
    let expected = [
        "given_up",
        "start_failed",
        "held_the_store",
        "too_many_failures",
    ];
    assert_eq!(causes.collect::<Vec<_>>(), expected, "{found:?}");
}

/// Three silences do not make the pace slow. The fourth does, in the minute in which the failure would have waited.
#[test]
fn a_start_that_fails_between_the_third_and_the_fourth_silence_at_the_store_has_its_entry_at_once()
{
    let mut told = Told::new(SPEC);
    told.run(93, Does::HangsAtTheStore);
    seen(&told.tried.shared).starts.push(Way::Fails);
    told.run(HOUR, Does::HangsAtTheStore);
    let (found, _) = told.ends();
    let expected = [
        "30 api running stalled silent 0",
        // It was given up, started and ran, twice, and was silent between that.
        "90 api stalled running started 7",
        "97 api running backing_off start_failed 3",
    ];
    assert_eq!(found, expected);
}

/// It comes before any silence, and so it waits for its minute. The disk hangs before that is over, with an entry on its way.
#[test]
fn a_failure_that_counts_and_waits_for_its_minute_is_told_with_the_first_silence_at_the_store() {
    let mut told = Told::new(SPEC);
    told.is_open = false;
    seen(&told.tried.shared).starts.push(Way::Fails);
    told.run(0, Does::Ends);
    told.run(300, Does::HangsAtTheStore);
    told.is_open = true;
    told.run(HOUR, Does::HangsAtTheStore);
    let (found, _) = told.ends();
    let expected = [
        "0 api running backing_off ended_unasked 0",
        // The start that failed is one of these.
        "33 api backing_off backing_off given_up 5",
    ];
    assert_eq!(found, expected);
}

/// It hangs elsewhere or cannot start, and the disk hangs all the time before that and after it.
#[test]
fn a_failure_that_counts_has_its_entry_at_once_after_any_number_of_silences_at_the_store() {
    for silences in 1..=6 {
        for (cause, does) in [
            ("given_up", Does::HangsElsewhere),
            ("start_failed", Does::HangsAtTheStore),
        ] {
            let mut told = Told::new(SPEC);
            for _ in 0..silences {
                told.until(ChildState::Running, Does::HangsAtTheStore);
                told.until(ChildState::BackingOff, Does::HangsAtTheStore);
            }
            if cause == "start_failed" {
                seen(&told.tried.shared).starts.push(Way::Fails);
            }
            let failures = |told: &Told| told.log.with(cause).len();
            let before = failures(&told);
            while failures(&told) == before {
                assert!(told.second < 1000, "{silences} {cause}");
                told.run(told.second + 1, does);
            }
            let failed = told.second;
            told.run(failed + 200, Does::HangsAtTheStore);
            let (found, _) = told.ends();
            let its_own = format!(" backing_off {cause} ");
            let is_there =
                |it: &String| it.starts_with(&format!("{failed} ")) && it.contains(&its_own);
            assert!(found.iter().any(is_there), "{silences} {failed} {found:?}");
        }
    }
}

/// Its ends would each wait there otherwise. What comes after the first one is counted with the next.
#[test]
fn one_entry_waits_of_a_part_without_a_limit_that_fails_while_the_store_takes_nothing_for_an_hour()
{
    let mut told = Told::new(NEVER_PARKED);
    told.is_open = false;
    told.run(HOUR, Does::Ends);
    assert_eq!(told.store(), 1);
    told.is_open = true;
    told.run(HOUR + 10, Does::Ends);
    let (found, _) = told.ends();
    let expected = [
        "0 api running backing_off ended_unasked 0",
        // 64 times it was started, ran and ended.
        "3600 api backing_off backing_off ended_unasked 192",
    ];
    assert_eq!(found, expected);
}

/// It comes back each time, with the waits of any part. The log has each failure, and one line that says that there are too
/// many.
#[test]
fn ten_failures_in_ten_minutes_have_one_line_that_a_part_without_a_limit_fails_too_often() {
    const TOO_OFTEN: &str = "a part fails more often than a service may";
    let mut tried = Tried::new(NEVER_PARKED);
    let log = Log::new();
    let fail = |tried: &mut Tried, waits: &[u32]| {
        for seconds in waits {
            assert_eq!(tried.ends(), ChildState::BackingOff);
            tried.backs_off(*seconds);
            tried.until(ChildState::Running);
        }
        log.with(TOO_OFTEN)
    };
    assert_eq!(fail(&mut tried, &[1, 2, 4]), Vec::<String>::new());
    let told = fail(&mut tried, &[8, 16, 32, 60, 60, 60, 60]);
    let line = "ERROR a part fails more often than a service may, and is started again all the same part=API \
                restarts=3 window_s=600";
    assert_eq!(told, [line]);

    // It is well for ten minutes, and then it begins again.
    for _ in 0..600 {
        tried.newest().heartbeat.mark();
        assert_eq!(tried.look_after(SECOND), ChildState::Running);
    }
    assert_eq!(fail(&mut tried, &[1, 2, 4]).len(), 1);
    assert_eq!(fail(&mut tried, &[8, 16]), [line, line]);
}

/// No person can do anything about the part then.
#[test]
fn what_the_disk_holds_up_is_no_reason_to_say_that_a_part_fails_too_often() {
    let mut told = Told::new(NEVER_PARKED);
    told.run(1200, Does::HangsAtTheStore);
    let (_, log) = told.ends();
    assert!(log.with("given_up").len() > 10);
    assert_eq!(log.with("more often"), Vec::<String>::new());
}

/// It fails every four minutes, which never parks it, and each time it has an entry at once. The ninth finds no room. Then the
/// store takes one and falls silent again, so the tenth has room.
#[test]
fn eight_entries_of_a_part_wait_while_the_store_says_nothing_and_the_others_and_the_clock_have_theirs()
 {
    const HOURS: u32 = 4 * HOUR;
    let mut told = Told::new(SPEC);
    let system = System::in_folder(&told.folder);
    system.says(true);
    let clock = told.tried.watched.clock.clock();
    let mut writer = told._store.writer(&TABLES).unwrap();
    let watch = Watch::begin(
        system.timekeeping(),
        clock,
        &boot("first"),
        &mut writer,
        &FirstLook::default(),
    );
    drop(writer);
    told.tried.watched.children.clock = Some(SharedWatch::of(watch));
    told.look_after(Duration::ZERO);

    told.is_open = false;
    for time in (240..=HOURS).step_by(240) {
        told.run(time, Does::Works);
        if time == 2400 {
            assert!(told.by_hand.store_next().unwrap().2);
        }
        told.run(time, Does::Ends);
    }
    let missed =
        "ERROR too many changes wait, and the journal misses this one part=API after=backing_off";
    assert_eq!(told.log.with("too many changes"), [missed]);

    // Another part is parked, and somebody sets the clock, which the kernel does not know any more.
    let Watched { children, clock } = &mut told.tried.watched;
    children.add(Part::Recorder, specs::RECORDER);
    let other = children.list.last_mut().unwrap();
    let parked = other.go(ChildState::Parked, Cause::TooManyFailures);
    let now = clock.clock().now();
    other.tell(Some(parked), now.monotonic(), &mut children.entries);
    system.says(false);
    clock.set_civil(now.civil() + 600 * SECOND);
    told.run(HOURS + 30, Does::Works);

    // The clock has one for the step and one for the trust.
    assert_eq!(told.store(), 8 + 1 + 2);
    told.is_open = true;
    told.run(HOURS + 59, Does::Works);
    let store = rusqlite::Connection::open(told.folder.store()).unwrap();
    let clock = "SELECT (boot_ns / 1000000000) || (body ->> '$.after.reason') FROM base_journal \
                 WHERE kind = 'node.clock.trust_changed' ORDER BY sequence DESC LIMIT 1";
    let clock: String = store.query_row(clock, [], |row| row.get(0)).unwrap();
    let looked = told.began.as_secs() + u64::from(HOURS);
    assert_eq!(clock, format!("{looked}stepped"));
    told.run(HOURS + 60, Does::Works);
    let (found, _) = told.ends();
    let expected = [
        "1920 api backing_off backing_off ended_unasked 2",
        "2400 api backing_off backing_off ended_unasked 5",
        "14400 event_recorder starting parked too_many_failures 0",
        // 50 more ends have found no room, each with the start and the run before it. The last one had an entry of its own.
        "14460 api backing_off backing_off ended_unasked 149",
    ];
    assert_eq!(
        (found.len(), &found[7..]),
        (11, &expected.map(str::to_owned)[..])
    );
}
