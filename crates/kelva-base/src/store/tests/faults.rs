//! What a test of a crate above puts into the changes of a service, and that each place is where it says.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;

use super::super::faults::{At, stand_in_computed};
use super::guard::{SHORT, notes_with, refused, service};
use super::*;

#[test]
fn a_wait_in_the_work_trips_the_guard_and_one_in_the_commit_or_before_the_answer_does_not() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    let waits = || thread::sleep(SHORT * 2);
    store.put_in(At::TheWork, waits);
    let ended = service.change(&notes_with(&["work"]));
    assert_eq!(ended, refused(StoreError::HeldTooLong(SHORT)));
    assert_eq!(service.trips().of_the_disk(), 1);
    store.put_in(At::TheWork, || ());
    for (at, words) in [(At::TheCommit, "commit"), (At::TheAnswer, "answer")] {
        store.put_in(at, waits);
        service.pass_over_the_pause();
        let began = std::time::Instant::now();
        assert!(service.change(&notes_with(&[words])).is_ok(), "{at:?}");
        assert!(began.elapsed() >= SHORT * 2);
        store.put_in(at, || ());
    }
    assert_eq!(service.trips().of_the_disk(), 1);
    assert_eq!(notes(&folder), ["commit", "answer"]);
}

/// For a test of a crate above, whose service is to compute for too long also when the machine gives it no time for that.
#[test]
fn a_wait_that_is_stood_in_for_as_computed_is_the_services_own_doing_in_that_change_alone() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    let trips = |service: &ServiceWriter| {
        let trips = service.trips();
        [trips.own(), trips.of_the_disk()]
    };
    store.put_in(At::TheWork, || {
        thread::sleep(SHORT);
        stand_in_computed(Duration::from_secs(3600));
    });
    let too_long = refused(StoreError::HeldTooLong(SHORT));
    assert_eq!(service.change(&notes_with(&["computed"])), too_long);
    assert_eq!(trips(&service), [1, 0]);
    // What this thread was given before says nothing of the next change.
    store.put_in(At::TheWork, || thread::sleep(SHORT));
    assert_eq!(service.change(&notes_with(&["waited"])), too_long);
    assert_eq!(trips(&service), [1, 1]);
}

/// A core part goes past it, and so does the change that raises the generation of the next writer.
#[test]
fn a_service_that_hangs_in_its_commit_holds_the_store_and_one_that_waits_for_its_answer_does_not() {
    for (at, is_held) in [(At::TheCommit, true), (At::TheAnswer, false)] {
        let folder = Folder::new();
        let (store, mut core) = open(&folder);
        let mut service = service(&store, SHORT);
        let (comes, has_come) = channel();
        let (lets_go, held) = channel::<()>();
        let held = Mutex::new(held);
        store.put_in(at, move || {
            let _ = comes.send(());
            let _ = held.lock().unwrap().recv();
        });
        thread::scope(|scope| {
            let lets_go = lets_go;
            let hangs = scope.spawn(|| service.change(&notes_with(&["late"])));
            has_come.recv().unwrap();
            core.wait_at_most(SHORT);
            assert_eq!(write(&mut core, "core").is_err(), is_held, "{at:?}");
            assert_eq!(notes(&folder).contains(&"late".to_owned()), !is_held);
            drop(lets_go);
            assert!(hangs.join().unwrap().is_ok());
        });
        write(&mut core, "after").unwrap();
        assert!(notes(&folder).contains(&"late".to_owned()));
    }
}

/// Whoever watches the service asks this of one that is silent. A reading and the look for the files are at the store too.
#[test]
fn a_service_is_at_the_store_during_each_call_that_can_wait_for_the_disk_and_not_after_it() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, PATIENCE);
    let place = service.whereabouts();
    let was_there = Arc::new(AtomicBool::new(false));
    for at in [At::TheCommit, At::TheFiles, At::TheReading] {
        let (seen, looks) = (Arc::clone(&was_there), place.clone());
        store.put_in(at, move || {
            seen.store(looks.is_the_store(), Ordering::Relaxed);
        });
    }
    assert!(!place.is_the_store());
    assert!(service.change(&notes_with(&["one"])).is_ok());
    assert!(was_there.swap(false, Ordering::Relaxed) && !place.is_the_store());
    let reads = service.read(|_| Ok::<_, StoreError>(place.is_the_store()));
    assert_eq!((reads, place.is_the_store()), (Ok(true), false));
    assert!(was_there.swap(false, Ordering::Relaxed));
    assert!(service.has_its_files());
    assert!(was_there.load(Ordering::Relaxed) && !place.is_the_store());
}
