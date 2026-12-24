//! Whose doing it was that the guard has ended a change of a service, and the pause after one that the disk held up.

use std::hint::spin_loop;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use super::super::guard::DoingOf;
use super::guard::{Refused, SHORT, endless, note, notes_with, patiently, refused, service};
use super::*;
use crate::journal::NotAppended;

const SECOND: Duration = Duration::from_secs(1);

/// The changes of the service itself that the guard has ended, and those that the disk held up.
fn trips(service: &ServiceWriter) -> [u64; 2] {
    let trips = service.trips();
    [trips.own(), trips.of_the_disk()]
}

/// Makes the disk take this time for each row that `service` stores.
fn disk_takes(service: &mut ServiceWriter, time: Duration) {
    service.inner().at_each_row(move || thread::sleep(time));
}

fn compute_for(time: Duration) {
    let wait = Wait::of(time);
    while !wait.left().is_zero() {
        spin_loop();
    }
}

/// How many changes of anybody have had the lock since this was last asked.
fn asked(store: &Store) -> u64 {
    store.take_lock_times().iter().map(|it| it.changes).sum()
}

/// Lets the disk hold up `count` changes of `service`, whatever pause it has, and says how long the one after each is.
fn held_up(service: &mut ServiceWriter, limit: Duration, count: u64) -> Vec<Option<u64>> {
    disk_takes(service, limit * 2);
    let [own, before] = trips(service);
    let pauses = (1..=count).map(|number| {
        service.pass_over_the_pause();
        // A reading in between does not use that up.
        assert!(service.read(|moment| notes_of(moment)).is_ok());
        let ended = service.change(&notes_with(&["held up"]));
        assert_eq!(ended, refused(StoreError::HeldTooLong(limit)));
        assert_eq!(trips(service), [own, before + number]);
        service.rests_for().map(|pause| pause.as_secs())
    });
    let pauses = pauses.collect();
    disk_takes(service, Duration::ZERO);
    pauses
}

#[test]
fn a_change_is_the_doing_of_a_service_that_was_computing_for_half_of_its_time_or_more() {
    let [ms, ns] = [Duration::from_millis, Duration::from_nanos];
    let limit = ms(2_000);
    for (held, before, now, expected) in [
        (limit, ms(0), ms(0), DoingOf::TheDisk),
        (limit, ms(0), ms(1_000) - ns(1), DoingOf::TheDisk),
        (limit, ms(0), ms(1_000), DoingOf::TheService),
        (limit, ms(0), limit, DoingOf::TheService),
        // Half of an odd number is no whole one.
        (limit + ns(1), ms(0), ms(1_000), DoingOf::TheDisk),
        // The two clocks do not go at exactly the same pace.
        (limit, ms(0), limit + ns(1), DoingOf::TheService),
        // What the thread did before says nothing of this change.
        (limit, ms(9_000), ms(9_999), DoingOf::TheDisk),
        (limit, ms(9_000), ms(10_000), DoingOf::TheService),
        // A disk that hangs for longer than the limit.
        (ms(60_000), ms(0), limit, DoingOf::TheDisk),
        (limit, ms(0), Duration::MAX, DoingOf::TheService),
        // Nobody knows what a clock says that went back.
        (limit, ms(5_000), ms(4_000), DoingOf::TheDisk),
    ] {
        let judged = DoingOf::a_change(held, [Some(before), Some(now)]);
        assert_eq!(judged, expected, "{held:?}, {before:?} to {now:?}");
    }
    // One reading says nothing, whichever it is.
    for computed in [[None, None], [None, Some(limit)], [Some(ms(0)), None]] {
        let judged = DoingOf::a_change(limit, computed);
        assert_eq!(judged, DoingOf::TheDisk, "{computed:?}");
    }
}

#[test]
fn a_statement_that_computes_past_the_guard_is_the_services_own_doing_and_needs_no_pause() {
    let wait = Wait::of(PATIENCE);
    // On a busy machine the thread may get less than half of the time, and then it is not the service's doing.
    loop {
        let folder = Folder::new();
        let store = Store::open(&folder.file()).unwrap();
        let mut service = service(&store, SHORT);
        let [endless, ..] = endless();
        let endless = Prepared::of(Some(endless), Vec::new()).unwrap();
        let ended = service.change(&endless);
        assert_eq!(ended, refused(StoreError::HeldTooLong(SHORT)));
        if trips(&service) == [1, 0] {
            assert_eq!(service.rests_for(), None);
            drop(store.take_lock_times());
            let _ = service.change(&notes_with(&["one"]));
            assert_eq!(asked(&store), 1);
            return;
        }
        assert_eq!(trips(&service), [0, 1]);
        assert!(!wait.left().is_zero(), "the machine is too busy");
    }
}

/// What its thread did before, and what the others do meanwhile, is not the work of this change.
#[test]
fn a_statement_that_waits_past_the_guard_is_the_disks_doing_however_much_is_computed_beside_it() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    disk_takes(&mut service, SHORT);
    compute_for(SHORT * 4);
    let is_over = AtomicBool::new(false);
    let ended = thread::scope(|scope| {
        scope.spawn(|| {
            while !is_over.load(Ordering::Relaxed) {
                spin_loop();
            }
        });
        let ended = service.change(&notes_with(&["one"]));
        is_over.store(true, Ordering::Relaxed);
        ended
    });
    assert_eq!(ended, refused(StoreError::HeldTooLong(SHORT)));
    assert_eq!(trips(&service), [0, 1]);
    assert_eq!(notes(&folder), [""; 0]);
}

/// It had computed for its whole limit, and then the disk took four times as long.
#[test]
fn what_a_change_computed_is_held_against_all_of_its_time_and_not_against_its_limit() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let service = service(&store, SHORT);
    let guard = service.guard();
    let ended = guard.during(|| {
        compute_for(SHORT);
        thread::sleep(SHORT * 4);
        guard.look()
    });
    assert_eq!(ended, Err(StoreError::HeldTooLong(SHORT)));
    assert_eq!(trips(&service), [0, 1]);
}

/// What follows on the end of a change can take long, and the guard may be asked again meanwhile.
#[test]
fn the_first_look_that_finds_the_time_over_says_whose_doing_it_was() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let service = service(&store, SHORT);
    let guard = service.guard();
    let ended = guard.during(|| {
        thread::sleep(SHORT);
        assert!(guard.look().is_err());
        compute_for(SHORT * 4);
        guard.look()
    });
    assert_eq!(ended, Err(StoreError::HeldTooLong(SHORT)));
    assert_eq!(trips(&service), [0, 1]);
}

#[test]
fn after_a_change_that_the_disk_held_up_the_store_is_left_alone_for_a_second_and_others_have_it() {
    let folder = Folder::new();
    let (store, mut core) = open(&folder);
    let mut service = service(&store, SHORT);
    let began = Instant::now();
    assert_eq!(held_up(&mut service, SHORT, 1), [Some(1)]);
    // The disk is quick again, and nobody has told the service.
    let change = notes_with(&["one"]);
    let too_long: Result<Done, Refused> = refused(StoreError::HeldTooLong(SHORT));
    drop(store.take_lock_times());
    write(&mut core, "core").unwrap();
    let read = service.read(|moment| notes_of(moment));
    assert_eq!(read, Ok(vec!["core".to_owned()]));
    wait_until("it goes on", || {
        let done = service.change(&change);
        assert!(done.is_ok() || done == too_long, "{done:?}");
        done.is_ok()
    });
    assert!(began.elapsed() >= SECOND + SHORT * 2);
    // It was asked for the change of the core and for each try, and never in between.
    let [own, of_the_disk] = trips(&service);
    assert_eq!(asked(&store), 1 + own + of_the_disk);
    assert_eq!(notes(&folder), ["core", "one"]);
}

#[test]
fn each_change_that_the_disk_holds_up_doubles_the_pause_up_to_a_minute_until_one_is_stored() {
    const LIMIT: Duration = Duration::from_millis(10);
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, LIMIT);
    let once = Prepared::of(
        Some(Statement::new(
            "INSERT INTO base_note (number, words) VALUES (1, 'once') ON CONFLICT DO NOTHING",
            Vec::new(),
        )),
        Vec::new(),
    );
    let once = once.unwrap();
    let doubles = [1, 2, 4, 8, 16, 32, 60, 60].map(Some);
    assert_eq!(held_up(&mut service, LIMIT, 8), doubles);
    // The second one finds that it is there already, which the store has to answer as well.
    for expected in [Done::Stored(None), Done::AlreadyThere] {
        assert_eq!(patiently(&mut service, &once).0, Ok(expected));
        assert_eq!(service.rests_for(), None);
        // From the beginning.
        assert_eq!(held_up(&mut service, LIMIT, 3), doubles[..3]);
    }
    assert_eq!(notes(&folder), ["once"]);
}

/// A store that is busy or a statement that is wrong says nothing of the disk, and neither try has held the store.
#[test]
fn another_error_neither_ends_the_pause_nor_makes_it_longer() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let mut service = service(&store, SHORT);
    service.wait_at_most(SHORT);
    // The pause is far longer than this test, and could be longer still.
    assert_eq!(held_up(&mut service, SHORT, 6).last(), Some(&Some(32)));
    let too_long: Result<Done, Refused> = refused(StoreError::HeldTooLong(SHORT));
    let process = other(&folder, "BEGIN IMMEDIATE");
    let busy: fn(&StoreError) -> bool = |error| *error == StoreError::Busy;
    let by_the_table: fn(&StoreError) -> bool = |error| matches!(error, StoreError::Sqlite(_));
    let refused_note = Prepared::of(None, vec![Step::Run(note(""))]).unwrap();
    let change = notes_with(&["one"]);
    let wait = Wait::of(PATIENCE);
    for (change, is_expected) in [(&change, busy), (&refused_note, by_the_table)] {
        let failed = loop {
            let before = (trips(&service), service.rests_for());
            service.pass_over_the_pause();
            let failed = service.change(change);
            if trips(&service) == before.0 {
                assert_eq!(service.rests_for(), before.1);
                break failed;
            }
            assert!(!wait.left().is_zero(), "the machine is too slow");
        };
        let Err(ChangeError::NotStored(NotAppended::Store(error))) = failed else {
            panic!("{failed:?}")
        };
        assert!(is_expected(&error), "{error:?}");
        // The pause was passed over for that one alone.
        drop(store.take_lock_times());
        assert_eq!(service.change(change), too_long);
        assert_eq!(asked(&store), 0);
        let _ = process.execute_batch("ROLLBACK");
    }
    assert_eq!(
        patiently(&mut service, &change).0,
        Ok(Done::Stored(Some(1)))
    );
}
