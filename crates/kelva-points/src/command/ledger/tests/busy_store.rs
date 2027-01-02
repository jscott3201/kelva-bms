//! A store in which somebody else writes for too long, and a call that panics. The disk did not fail.

use std::time::Instant;

use kelva_base::store::COMMAND_LIMIT;

use super::*;
use crate::command::ledger::disk::LONGEST_WAIT;

/// Another process that keeps the lock of SQLite until it is told.
fn lock(folder: &Folder) -> Connection {
    let other = Connection::open(folder.file()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    other
}

const BUSY: Result<(), ChangeError<StoreError>> = Err(ChangeError::NotStored(StoreError::Busy));

/// Else nobody would know whether a claim is stored that waited for its turn in vain.
#[test]
fn a_change_of_the_ledger_waits_for_its_turn_for_less_than_anybody_waits_for_the_call() {
    assert!(COMMAND_LIMIT + Duration::from_millis(100) < LONGEST_WAIT);
}

#[tokio::test(start_paused = true)]
async fn a_claim_that_finds_the_store_busy_is_not_stored_and_the_next_one_is_tried_at_once() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let view = ledger.view();
    let lock = lock(&folder);
    assert_eq!(ledger.commit(vec![claim(1, 1)]).await, BUSY);
    assert_eq!(view.storage_error(), Some(StoreError::Busy));
    assert_eq!((ledger.paused_until, ledger.pause), (None, FIRST_PAUSE));
    // The same again. No time has passed on the clock of the node, so a pause would keep it from the disk.
    assert_eq!(ledger.commit(vec![claim(2, 2)]).await, BUSY);
    lock.execute_batch("ROLLBACK").unwrap();
    ledger.commit(vec![claim(3, 3)]).await.unwrap();
    assert_eq!(view.storage_error(), None);
    for (number, is_there) in [(1, false), (2, false), (3, true)] {
        let found = look_up(&ledger, claim(number, number).id).unwrap();
        assert_eq!(found.is_some(), is_there, "{number}");
    }
}

/// Eight writes that end together would wait for 6 s, one after another, before the last is let go.
#[tokio::test(start_paused = true)]
async fn an_end_waits_once_for_a_busy_store_and_the_next_ones_do_not() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let claims: Vec<_> = (1..=9).map(|number| claim(number, number)).collect();
    ledger.commit(claims.clone()).await.unwrap();
    let lock = lock(&folder);
    let ends = |number: usize| vec![over(claims[number].clone())];
    let began = Instant::now();
    ledger.record(ends(0)).await;
    let one = began.elapsed();
    // SQLite waits for whole milliseconds, so it can be a part of one less than the limit.
    assert!(one > COMMAND_LIMIT / 2, "{one:?}");
    for number in 1..9 {
        ledger.record(ends(number)).await;
    }
    let all = began.elapsed();
    assert!(all < one + COMMAND_LIMIT, "{all:?} after {one:?}");
    // They show, and they are stored a second later without anybody asking for more.
    assert_eq!(ledger.view().open_claims(), []);
    assert_eq!(ledger.view().unrecorded_claims().len(), 9);
    lock.execute_batch("ROLLBACK").unwrap();
    folder.1.advance(REST - Duration::from_millis(1));
    ledger.retry().await;
    assert_eq!(ledger.view().unrecorded_claims().len(), 9);
    folder.1.advance(Duration::from_millis(1));
    ledger.retry().await;
    assert_eq!(ledger.view().unrecorded_claims(), []);
    assert_eq!(ledger.view().storage_error(), None);
}

/// The disk had failed for a long time, and is asked again after the pause. That the store is busy then says nothing of
/// the disk.
#[tokio::test(start_paused = true)]
async fn a_busy_store_leaves_the_pause_after_the_next_failure_as_long_as_it_was() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let away = folder.0.join("away");
    fs::rename(folder.file(), &away).unwrap();
    ledger.record(vec![over(claim(1, 1))]).await;
    fs::rename(&away, folder.file()).unwrap();
    folder.1.advance(FIRST_PAUSE);
    let lock = lock(&folder);
    ledger.retry().await;
    assert_eq!(ledger.view().storage_error(), Some(StoreError::Busy));
    assert_eq!(ledger.pause, 2 * FIRST_PAUSE);
    drop(lock);
    folder.1.advance(REST);
    ledger.retry().await;
    assert_eq!((ledger.pause, ledger.rests_until), (FIRST_PAUSE, None));
}

#[tokio::test(start_paused = true)]
async fn after_a_panic_in_a_call_the_next_claim_after_the_pause_is_stored() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    ledger.commit(vec![claim(1, 1)]).await.unwrap();
    // In the middle of a change, as a defect of `put` would be.
    let done = ledger.disk.call(|writer| {
        let stored = writer.change(|change| -> Result<(), StoreError> {
            put(change, &BTreeMap::from([(claim(2, 2).id, claim(2, 2))]))?;
            panic!("a defect");
        });
        Done::Stored(stored.map(|()| BTreeMap::new()))
    });
    let done = done.await.unwrap();
    assert!(matches!(done, Done::Failed), "{done:?}");
    ledger.take(done);
    let view = ledger.view();
    assert_eq!(view.storage_error(), Some(disk::failed()));
    let refused = ledger.commit(vec![claim(3, 3)]).await;
    assert_eq!(refused, Err(ChangeError::NotStored(disk::failed())));
    folder.1.advance(FIRST_PAUSE);
    ledger.commit(vec![claim(3, 3)]).await.unwrap();
    assert_eq!(view.storage_error(), None);
    assert_eq!(look_up(&ledger, claim(2, 2).id), Ok(None));
    assert_eq!(
        look_up(&ledger, claim(3, 3).id).unwrap().unwrap().id,
        claim(3, 3).id
    );
    // The turn of the one that panicked is free for the other crates too.
    let mut service = folder.store().writer(&[]).unwrap();
    assert_eq!(service.change(|_| Ok::<_, StoreError>(())), Ok(()));
}

/// Some seconds of waiting are left over from a time when no end was due.
#[tokio::test(start_paused = true)]
async fn an_end_is_stored_first_unless_the_ends_that_are_due_have_waited_for_a_second() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let claims: Vec<_> = (1..=3).map(|number| claim(number, number)).collect();
    ledger.commit(claims.clone()).await.unwrap();
    let unrecorded = |ledger: &Ledger| ledger.view().unrecorded_claims().len();
    ledger.waited = 5 * REST;
    ledger.no_end_waits();
    for (number, waited, is_left) in [
        (0, REST - Duration::from_nanos(1), false),
        (1, Duration::from_nanos(1), true),
    ] {
        ledger.waited += waited;
        ledger.ends_wait();
        assert_eq!(ledger.rests(), is_left);
        ledger.record(vec![over(claims[number].clone())]).await;
        assert_eq!(unrecorded(&ledger), usize::from(is_left), "{number}");
    }
    // It is no error, and a new claim is stored all the same, with what is left.
    assert_eq!(ledger.view().storage_error(), None);
    ledger.commit(vec![claim(4, 4)]).await.unwrap();
    assert_eq!((unrecorded(&ledger), ledger.rests()), (0, false));
    // The next ends have a second of their own. Nobody has to ask for what is left after a rest.
    ledger.ends_wait();
    assert!(!ledger.rests());
    ledger.waited = REST;
    ledger.ends_wait();
    ledger.record(vec![over(claims[2].clone())]).await;
    folder.1.advance(REST - Duration::from_nanos(1));
    ledger.retry().await;
    assert_eq!(unrecorded(&ledger), 1);
    folder.1.advance(Duration::from_nanos(1));
    ledger.retry().await;
    assert_eq!(unrecorded(&ledger), 0);
}

#[tokio::test(start_paused = true)]
async fn quick_calls_bring_no_rest_however_many_there_are_and_long_ones_do_after_a_second() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    for (takes, until_rest) in [(QUICK, None), (QUICK + Duration::from_nanos(1), Some(10))] {
        let mut calls = 0;
        while !ledger.rests() && calls < 100 {
            let clock = folder.1.clone();
            let call = ledger.call(move |_| {
                clock.advance(takes);
                Done::Looked(true)
            });
            call.await.unwrap();
            ledger.ends_wait();
            calls += 1;
        }
        assert_eq!(ledger.rests().then_some(calls), until_rest, "{takes:?}");
    }
}
