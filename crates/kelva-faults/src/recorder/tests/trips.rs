//! A recorder whose change holds the store for too long: by its own doing, and by that of the disk.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use kelva_base::store::faults::{At, stand_in_computed};

use super::replaced::Site;
use super::*;

/// What a change may take here, and not the two seconds of the node.
pub(super) const LIMIT: Duration = Duration::from_millis(100);

/// The next recorder, whose changes may take no longer than that.
pub(super) fn next(site: &Site) -> (Worker, Sender<Told>) {
    let (mut worker, tells) = site.next();
    let writer = { &site.store }.service_writer(store::PART, &store::SHAPES, LIMIT);
    worker.recorder.writer = writer.unwrap();
    (worker, tells)
}

/// From here on the disk takes twice as long as a change may. Gives how many changes it has held up.
pub(super) fn is_slow(store: &Store) -> Arc<AtomicU64> {
    let held_up = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&held_up);
    store.put_in(At::TheWork, move || {
        count.fetch_add(1, Ordering::Relaxed);
        thread::sleep(LIMIT * 2);
    });
    held_up
}

fn is_quick(store: &Store) {
    store.put_in(At::TheWork, || ());
}

/// The guard is told that the thread computed all the time. One that really does so gets less than half of the time on a busy
/// machine, which is rightly the disk's doing. That the guard reads what a thread computes, `kelva-base` tests.
#[test]
fn a_recorder_that_computes_for_too_long_ends_after_the_first_time_and_the_next_one_stores_the_event()
 {
    let mut site = Site::new(ROOM);
    site.finds(1);
    let tries = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&tries);
    site.store.put_in(At::TheWork, move || {
        count.fetch_add(1, Ordering::Relaxed);
        thread::sleep(LIMIT * 2);
        // More than any change can have had the store.
        stand_in_computed(Duration::from_secs(3600));
    });
    let (worker, tells) = next(&site);
    let recording = recording_of(worker, tells);
    wait_until(|| recording.has_ended());
    assert_eq!(
        (recording.own_trips(), recording.trips.of_the_disk()),
        (1, 0)
    );
    assert_eq!(tries.load(Ordering::Relaxed), 1);
    let status = site.backlog.monitor().status();
    let held = StoreError::HeldTooLong(LIMIT);
    assert_eq!(status.last_error.unwrap().error, held);
    assert_eq!(status.events_waiting, 1);
    is_quick(&site.store);
    let (worker, tells) = next(&site);
    let recording = recording_of(worker, tells);
    wait_until(|| recording.monitor().status().events_waiting == 0);
    assert_eq!(recording.own_trips(), 0);
    assert_eq!(recording.stop(), Ok(Stopped::default()));
    site.has_stored_all_in(&[1]);
}

#[test]
fn a_disk_that_holds_up_five_changes_in_a_row_ends_no_recorder_and_others_store_in_between() {
    let mut site = Site::new(ROOM);
    let (mut worker, _tells) = next(&site);
    let held_up = is_slow(&site.store);
    let another = other(&site.folder);
    for count in 1..=5 {
        site.finds(1);
        worker.recorder.writer.pass_over_the_pause();
        assert!(worker.goes_on());
        assert_eq!(held_up.load(Ordering::Relaxed), count);
        // The store is left alone for now, and somebody else has it.
        assert!(worker.goes_on());
        assert_eq!(held_up.load(Ordering::Relaxed), count);
        let stores = format!("CREATE TABLE another_{count} (x)");
        another.execute_batch(&stores).unwrap();
    }
    let trips = worker.recorder.writer.trips();
    assert_eq!((trips.own(), trips.of_the_disk()), (0, 5));
    let status = site.backlog.monitor().status();
    assert_eq!((status.events_waiting, status.events_lost), (5, 0));
    is_quick(&site.store);
    worker.recorder.writer.pass_over_the_pause();
    catch_up(&mut worker);
    site.has_stored_all_in(&[1; 5]);
}

/// The supervisor asks this of one that is silent.
#[test]
fn a_recorder_is_at_the_store_while_it_waits_there_and_not_after_that_also_when_it_panics_there() {
    for panics in [false, true] {
        let mut site = Site::new(ROOM);
        let (mut worker, _tells) = site.next();
        let place = worker.recorder.writer.whereabouts();
        let was_there = Arc::new(AtomicBool::new(false));
        let (seen, looks) = (Arc::clone(&was_there), place.clone());
        site.store.put_in(At::TheCommit, move || {
            seen.store(looks.is_the_store(), Ordering::Relaxed);
            assert!(!panics, "a test wanted this");
        });
        site.finds(1);
        assert!(!place.is_the_store());
        let goes_on = catch_unwind(AssertUnwindSafe(|| worker.goes_on()));
        assert_eq!(goes_on.is_err(), panics);
        assert!(was_there.load(Ordering::Relaxed) && !place.is_the_store());
    }
}

/// The disk may be quick again by then, and nobody waits for the end of the pause to find that out.
#[test]
fn a_stop_in_the_middle_of_the_pause_has_one_last_try_and_stores_all_when_the_disk_is_quick_again()
{
    for is_quick_again in [true, false] {
        let mut site = Site::new(ROOM);
        let (mut worker, tells) = next(&site);
        let held_up = is_slow(&site.store);
        site.finds(200);
        assert!(worker.goes_on());
        if is_quick_again {
            is_quick(&site.store);
        }
        drop((tells, held_up.swap(0, Ordering::Relaxed)));
        let unstored = ends(worker).unstored;
        let expected = if is_quick_again { (0, 0) } else { (200, 1) };
        assert_eq!((unstored, held_up.load(Ordering::Relaxed)), expected);
        assert_eq!(stored(&site.folder).len() as u64, 200 - unstored);
    }
}
