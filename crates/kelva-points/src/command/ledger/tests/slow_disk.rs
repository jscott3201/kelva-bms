//! A disk that takes long or never answers, on the real clock.

use std::pin::pin;
use std::sync::mpsc;
use std::time::Instant;

use kelva_base::clock::Clock;
use tokio::runtime::{Builder, Runtime};
use tokio::select;
use tokio::time::{advance, pause, resume, sleep};

use super::*;
use crate::command::ledger::disk::{LONGEST_WAIT, TAKES_LONGER};

/// What works again does so within this time, also on a busy machine.
const SOON: Duration = Duration::from_secs(20);

/// A runtime that waits for no thread when it goes: one of them never ends.
fn on_the_real_clock() -> Runtime {
    Builder::new_current_thread().enable_time().build().unwrap()
}

fn opened(folder: &Folder) -> Ledger {
    let opened = Ledger::open(&folder.store(), Clock::system(), Heartbeat::default());
    opened.unwrap().0
}

/// Keeps the connection of `ledger` busy until something comes, as a disk does that does not answer.
async fn hang(ledger: &mut Ledger) -> mpsc::Sender<()> {
    let (end, ended) = mpsc::channel();
    let began = Instant::now();
    let done = ledger.disk.call(move |writer| {
        let _ = ended.recv();
        Done::Looked(writer.has_its_files())
    });
    assert!(done.await.is_none());
    ledger.is_late();
    assert!(
        began.elapsed() < Duration::from_millis(1900),
        "{:?}",
        began.elapsed()
    );
    end
}

/// A turn of the path can make several tries, one after the other. Each may take a second, so each marks when it is over,
/// also when it was given up.
#[test]
fn each_try_at_the_disk_marks_when_it_is_over() {
    const SECOND: Duration = Duration::from_secs(1);
    on_the_real_clock().block_on(async {
        let folder = Folder::new();
        let mut ledger = opened(&folder);
        // However long a call takes on a busy machine, none is given up but the last.
        pause();
        let mut pulse = ledger.heartbeat.pulse();
        let mut has_marked = || pulse.look(SECOND).is_zero();
        assert!(!has_marked());
        ledger.commit(vec![claim(1, 1)]).await.unwrap();
        assert!(has_marked());
        ledger.by_key(&claim(3, 3).key.unwrap()).await.unwrap();
        assert!(has_marked());
        ledger.record(vec![over(claim(1, 1))]).await;
        assert!(has_marked());

        resume();
        let (end, ended) = mpsc::channel::<()>();
        let given_up = ledger.call(move |_| {
            let _ = ended.recv();
            Done::Failed
        });
        assert!(given_up.await.is_none());
        assert!(has_marked());
        // Nobody asks the disk while that one is out.
        ledger.record(vec![over(claim(1, 1))]).await;
        assert!(!has_marked());
        drop(end);
    });
}

#[test]
fn while_a_call_does_not_come_back_nothing_waits_for_it_and_no_claim_is_made() {
    let runtime = on_the_real_clock();
    runtime.block_on(async {
        let folder = Folder::new();
        let mut ledger = opened(&folder);
        ledger.commit(vec![claim(1, 1)]).await.unwrap();
        let view = ledger.view();
        let end = hang(&mut ledger).await;

        let began = Instant::now();
        for _ in 0..50 {
            ledger.record(vec![over(claim(1, 1))]).await;
            ledger.retry().await;
        }
        let refused = ledger.commit(vec![claim(2, 2)]).await;
        assert_eq!(refused, Err(ChangeError::NotStored(disk::no_answer())));
        let error = Err(LedgerError::Store(disk::no_answer()));
        assert_eq!(ledger.by_key(&claim(3, 3).key.unwrap()).await, error);
        let took = began.elapsed();
        assert!(took < Duration::from_millis(500), "{took:?}");
        assert_eq!(view.storage_error(), Some(disk::no_answer()));
        assert!(!view.shown(claim(1, 1).id).unwrap().is_recorded);

        // It comes back after all, and what was kept is stored.
        end.send(()).unwrap();
        let back = Instant::now();
        while view.storage_error().is_some() || view.shown(claim(1, 1).id).is_some() {
            assert!(back.elapsed() < SOON);
            sleep(Duration::from_millis(5)).await;
            ledger.retry().await;
        }
        assert_eq!(
            look_up(&ledger, claim(1, 1).id),
            Ok(Some(over(claim(1, 1))))
        );
        assert_eq!(look_up(&ledger, claim(2, 2).id), Ok(None));
        ledger.commit(vec![claim(2, 2)]).await.unwrap();
        // This one never does.
        std::mem::forget(hang(&mut ledger).await);
    });
    runtime.shutdown_background();
}

/// The claim turns up on the disk after somebody was told that nobody knows. It was never sent.
#[test]
fn a_claim_that_comes_to_the_disk_too_late_is_put_right_there() {
    let runtime = on_the_real_clock();
    runtime.block_on(async {
        let folder = Folder::new();
        let mut ledger = opened(&folder);
        let first = claim(1, 1);
        ledger.commit(vec![first.clone()]).await.unwrap();
        let other = Connection::open(folder.file()).unwrap();
        let replaced = Claim {
            state: ClaimState::Over(EndCause::Replaced),
            over_at: Some(UNIX_EPOCH),
            ..first.clone()
        };
        let later = claim(2, 1);
        // What `commit` does, with a disk that does not answer in the middle of the change.
        let (goes_on, waits) = mpsc::channel::<()>();
        let claims = [later.clone(), replaced].map(|claim| (claim.id, claim));
        let claims = BTreeMap::from(claims);
        let store = move |writer: &mut StoreWriter| {
            let stored = writer.change(|change| {
                let _ = waits.recv();
                put(change, &claims)
            });
            Done::Stored(stored.map(|()| claims))
        };
        assert!(ledger.disk.call(store).await.is_none());
        ledger.is_late();

        // This is what became of it: it was not made, and the first is in force as before.
        let not_made = Claim {
            key: None,
            ..over(later.clone())
        };
        ledger.record(vec![first.clone(), not_made.clone()]).await;
        assert_eq!(ledger.view().open_claims().len(), 1);
        goes_on.send(()).unwrap();
        // The change that was under way is done now.
        let free = Instant::now();
        while !matches!(&ledger.disk, Disk::Out(call) if call.is_finished()) {
            assert!(free.elapsed() < SOON);
            sleep(Duration::from_millis(5)).await;
        }
        let states = "SELECT state FROM points_claim ORDER BY sequence";
        let states = || -> Vec<String> {
            let mut rows = other.prepare(states).unwrap();
            let rows = rows.query_map([], |row| row.get(0)).unwrap();
            rows.map(Result::unwrap).collect()
        };
        assert_eq!(states(), ["over", "pending"]);
        // Nothing of that is shown as if it were so.
        ledger.take_up().await;
        assert!(!ledger.view().shown(first.id).unwrap().is_recorded);
        assert_eq!(ledger.view().storage_error(), None);
        ledger.retry().await;
        assert_eq!(states(), ["pending", "over"]);
        assert!(ledger.view().shown(first.id).unwrap().is_recorded);
        assert_eq!(look_up(&ledger, later.id), Ok(Some(not_made)));
    });
}

#[tokio::test(start_paused = true)]
async fn each_pause_begins_at_the_end_of_the_try_and_is_twice_the_one_before() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let away = folder.0.join("away");
    fs::rename(folder.file(), &away).unwrap();
    ledger.record(vec![over(claim(1, 1))]).await;
    for seconds in [1, 2, 4, 8, 16, 32, 60, 60, 60] {
        let pause = Duration::from_secs(seconds);
        let until = folder.1.clock().now().monotonic().saturating_add(pause);
        assert_eq!(ledger.paused_until, Some(until));
        // Nothing is tried in the pause, also not for a new claim.
        folder.1.advance(pause - Duration::from_millis(1));
        ledger.retry().await;
        let refused = ledger.commit(vec![claim(2, 2)]).await;
        assert_eq!(refused, Err(ChangeError::NotStored(StoreError::Gone)));
        assert_eq!(ledger.paused_until, Some(until));
        folder.1.advance(Duration::from_millis(1));
        ledger.retry().await;
    }
    // The first success ends it.
    fs::rename(&away, folder.file()).unwrap();
    folder.1.advance(LONGEST_PAUSE);
    ledger.retry().await;
    assert_eq!((ledger.paused_until, ledger.pause), (None, FIRST_PAUSE));
    ledger.commit(vec![claim(2, 2)]).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_file_that_goes_while_nothing_happens_is_noticed() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let view = ledger.view();
    let away = folder.0.join("away");
    fs::rename(folder.file(), &away).unwrap();
    for _ in 0..60 {
        ledger.retry().await;
        folder.1.advance(Duration::from_secs(1));
    }
    assert_eq!(view.storage_error(), Some(StoreError::Gone));
    fs::rename(&away, folder.file()).unwrap();
    for _ in 0..62 {
        ledger.retry().await;
        folder.1.advance(Duration::from_secs(1));
    }
    assert_eq!(view.storage_error(), None);
}

/// What `asks` wants of the store comes in time, also on a busy machine: no second goes by while the call runs.
async fn is_in_time<T>(asks: impl Future<Output = T>) -> T {
    pause();
    let came = asks.await;
    resume();
    came
}

/// What `asks` wants of the store is given up, and is done all the same. Its second goes by at once, so that the call does
/// not come in time on a busy machine.
async fn is_given_up(asks: impl Future<Output = ()>) {
    let mut asks = pin!(TAKES_LONGER.scope(Duration::from_millis(1500), asks));
    pause();
    select! {
        // This makes the call, before the clock goes on.
        biased;
        () = &mut asks => {}
        () = advance(LONGEST_WAIT * 2) => asks.await,
    }
    resume();
}

/// The ends that are due have waited for a slow store for their second. Gives until when it rests.
fn rests_from_now(ledger: &mut Ledger) -> Option<MonotonicTime> {
    ledger.waited = REST;
    ledger.ends_wait();
    assert!(ledger.rests());
    ledger.rests_until
}

/// Waits until a call that was given up has ended. The ledger does not know of that yet.
async fn is_back(ledger: &Ledger) {
    let began = Instant::now();
    while matches!(&ledger.disk, Disk::Out(call) if !call.is_finished()) {
        assert!(began.elapsed() < SOON);
        sleep(Duration::from_millis(5)).await;
    }
}

/// Else the next end would wait for the store for a second of its own.
#[tokio::test]
async fn a_change_or_a_look_that_comes_back_late_leaves_the_rest_as_long_as_it_was() {
    for is_look in [false, true] {
        let folder = Folder::new();
        let (mut ledger, _) = open(&folder);
        let view = ledger.view();
        let claims = vec![claim(1, 1), claim(2, 2)];
        is_in_time(ledger.commit(claims)).await.unwrap();
        if is_look {
            folder.1.advance(LOOK_AGAIN);
            is_given_up(ledger.retry()).await;
        } else {
            is_given_up(ledger.record(vec![over(claim(1, 1))])).await;
        }
        assert_eq!(view.storage_error(), Some(disk::no_answer()));
        let until = rests_from_now(&mut ledger);
        is_back(&ledger).await;

        folder.1.advance(REST - Duration::from_nanos(1));
        // A call that it made now would be out after this.
        is_given_up(ledger.record(vec![over(claim(2, 2))])).await;
        assert!(ledger.disk.is_free(), "the end waited, look: {is_look}");
        assert_eq!(ledger.rests_until, until, "look: {is_look}");
        // The disk works, and what was late is on it.
        assert_eq!(view.storage_error(), None);
        let unrecorded = view.unrecorded_claims().into_iter();
        let unrecorded: Vec<_> = unrecorded.map(|claim| claim.id).collect();
        assert_eq!(unrecorded, [claim(2, 2).id]);

        folder.1.advance(Duration::from_nanos(1));
        is_in_time(ledger.retry()).await;
        assert_eq!(view.unrecorded_claims(), []);
        let ended = over(claim(2, 2));
        assert_eq!(look_up(&ledger, ended.id), Ok(Some(ended)));
    }
}

/// Each end is stored before the device is asked for its release, and what came of that after it.
#[test]
fn ends_that_are_due_together_do_not_each_wait_for_a_store_that_is_always_late() {
    on_the_real_clock().block_on(async {
        let folder = Folder::new();
        let mut ledger = opened(&folder);
        let claims: Vec<_> = (1..=8).map(|number| claim(number, number)).collect();
        is_in_time(ledger.commit(claims.clone())).await.unwrap();
        // A busy machine can take a second for that.
        ledger.no_end_waits();
        let began = Instant::now();
        let ends = async {
            for claim in &claims {
                let tried = Claim {
                    release_tries: 1,
                    ..claim.clone()
                };
                ledger.ends_wait();
                ledger.record(vec![tried]).await;
                // The device takes its time, and the late call is back before it, also on a busy machine.
                sleep(Duration::from_millis(100)).await;
                is_back(&ledger).await;
                ledger.ends_wait();
                ledger.record(vec![over(claim.clone())]).await;
            }
        };
        TAKES_LONGER.scope(Duration::from_millis(1050), ends).await;
        let took = began.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}");

        // None of them is left out.
        let free = Instant::now();
        while !ledger.view().unrecorded_claims().is_empty() {
            assert!(free.elapsed() < SOON);
            sleep(Duration::from_millis(5)).await;
            ledger.retry().await;
        }
        for claim in claims {
            assert_eq!(look_up(&ledger, claim.id), Ok(Some(over(claim))));
        }
    });
}

#[tokio::test]
async fn a_late_change_that_found_the_store_busy_begins_a_new_rest() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let made = ledger.commit(vec![claim(1, 1)]);
    is_in_time(made).await.unwrap();
    let other = Connection::open(folder.file()).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    is_given_up(ledger.record(vec![over(claim(1, 1))])).await;
    rests_from_now(&mut ledger);
    is_back(&ledger).await;
    folder.1.advance(REST / 2);
    ledger.retry().await;
    assert_eq!(ledger.view().storage_error(), Some(StoreError::Busy));
    let now = folder.1.clock().now().monotonic();
    assert_eq!(ledger.rests_until, Some(now.saturating_add(REST)));
    // The end that it was asked to store is kept, and stored after the rest.
    other.execute_batch("ROLLBACK").unwrap();
    folder.1.advance(REST);
    is_in_time(ledger.retry()).await;
    let ended = over(claim(1, 1));
    assert_eq!(look_up(&ledger, ended.id), Ok(Some(ended)));
}

/// Only a write can have a call given up during a rest.
#[tokio::test]
async fn a_write_that_is_given_up_during_a_rest_leaves_it_as_long_as_it_was() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let until = rests_from_now(&mut ledger);
    is_given_up(async {
        let late = ledger.commit(vec![claim(1, 1)]).await;
        assert_eq!(late, Err(ChangeError::NotKnown(disk::no_answer())));
    })
    .await;
    assert_eq!(ledger.rests_until, until);
    is_back(&ledger).await;
    ledger.retry().await;
    assert_eq!(ledger.view().storage_error(), None);
    assert_eq!(ledger.rests_until, until);
}

/// The store takes a new claim at once although it was late before, and what waits goes with that.
#[tokio::test]
async fn a_change_that_a_write_stores_in_time_ends_the_rest_that_a_late_one_has_left() {
    let folder = Folder::new();
    let (mut ledger, _) = open(&folder);
    let made = ledger.commit(vec![claim(1, 1), claim(2, 2)]);
    is_in_time(made).await.unwrap();
    is_given_up(ledger.record(vec![over(claim(1, 1))])).await;
    rests_from_now(&mut ledger);
    is_back(&ledger).await;
    ledger.record(vec![over(claim(2, 2))]).await;
    assert!(ledger.rests());
    assert_eq!(ledger.view().unrecorded_claims().len(), 1);
    let made = ledger.commit(vec![claim(3, 3)]);
    is_in_time(made).await.unwrap();
    assert_eq!(ledger.rests_until, None);
    assert_eq!(ledger.view().unrecorded_claims(), []);
    // The next end is stored at once.
    is_in_time(ledger.record(vec![over(claim(3, 3))])).await;
    assert_eq!(ledger.view().unrecorded_claims(), []);
}
