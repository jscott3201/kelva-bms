//! Who has the lock, for how long, and what is told of it.

use std::sync::mpsc;

use super::guard::{SHORT, endless, notes_with, patiently, service};
use super::*;

const A_TABLE_OF_THE_MODEL: Shape = Shape {
    name: "model_note",
    table: "CREATE TABLE model_note (words TEXT) STRICT",
    indexes: &[],
};

const A_TABLE_OF_THE_FAULTS: Shape = Shape {
    name: "faults_note",
    ..A_TABLE_OF_THE_MODEL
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
fn a_crate_is_named_by_its_tables_that_are_not_of_the_base_and_the_node_by_those_of_two_crates() {
    let crate_of = super::super::holding::crate_of;
    assert_eq!(crate_of(&[A_TABLE_OF_THE_MODEL]), "model");
    assert_eq!(crate_of(&[NOTES, A_TABLE_OF_THE_MODEL, LETTERS]), "model");
    assert_eq!(crate_of(&[NOTES, LETTERS]), "base");
    let of_two = [NOTES, A_TABLE_OF_THE_MODEL, A_TABLE_OF_THE_FAULTS];
    assert_eq!(crate_of(&of_two), "node");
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

/// The second change is refused while the first is young, and that does not say that the first is quick.
#[test]
fn a_refusal_early_in_a_slow_change_does_not_make_the_slow_ones_told_again() {
    let (_folder, store, mut base, mut model) = opened();
    base.wait_at_most(Duration::from_millis(5));
    for _ in 0..3 {
        while_it_holds(&store, &mut model, || {
            for long in [NEVER, Duration::from_millis(5)] {
                long_is(&store, long);
                assert!(write(&mut base, "one").is_err());
            }
        });
        assert_eq!(told(&store), [(Some("model"), 1)]);
    }
}

#[test]
fn a_change_that_does_not_get_the_lock_has_not_held_it() {
    let (folder, store, mut base, _model) = opened();
    base.wait_at_most(Duration::from_millis(5));
    let before = store.lock_times();
    let process = other(&folder, "BEGIN IMMEDIATE");
    assert!(write(&mut base, "one").is_err());
    assert_eq!(store.lock_times(), before);
    drop(process);
    assert_eq!(write(&mut base, "one"), Ok(()));
    assert_eq!(store.lock_times()[0].changes, before[0].changes + 1);
}

/// The figure of the design is 50 ms, and one that takes just as long keeps to it.
#[test]
fn the_changes_of_a_crate_that_hold_the_lock_for_more_than_50_ms_are_counted_beside_all_of_them() {
    let us = Duration::from_micros;
    let mut times = super::super::holding::Times::default();
    for (lasted, over_the_bound, longest) in [
        (3_000, 0, 3_000),
        (50_000, 0, 50_000),
        (50_001, 1, 50_001),
        (3_000_000, 2, 3_000_000),
        (1_999, 2, 3_000_000),
    ] {
        times.add(us(lasted));
        let said = times.of("model");
        assert_eq!(
            (said.over_the_bound, said.longest),
            (over_the_bound, us(longest))
        );
    }
    let said = times.of("model");
    assert_eq!(
        (said.by, said.changes, said.mean),
        ("model", 5, us(621_000))
    );
}

/// The design has both figures, and the guide tells people the second.
#[test]
fn a_service_may_hold_the_lock_for_two_seconds_and_a_longer_hold_of_anybody_is_told() {
    let (_folder, store, _base, _model) = opened();
    let two_seconds = Duration::from_secs(2);
    assert_eq!(SERVICE_LIMIT, two_seconds);
    assert_eq!(store.0.queue.holding().long, two_seconds);
}

/// A slow disk takes its time over the last step of a service, which is not the fault of the service.
#[test]
fn a_slow_commit_of_a_service_is_told_and_counts_in_the_time_of_its_crate() {
    let (_folder, store, _base, _model) = opened();
    let mut service = service(&store, PATIENCE);
    let before = store.lock_times();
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

    let times = store.lock_times();
    assert_eq!(
        (times[0].by, times[0].changes),
        ("base", before[0].changes + 2)
    );
    assert!(times[0].longest >= SHORT && times[0].mean < times[0].longest);
    // That of the other crate has not changed, and to ask changes nothing.
    assert_eq!(times[1..], before[1..]);
    assert_eq!(store.lock_times(), times);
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
    assert!(store.lock_times()[0].longest >= SHORT);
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
    assert_eq!(holding.times().len(), 1);
}
