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

#[tokio::test]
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
        let found = view.claim(claim(number, number).id).unwrap();
        assert_eq!(found.is_some(), is_there, "{number}");
    }
}

/// Eight writes that end together would wait for 6 s, one after another, before the last is let go.
#[tokio::test]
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
#[tokio::test]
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

#[tokio::test]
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
    assert_eq!(view.claim(claim(2, 2).id), Ok(None));
    assert_eq!(
        view.claim(claim(3, 3).id).unwrap().unwrap().id,
        claim(3, 3).id
    );
    // The turn of the one that panicked is free for the other crates too.
    let mut service = folder.store().writer(&[]).unwrap();
    assert_eq!(service.change(|_| Ok::<_, StoreError>(())), Ok(()));
}
