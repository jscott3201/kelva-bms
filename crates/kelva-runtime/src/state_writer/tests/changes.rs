//! The changes of a stop, one after the other, on the thread of the test.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use super::*;
use crate::tests::log_lines::Log;

const SMALL: usize = 400;

const NO_TIME: &str = "there was no time left for it";

#[test]
fn a_change_has_as_many_whole_snapshots_as_fit_into_it() {
    let half = MOST_BYTES / 2;
    let small = iter::repeat_n(SMALL, MOST_STEPS + 1).collect();
    let cases: [(Vec<usize>, &[usize]); 6] = [
        (vec![], &[]),
        (vec![MOST_BYTES, MOST_BYTES], &[1, 1]),
        (vec![half, half, SMALL], &[2, 1]),
        (vec![half, half + 1], &[1, 1]),
        // The third one waits for its turn, and so does the one after it that would fit.
        (vec![LARGE, LARGE, LARGE, SMALL], &[2, 2]),
        (small, &[MOST_STEPS, 1]),
    ];
    for (sizes, expected) in cases {
        let captures = Captures::of(start(THIS));
        let all = (0..=u16::MAX).zip(&sizes);
        let all: Vec<_> = all.map(|(it, size)| of_bytes(it, *size)).collect();
        all.iter().for_each(|it| captures.put(it.clone()));
        let mut taken = Vec::new();
        for count in expected {
            let some = captures.take();
            assert_eq!(some.len(), *count, "{:?}", &sizes[..sizes.len().min(4)]);
            let steps = some.iter().map(|it| Step::Run(it.clone().into_statement()));
            assert!(Prepared::of(None, steps.collect()).is_ok());
            taken.extend(some);
        }
        assert!(taken == all);
        assert_eq!(captures.take(), []);
    }
}

/// A writer that is given up between two changes has nothing in its hand.
#[test]
fn only_what_a_writer_has_taken_and_not_answered_for_may_be_stored() {
    let captures = Captures::of(start(THIS));
    let lost = || { captures.lost() }.map(|lost| (lost.rules, lost.may_be_stored));
    assert_eq!(lost(), None);
    (1..=3).for_each(|number| captures.put(of_bytes(number, LARGE)));
    assert_eq!(lost(), Some((3, false)));
    assert_eq!(captures.take().len(), 2);
    assert_eq!(lost(), Some((3, true)));
    captures.stored(2);
    assert_eq!(lost(), Some((1, false)));
    assert_eq!(captures.take().len(), 1);
    assert_eq!(lost(), Some((1, true)));
    captures.stored(1);
    assert_eq!(lost(), None);
}

#[test]
fn more_snapshots_than_fit_into_one_change_are_all_stored_for_the_next_start() {
    let site = Site::with_earlier([1, 2]);
    (1..=5).for_each(|number| site.captures(number, LARGE));
    site.stops();
    assert_eq!(site.captures.lost(), None);
    assert_eq!(site.found_of(1..=5), [1, 2, 3, 4, 5]);
    assert_eq!(rows_of(&site.folder, EARLIER), 0);
}

/// The second change of three. The third would have been stored, and so would the deletes.
#[test]
fn after_a_change_that_failed_nothing_more_is_tried_and_what_was_stored_before_it_is_good() {
    let site = Site::with_earlier([9]);
    (1..=5).for_each(|number| site.captures(number, LARGE));
    let store = site.store();
    let writer = site.writer_on(&store);
    site.by_hand(&refuses(4));
    let changes = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&changes);
    store.put_in(At::TheWork, move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let log = Log::new();
    writer.finish(site.now());
    assert_eq!(changes.load(Ordering::Relaxed), 2);
    assert_eq!(log.lines(), [""; 0]);
    site.by_hand("DROP TRIGGER refuses");
    assert_eq!(site.found_of(1..=5), [1, 2]);
    let lost = site.captures.lost().unwrap();
    assert_eq!((lost.rules, lost.may_be_stored), (3, false));
    assert!(lost.why.starts_with("not stored: "), "{lost:?}");
    assert_eq!(rows_of(&site.folder, EARLIER), 1);
}

#[test]
fn a_stop_with_nothing_to_capture_deletes_what_every_other_start_has_left_in_pieces() {
    let site = Site::with_earlier(0..130);
    // The counter of another store may have been ahead of this one.
    site.by_hand("UPDATE runtime_snapshot SET start = 100 WHERE rowid % 2");
    let rows = || [EARLIER, 100].map(|it| rows_of(&site.folder, it));
    let mut writer = site.writer();
    let some = || Prepared::of(Some(snapshot::delete_some(&start(THIS))), vec![]).unwrap();
    for left in [66, 2, 0] {
        let done = writer.change(&some(), site.now());
        assert!(matches!(done, Ok(Done::Stored(_))), "{done:?}");
        assert_eq!(rows().iter().sum::<usize>(), left);
    }
    assert_eq!(writer.change(&some(), site.now()), Ok(Done::AlreadyThere));

    let site = Site::with_earlier(0..130);
    site.stops();
    assert_eq!(rows_of(&site.folder, EARLIER), 0);
    assert_eq!(site.captures.lost(), None);
}

/// The file of the store is gone when the disk is to take the change, so the store cannot say whether it is in there.
#[test]
fn a_change_of_which_the_store_does_not_know_whether_it_is_stored_is_told_as_that() {
    let site = Site::with_earlier([]);
    site.captures(1, SMALL);
    let store = site.store();
    let writer = site.writer_on(&store);
    let file = site.folder.file();
    store.put_in(At::TheCommit, move || fs::remove_file(&file).unwrap());
    writer.finish(site.now());
    let lost = site.captures.lost().unwrap();
    assert_eq!((lost.rules, lost.may_be_stored), (1, true));
    assert!(
        lost.why.starts_with("nobody knows whether it is stored: "),
        "{lost:?}"
    );
}

/// The scan thread of the second one was given up, and comes back while the old rows are deleted.
#[test]
fn what_is_captured_while_the_old_rows_are_deleted_is_stored_too() {
    let site = Site::with_earlier(0..130);
    site.captures(1, SMALL);
    let store = site.store();
    let writer = site.writer_on(&store);
    let (changes, late) = (AtomicUsize::new(0), site.captures.clone());
    store.put_in(At::TheWork, move || {
        // The first change stores the first one, and the second one deletes.
        if changes.fetch_add(1, Ordering::Relaxed) == 1 {
            late.put(of_bytes(2, SMALL));
        }
    });
    writer.finish(site.now());
    assert_eq!(site.captures.lost(), None);
    assert_eq!(site.found_of([1, 2, 3]), [1, 2]);
    assert_eq!(rows_of(&site.folder, EARLIER), 0);
}

/// If the delete came first, its failure would cost the snapshots. Nothing is lost by it, so only the log says it.
#[test]
fn a_delete_that_fails_costs_no_snapshot_because_it_comes_last_and_the_log_says_why() {
    let site = Site::with_earlier([2]);
    site.captures(1, SMALL);
    let writer = site.writer();
    site.by_hand(
        "CREATE TRIGGER refuses BEFORE DELETE ON runtime_snapshot BEGIN SELECT RAISE(ABORT, 'no'); END",
    );
    let log = Log::new();
    writer.finish(site.now());
    let [line] = <[_; 1]>::try_from(log.lines()).unwrap();
    let says = "WARN the states of the fault rules from earlier starts were not all deleted cause=not stored: ";
    assert!(line.starts_with(says), "{line}");
    site.by_hand("DROP TRIGGER refuses");
    assert_eq!(site.captures.lost(), None);
    assert_eq!(site.found_of([1, 2]), [1]);
    // It is there, and no start takes it.
    assert_eq!(rows_of(&site.folder, EARLIER), 1);
}

/// The next start may be killed before it stores anything. The one after that finds the same row.
#[test]
fn only_the_next_start_can_use_what_a_stop_has_stored() {
    let site = Site::of(THIS, Folder::new());
    site.captures(1, SMALL);
    site.stops();
    assert!(found(&site.folder, 1, THIS + 1).is_ok());
    for other in [THIS, THIS + 2, THIS + 3] {
        let refused = found(&site.folder, 1, other).unwrap_err();
        assert_eq!(refused, Refusal::NotTheLastStop(7), "{other}");
    }
}

/// How long after the stop was asked for a change is due, and whether it still has time.
#[test]
fn no_change_begins_that_could_end_after_the_limit_of_the_stop() {
    // It waits, holds the lock and is taken by the disk.
    assert_eq!(BUSY_TIMEOUT + SERVICE_LIMIT + SPARE, STOP_LIMIT);
    let cases = [(0, true), (4_999, true), (5_000, false), (60_000, false)];
    for (passed, has_time) in cases {
        let site = Site::of(THIS, Folder::new());
        site.captures(1, SMALL);
        let (writer, asked) = (site.writer(), site.now());
        site.clock.advance(Duration::from_millis(passed));
        writer.finish(asked);
        assert_eq!(site.found(1).is_ok(), has_time, "{passed}");
        let why = site.captures.lost().map(|lost| lost.why);
        assert_eq!(why, (!has_time).then(|| NO_TIME.to_owned()));
    }
}

/// The store is busy for longer than there is time. By the clock of the node nearly all of it is over already, so the test
/// need not wait for five seconds.
#[test]
fn a_change_waits_for_a_busy_store_only_as_long_as_there_is_time() {
    let site = Site::with_earlier([2]);
    (1..=5).for_each(|number| site.captures(number, LARGE));
    let (writer, asked) = (site.writer(), site.now());
    let busy = Connection::open(site.folder.file()).unwrap();
    busy.execute_batch("BEGIN IMMEDIATE").unwrap();
    site.clock.advance(Duration::from_millis(4_900));
    let began = Instant::now();
    writer.finish(asked);
    let took = began.elapsed();
    drop(busy);
    assert!(took >= Duration::from_millis(100), "{took:?}");
    assert!(took < Duration::from_secs(3), "{took:?}");
    let lost = site.captures.lost().unwrap();
    assert_eq!(
        (lost.rules, &*lost.why),
        (
            5,
            "not stored: another connection keeps the node store busy"
        )
    );
    assert!(site.found_of(1..=5).is_empty());
}

/// The store did not take the generation of the writer when it was opened, and would take it now. The pause until the next
/// try still runs.
#[test]
fn a_writer_that_the_store_has_refused_asks_it_once_more_at_the_stop() {
    let site = Site::with_earlier([]);
    site.by_hand(NO_MORE_GENERATIONS);
    let writer = site.writer();
    assert!(writer.store.has_no_generation().is_some());
    site.by_hand(ROOM_AGAIN);
    site.captures(1, SMALL);
    writer.finish(site.now());
    assert_eq!(site.captures.lost(), None);
    assert_eq!(site.found_of([1]), [1]);
}

fn log_of(folder: &Folder) -> PathBuf {
    folder.file().with_extension("db-wal")
}

/// What the disk holds when the node is killed, or loses its power, with only the first bytes of the log written.
fn as_after_a_kill(folder: &Folder, log: usize) -> Folder {
    let left = Folder::new();
    fs::copy(folder.file(), left.file()).unwrap();
    let bytes = fs::read(log_of(folder)).unwrap();
    fs::write(log_of(&left), &bytes[..log]).unwrap();
    left
}

/// Where each change ends that this log has after `from`. The header of its last page says so.
fn ends_of_changes(log: &[u8], from: usize) -> Vec<usize> {
    let number = |at: usize| u32::from_be_bytes(log[at..at + 4].try_into().unwrap());
    let page = 24 + number(8) as usize;
    let pages = (32..log.len()).step_by(page);
    let ends = pages.filter(|at| number(at + 4) != 0).map(|at| at + page);
    ends.filter(|end| *end > from).collect()
}

/// There is one snapshot more than a change can have steps. So there are two such changes, and the log of the store is
/// short enough to stay in one piece.
#[test]
fn a_kill_at_any_moment_of_a_stop_leaves_whole_changes_and_never_a_part_of_one() {
    let last = u16::try_from(MOST_STEPS).unwrap();
    // Two of these get a new snapshot, one in each of the two changes.
    let site = Site::with_earlier(iter::once(0).chain(last..last + 131));
    let store = site.store();
    let writer = site.writer();
    let begins = fs::read(log_of(&site.folder)).unwrap().len();
    (0..=last).for_each(|number| site.captures(number, SMALL));
    writer.finish(site.now());
    assert_eq!(site.captures.lost(), None);

    let log = fs::read(log_of(&site.folder)).unwrap();
    let ends = ends_of_changes(&log, begins);
    // The rows of the earlier start and of this one.
    let all = MOST_STEPS + 1;
    let after_each = [(131, MOST_STEPS), (130, all), (66, all), (2, all), (0, all)];
    assert_eq!(ends.len(), after_each.len());
    let mut before = (132, 0);
    for (end, after) in ends.into_iter().zip(after_each) {
        for (log, expected) in [(end - 1, before), (end, after)] {
            let left = as_after_a_kill(&site.folder, log);
            let rows = [EARLIER, THIS].map(|it| rows_of(&left, it));
            assert_eq!(<(usize, usize)>::from(rows), expected, "{log} of {end}");
            // The first and the last one of the first change, the one of the second, and one that only the earlier start has.
            for number in [0, last - 1, last, last + 1] {
                let found = found(&left, number, THIS + 1);
                let is_stored = usize::from(number) < expected.1;
                let is_not = matches!(found, Err(Refusal::NoSnapshot | Refusal::NotTheLastStop(6)));
                assert_eq!(
                    (found.is_ok(), is_not),
                    (is_stored, !is_stored),
                    "{found:?}"
                );
            }
        }
        before = after;
    }
    drop(store);
}
