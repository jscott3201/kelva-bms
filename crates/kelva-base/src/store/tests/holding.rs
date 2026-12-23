//! Who has the lock, for how long, and what is told of it.

use std::sync::mpsc;

use super::guard::{SHORT, endless, notes_with, patiently, service};
use super::*;

const A_TABLE_OF_THE_MODEL: Shape = Shape {
    name: "model_note",
    table: "CREATE TABLE model_note (words TEXT) STRICT",
    indexes: &[],
};

const NEVER: Duration = Duration::from_secs(1_000_000);

/// From now on a change is long when it holds the lock for more than this.
fn long_is(store: &Store, long: Duration) {
    store.0.queue.holding().long = long;
}

/// How often each was told.
fn told(store: &Store) -> Vec<(Option<&'static str>, u64)> {
    let holds = store.long_holds().into_iter();
    holds.map(|hold| (hold.by, hold.told)).collect()
}

/// Those of them that are a crate of the node. When every hold is long, so is the moment in which SQLite gives the lock.
fn told_of_crates(store: &Store) -> Vec<(Option<&'static str>, u64)> {
    let mut told = told(store);
    told.retain(|(by, _)| by.is_some());
    told
}

fn opened() -> (Folder, Store, Writer, Writer) {
    let folder = Folder::new();
    let (store, base) = open(&folder);
    let model = store.writer(&[A_TABLE_OF_THE_MODEL, NOTES]).unwrap();
    drop(store.take_lock_times());
    (folder, store, base, model)
}

/// Runs `meanwhile` while a change of `writer` holds the lock.
fn while_it_holds(store: &Store, writer: &mut Writer, meanwhile: impl FnOnce()) {
    thread::scope(|scope| {
        // In here, so that the change ends too when `meanwhile` fails.
        let (goes, may_go) = mpsc::channel();
        let holds = scope.spawn(move || {
            writer.change(|transaction| {
                may_go.recv().unwrap();
                insert(transaction, "held")
            })
        });
        wait_until("it holds the lock", || {
            store.holder().is_some_and(|holder| holder.by.is_some())
        });
        meanwhile();
        goes.send(()).unwrap();
        // It ran to its end all the same.
        assert_eq!(holds.join().unwrap(), Ok(()));
    });
}

#[test]
fn a_crate_is_named_by_the_first_of_its_tables_that_is_not_of_the_base() {
    let crate_of = super::super::holding::crate_of;
    assert_eq!(crate_of(&[A_TABLE_OF_THE_MODEL]), "model");
    assert_eq!(crate_of(&[NOTES, A_TABLE_OF_THE_MODEL, LETTERS]), "model");
    assert_eq!(crate_of(&[NOTES, LETTERS]), "base");
    assert_eq!(crate_of(&[]), "base");
}

#[test]
fn a_change_of_the_core_that_holds_the_lock_for_long_is_told_once_until_one_is_quick_again() {
    let (_folder, store, mut base, mut model) = opened();
    for (long, expected) in [
        (NEVER, vec![]),
        (Duration::ZERO, vec![(Some("model"), 1)]),
        (Duration::ZERO, vec![(Some("model"), 1)]),
        (NEVER, vec![(Some("model"), 1)]),
        (Duration::ZERO, vec![(Some("model"), 2)]),
    ] {
        long_is(&store, long);
        assert_eq!(write(&mut model, "one"), Ok(()));
        // Which the one of another crate does not change.
        long_is(&store, NEVER);
        assert_eq!(write(&mut base, "one"), Ok(()));
        assert_eq!(told_of_crates(&store), expected);
    }
}

#[test]
fn a_change_that_is_refused_as_busy_tells_who_holds_the_lock_once_and_its_end_does_not_again() {
    let (_folder, store, mut base, mut model) = opened();
    base.wait_at_most(Duration::from_millis(5));
    let busy = Err(ChangeError::NotStored(StoreError::Busy));
    while_it_holds(&store, &mut model, || {
        // A command is refused long before it is long, and that alone is nothing to tell.
        assert_eq!(write(&mut base, "one"), busy);
        assert_eq!(told(&store), []);
        let holder = store.holder().unwrap();
        assert_eq!(holder.by, Some("model"));
        assert!(holder.lasts >= Duration::from_millis(5));
        long_is(&store, Duration::from_millis(5));
        for _ in 0..3 {
            assert_eq!(write(&mut base, "one"), busy);
            assert_eq!(told(&store), [(Some("model"), 1)]);
        }
        assert!(store.long_holds()[0].lasted > Duration::from_millis(5));
    });
    assert_eq!(told(&store), [(Some("model"), 1)]);
    assert_eq!(store.holder(), None);
}

/// A slow disk takes its time over the last step of a service, which is not the fault of the service.
#[test]
fn a_slow_commit_of_a_service_is_told_and_counts_in_the_time_of_its_crate() {
    let (_folder, store, _base, _model) = opened();
    let mut service = service(&store, PATIENCE);
    drop(store.take_lock_times());
    store
        .0
        .checkpointer
        .seams
        .at_a_commit(|| thread::sleep(SHORT));
    long_is(&store, SHORT);
    let change = notes_with(&["one"]);
    assert!(service.change(&change).is_ok());
    assert_eq!(told(&store), [(Some("base"), 1)]);
    store.0.checkpointer.seams.at_a_commit(|| ());
    assert!(service.change(&change).is_ok());

    let times = store.take_lock_times();
    assert_eq!(times.len(), 1);
    assert_eq!((times[0].by, times[0].changes), ("base", 2));
    assert!(times[0].longest >= SHORT);
    assert!(times[0].mean >= SHORT / 2 && times[0].mean < times[0].longest);
    assert_eq!(store.take_lock_times(), []);
}

#[test]
fn a_change_that_the_guard_has_ended_is_not_told() {
    let (_folder, store, _base, _model) = opened();
    let mut service = service(&store, SHORT);
    long_is(&store, Duration::ZERO);
    let [endless, ..] = endless();
    let endless = Prepared::of(Some(endless), Vec::new()).unwrap();
    assert!(service.change(&endless).is_err());
    assert_eq!(told_of_crates(&store), []);
    // Its time counts all the same.
    assert!(store.take_lock_times()[0].longest >= SHORT);
    // The next one is not taken for that one.
    assert!(patiently(&mut service, &notes_with(&["one"])).0.is_ok());
    assert_eq!(told_of_crates(&store), [(Some("base"), 1)]);
}

#[test]
fn a_wait_for_another_process_names_nobody() {
    let (folder, store, mut base, mut model) = opened();
    let wait = Duration::from_millis(20);
    base.wait_at_most(wait);
    let process = other(&folder, "BEGIN IMMEDIATE");
    let busy = Err(ChangeError::NotStored(StoreError::Busy));
    assert_eq!(write(&mut base, "one"), busy);
    assert_eq!(told(&store), []);
    long_is(&store, wait / 2);
    assert_eq!(write(&mut base, "one"), busy);
    assert_eq!(told(&store), [(None, 1)]);
    // The one that waits behind another change says the same of it.
    thread::scope(|scope| {
        let waits = scope.spawn(|| write(&mut model, "two"));
        wait_until("its turn", || store.holder().is_some());
        assert_eq!(store.holder().unwrap().by, None);
        assert_eq!(write(&mut base, "one"), busy);
        drop(process);
        assert_eq!(waits.join().unwrap(), Ok(()));
    });
    assert_eq!(told(&store).first(), Some(&(None, 1)));
    // Nobody has waited here, so the next wait is told again.
    long_is(&store, NEVER);
    assert_eq!(write(&mut base, "three"), Ok(()));
    long_is(&store, wait / 2);
    let process = other(&folder, "BEGIN IMMEDIATE");
    assert_eq!(write(&mut base, "one"), busy);
    assert_eq!(told(&store).first(), Some(&(None, 2)));
    drop(process);
}

/// The disk can fail while a change asks for the lock, however long that takes. Then nobody else has it.
#[test]
fn an_error_of_the_disk_is_not_taken_for_another_process() {
    let holding = &mut super::super::holding::Holding::default();
    holding.long = Duration::ZERO;
    for (error, expected) in [
        (Some(StoreError::Sqlite("disk I/O error".to_owned())), 0),
        (Some(StoreError::Busy), 1),
        (None, 1),
    ] {
        holding.begins("model");
        thread::sleep(Duration::from_millis(1));
        holding.has_asked(error.as_ref());
        assert_eq!(holding.long_ones().len(), expected, "{error:?}");
        assert_eq!(holding.holder().unwrap().by.is_some(), error.is_none());
        holding.ends();
        assert_eq!(holding.holder(), None);
    }
    assert_eq!(holding.take_times().len(), 1);
}
