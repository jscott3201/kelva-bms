//! A disk that takes long or never answers, on the real clock.

use std::sync::mpsc;
use std::time::Instant;

use kelva_base::clock::Clock;
use tokio::runtime::{Builder, Runtime};
use tokio::time::sleep;

use super::*;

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
        let mut pulse = ledger.heartbeat.pulse();
        let mut has_marked = || pulse.look(SECOND).is_zero();
        assert!(!has_marked());
        ledger.commit(vec![claim(1, 1)]).await.unwrap();
        assert!(has_marked());
        ledger.by_key(&claim(3, 3).key.unwrap()).await.unwrap();
        assert!(has_marked());
        ledger.record(vec![over(claim(1, 1))]).await;
        assert!(has_marked());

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
            ledger.view().claim(claim(1, 1).id),
            Ok(Some(over(claim(1, 1))))
        );
        assert_eq!(ledger.view().claim(claim(2, 2).id), Ok(None));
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
        assert_eq!(ledger.view().claim(later.id), Ok(Some(not_made)));
    });
}

#[tokio::test]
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

#[tokio::test]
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
