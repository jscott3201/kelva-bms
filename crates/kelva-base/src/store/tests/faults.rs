//! What a test of a crate above puts into the changes of a service, and that each place is where it says.

use std::sync::mpsc::channel;

use super::super::faults::At;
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
