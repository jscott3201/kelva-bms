//! When a store counts as closed, for a test that takes the power from the node which has it.

use std::any::Any;
use std::future::{pending, ready};
use std::sync::mpsc;

use tokio::time::{Instant, sleep};

use super::super::faults::Closing;
use super::checkpoint::{fill_the_log, hold};
use super::guard::{SHORT, service};
use super::*;

/// What the wait says when the store is still open after a [`SHORT`] time. `None` when it is closed by then.
async fn says(closing: &Closing) -> Option<String> {
    says_after(closing, ready(())).await
}

/// The same when something else ends before, and both have that time together.
async fn says_after(
    closing: &Closing,
    ends: impl Future<Output = ()> + Send + 'static,
) -> Option<String> {
    let closing = closing.clone();
    let waits = async move { closing.wait_for(SHORT, "the other part", ends).await };
    let waited = tokio::spawn(waits).await;
    let failed = waited.err()?.into_panic();
    Some(*failed.downcast().unwrap())
}

#[tokio::test(start_paused = true)]
async fn a_store_is_open_until_the_last_handle_and_the_last_writer_of_any_kind_are_gone() {
    type Opens = fn(&Store) -> Box<dyn Any>;
    let holders: [(&str, Opens); 4] = [
        ("a handle", |store| Box::new(store.clone())),
        ("a writer", |store| {
            Box::new(store.writer(&[NOTES]).unwrap())
        }),
        ("the writer of commands", |store| {
            Box::new(store.command_writer(&[NOTES]).unwrap())
        }),
        ("a service", |store| Box::new(service(store, SHORT))),
    ];
    for (who, opens) in holders {
        let folder = Folder::new();
        let store = Store::open(&folder.file()).unwrap();
        let (closing, holder) = (store.closing(), opens(&store));
        drop(store);
        let told = says(&closing).await.expect(who);
        let expected = "still open after 50ms. Handles and writers that have it: 1. ";
        assert!(told.contains(expected), "{who}: {told}");
        drop(holder);
        closing.wait().await;
        assert!(!folder.log().exists(), "{who}");
    }
}

/// The last handle is gone at once, and the store still has its log to move.
#[tokio::test(start_paused = true)]
async fn a_store_that_closes_is_open_until_its_log_is_in_the_database() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let long = "long ".repeat(1_000);
    let changed = writer.change(|notes| (0..200).try_for_each(|_| insert(notes, &long)));
    changed.unwrap();
    // No checkpoint was asked for, so all of it is left for the end.
    assert_eq!(store.checkpoints(), Checkpoints::default());
    let closing = store.closing();
    let ends = thread::spawn(move || drop((store, writer)));
    closing.wait().await;
    let (has_a_log, files) = (folder.log().exists(), folder.files());
    ends.join().unwrap();
    assert!(!has_a_log);
    assert!(folder.files() == files, "the files changed after the wait");
}

/// The store waits three seconds for it at its end, and then no handle is left. Its connection still has the files open.
#[tokio::test(start_paused = true)]
async fn a_checkpoint_that_was_let_go_keeps_the_store_open_until_it_is_over() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let (has_come, goes) = hold(&store);
    fill_the_log(&mut writer);
    has_come.recv_timeout(PATIENCE).unwrap();
    let closing = store.closing();
    drop((store, writer));
    let told = says(&closing).await.unwrap();
    assert!(told.contains("that have it: 0. "), "{told}");
    drop(goes);
    closing.wait().await;
}

#[tokio::test(start_paused = true)]
async fn the_store_has_only_the_time_that_is_left_when_the_other_part_has_ended() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let closing = store.closing();
    let told = says_after(&closing, pending()).await.unwrap();
    assert!(
        told.contains("the other part still runs after 50ms"),
        "{told}"
    );
    // The store closes as soon as anybody waits for it, and by then no time is left.
    let ends_late = async move {
        tokio::spawn(async move { drop(store) });
        thread::sleep(SHORT);
    };
    let told = says_after(&closing, ends_late).await.unwrap();
    assert!(
        told.contains("the store is still open after 50ms"),
        "{told}"
    );
    closing.wait().await;
}

/// Somebody has taken the files away from a node before it is killed.
#[tokio::test(start_paused = true)]
async fn a_store_whose_files_are_gone_is_closed_like_any_other() {
    let folder = Folder::new();
    let (store, writer) = open(&folder);
    let closing = store.closing();
    fs::rename(folder.file(), folder.file().with_extension("away")).unwrap();
    drop(store);
    assert!(says(&closing).await.is_some());
    drop(writer);
    closing.wait().await;
}

/// A question of the API can go on after the node was killed, with a reader that has no store any more.
#[tokio::test(start_paused = true)]
async fn a_store_is_open_until_its_last_reader_is_closed_whether_that_one_reads_now_or_not() {
    const SAYS: &str = "the store is still open to read after 50ms. Readers that have it: 1.";
    let folder = Folder::new();
    let (store, writer) = open(&folder);
    let reader = open_to_read(&folder.file(), "base", &[NOTES]).unwrap();
    let closing = store.closing();
    drop((store, writer));
    assert_eq!(says(&closing).await.as_deref(), Some(SAYS));
    let ((reads, has_begun), (goes, may_go)) = (mpsc::channel(), mpsc::channel::<()>());
    let thread = thread::spawn(move || {
        reader.read(|moment| {
            reads.send(()).unwrap();
            let _ = may_go.recv();
            notes_of(moment)
        })
    });
    has_begun.recv_timeout(PATIENCE).unwrap();
    assert_eq!(says(&closing).await.as_deref(), Some(SAYS));
    // One that opens now is none of the store that is closed, and nobody waits for it.
    let _later = open_to_read(&folder.file(), "base", &[NOTES]).unwrap();
    drop(goes);
    closing.wait().await;
    assert_eq!(thread.join().unwrap(), Ok(Vec::new()));
}

/// A task that was cut off keeps what it has until its runtime comes to it, and a thread takes its time.
#[tokio::test(start_paused = true)]
async fn tasks_and_threads_go_on_during_the_wait_and_a_paused_clock_does_not() {
    let folder = Folder::new();
    let store = Store::open(&folder.file()).unwrap();
    let (closing, of_a_task) = (store.closing(), store.clone());
    let task = tokio::spawn(async move {
        let _has_it = of_a_task;
        pending::<()>().await;
    });
    tokio::task::yield_now().await;
    task.abort();
    let thread = thread::spawn(move || {
        thread::sleep(SHORT);
        drop(store);
    });
    // A clock that went on by itself would go on to this.
    let timer = tokio::spawn(sleep(SHORT));
    let began = Instant::now();
    closing.wait().await;
    assert_eq!(began.elapsed(), Duration::ZERO);
    assert!(!timer.is_finished());
    thread.join().unwrap();
}
