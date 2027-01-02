//! What the checkpoint does beside the changes, and what becomes of them when it is slow or fails.

use std::sync::mpsc::{self, Receiver, Sender};

use super::super::files::number_of;
use super::*;
use crate::supervision::dying::die_again;

type AtCheckpoint = Box<dyn FnMut(&Connection) -> rusqlite::Result<()> + Send>;
type AtCommit = Box<dyn FnMut() + Send>;

/// What a test puts before each checkpoint, on its thread, and into the last step of each change.
#[derive(Default)]
pub(in crate::store) struct Seams {
    checkpoint: Mutex<Option<AtCheckpoint>>,
    commit: Mutex<Option<AtCommit>>,
}

impl std::fmt::Debug for Seams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Seams")
    }
}

impl Seams {
    pub(in crate::store) fn checkpoint(&self, connection: &Connection) -> rusqlite::Result<()> {
        let mut before = self.checkpoint.lock().unwrap();
        before.as_mut().map_or(Ok(()), |does| does(connection))
    }

    pub(in crate::store) fn commit(&self) {
        if let Some(does) = self.commit.lock().unwrap().as_mut() {
            does();
        }
    }

    pub(super) fn at_a_commit(&self, does: impl FnMut() + Send + 'static) {
        *self.commit.lock().unwrap() = Some(Box::new(does));
    }
}

/// Runs `does` before each checkpoint of `store`. An error of it counts as one of the checkpoint.
pub(super) fn before(
    store: &Store,
    does: impl FnMut(&Connection) -> rusqlite::Result<()> + Send + 'static,
) {
    *store.0.checkpointer.seams.checkpoint.lock().unwrap() = Some(Box::new(does));
}

/// Holds each checkpoint of `store` until the test lets it go, and tells when one has come so far. When the test lets go
/// of its end, none is held any more.
pub(super) fn hold(store: &Store) -> (Receiver<()>, Sender<()>) {
    let (comes, has_come) = mpsc::channel();
    let (goes, may_go) = mpsc::channel();
    before(store, move |_| {
        let _ = comes.send(());
        let _ = may_go.recv();
        Ok(())
    });
    (has_come, goes)
}

/// The error of a disk that fails.
fn io_error() -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(ffi::Error::new(ffi::SQLITE_IOERR_WRITE), None)
}

/// Stores a change that leaves more pages in the log than it is to have.
pub(super) fn fill_the_log(writer: &mut Writer) {
    let long = "long ".repeat(1_000);
    let changed =
        writer.change(|transaction| (0..1_100).try_for_each(|_| insert(transaction, &long)));
    changed.unwrap();
}

/// How many pages are in the log, and how many of them are in the database as well.
pub(super) fn pages(folder: &Folder) -> (i64, i64) {
    let looks = other(folder, "");
    let pages = "PRAGMA wal_checkpoint(NOOP)";
    let pages = looks.query_row(pages, [], |row| Ok((row.get(1)?, row.get(2)?)));
    pages.unwrap()
}

/// Waits until a checkpoint has ended, and gives what is told then.
pub(super) fn ended(store: &Store) -> Checkpoints {
    wait_until("a checkpoint has ended", || {
        let told = store.checkpoints();
        told.last.is_some() && told.running.is_none()
    });
    store.checkpoints()
}

#[test]
fn the_log_is_moved_into_the_database_once_it_has_a_thousand_pages() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    for number in 0..20 {
        write(&mut writer, &number.to_string()).unwrap();
    }
    assert_eq!(store.checkpoints(), Checkpoints::default());
    let (in_log, moved) = pages(&folder);
    assert!(
        (1..1_000).contains(&in_log) && moved == 0,
        "{in_log}, {moved}"
    );
    fill_the_log(&mut writer);
    let told = ended(&store);
    assert_eq!(told.failed, None);
    assert_eq!(told.last, Some(told.longest));
    assert!(!told.is_long());
    let (in_log, moved) = pages(&folder);
    assert!(in_log >= 1_000, "{in_log}");
    assert_eq!(moved, in_log);
    // The next change begins the log anew.
    write(&mut writer, "after it").unwrap();
    assert!(pages(&folder).0 < 100);
}

/// It is held for longer than any guard of a change allows. SQLite would forget all its work if it were interrupted.
#[test]
fn a_command_is_stored_while_a_checkpoint_runs_and_a_long_one_goes_on_to_its_end() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut commands = store.command_writer(&[NOTES]).unwrap();
    let (has_come, goes) = hold(&store);
    fill_the_log(&mut writer);
    has_come.recv_timeout(PATIENCE).unwrap();
    // Whoever waited for the checkpoint would wait for ever.
    write(&mut commands, "a command").unwrap();
    write(&mut writer, "of a service").unwrap();
    let told = store.checkpoints();
    assert_eq!((told.last, told.failed), (None, None));
    let long = Duration::from_millis(2_200);
    wait_until("it lasts", || {
        store
            .checkpoints()
            .running
            .is_some_and(|since| since > long)
    });
    goes.send(()).unwrap();
    let told = ended(&store);
    assert_eq!(told.failed, None);
    assert!(told.longest > long, "{told:?}");
    let (in_log, moved) = pages(&folder);
    assert_eq!((moved, in_log > 1_000), (in_log, true));
}

#[test]
fn never_do_two_checkpoints_run_at_once_and_each_asks_for_no_more_than_the_next() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let (has_come, goes) = hold(&store);
    // As long as somebody reads, the log keeps its pages. So each change finds a thousand.
    let reader = plain(&folder, &[NOTES]);
    let moment = reader.unchecked_transaction().unwrap();
    assert_eq!(notes_of(&moment).unwrap().len(), 0);
    fill_the_log(&mut writer);
    for round in 0..3 {
        has_come.recv_timeout(PATIENCE).unwrap();
        for _ in 0..5 {
            write(&mut writer, "meanwhile").unwrap();
        }
        assert_eq!(has_come.try_recv(), Err(mpsc::TryRecvError::Empty));
        goes.send(()).unwrap();
        ended_after(&store, &mut |told| told.running.is_none());
        // What came while it ran asks for nothing. The next change does.
        assert_eq!(
            has_come.try_recv(),
            Err(mpsc::TryRecvError::Empty),
            "{round}"
        );
        write(&mut writer, "after it").unwrap();
    }
    has_come.recv_timeout(PATIENCE).unwrap();
    drop(goes);
}

/// Waits until what is told `is_so`.
fn ended_after(store: &Store, is_so: &mut dyn FnMut(&Checkpoints) -> bool) -> Checkpoints {
    wait_until("it is told", || is_so(&store.checkpoints()));
    store.checkpoints()
}

/// The disk really fails here: the log is shorter than its index says.
#[test]
fn a_checkpoint_that_the_disk_fails_is_told_and_harms_no_change_and_the_next_one_succeeds() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let log = folder.log();
    let whole: Arc<Mutex<Vec<u8>>> = Arc::default();
    let (keeps, marks) = (Arc::clone(&whole), Arc::new(Mutex::new(Vec::new())));
    let sees = Arc::clone(&marks);
    before(&store, move |connection| {
        let mut marks = sees.lock().unwrap();
        marks.push(has_mark(connection));
        assert_guarded(connection);
        assert_eq!(check(connection, "wal_autocheckpoint", 0), Ok(()));
        if marks.len() == 1 {
            connection.pragma_update(None, "cache_size", MARK)?;
            *keeps.lock().unwrap() = fs::read(&log).unwrap();
            fs::OpenOptions::new()
                .write(true)
                .open(&log)
                .unwrap()
                .set_len(40_000)
                .unwrap();
        }
        Ok(())
    });
    mark(&mut writer);
    fill_the_log(&mut writer);
    let told = ended(&store);
    assert!(
        matches!(&told.failed, Some(StoreError::Sqlite(why)) if why.contains("disk I/O error")),
        "{told:?}"
    );
    // Nobody has written meanwhile, so this puts back what was there.
    let number = number_of(&folder.log()).unwrap();
    fs::write(folder.log(), &*whole.lock().unwrap()).unwrap();
    assert_eq!(number_of(&folder.log()).unwrap(), number);
    // The connection of the writer goes on, and its change asks for the next one.
    write(&mut writer, "after it").unwrap();
    assert!(is_marked(&mut writer));
    let told = ended_after(&store, &mut |told| told.failed.is_none());
    assert!(told.last.is_some());
    assert_eq!(
        *marks.lock().unwrap(),
        [false, false],
        "each has a connection of its own"
    );
    assert_eq!(notes(&folder).len(), 1_101);
    let (in_log, moved) = pages(&folder);
    assert_eq!(moved, in_log);
}

/// The disk is full, or another program does the same: nothing is wrong with the connection.
#[test]
fn a_checkpoint_that_fails_without_an_error_of_the_disk_keeps_its_connection() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let marks = Arc::new(Mutex::new(Vec::new()));
    let sees = Arc::clone(&marks);
    before(&store, move |connection| {
        let mut marks = sees.lock().unwrap();
        marks.push(has_mark(connection));
        connection.pragma_update(None, "cache_size", MARK)?;
        if marks.len() == 1 {
            let full = ffi::Error::new(ffi::SQLITE_FULL);
            return Err(rusqlite::Error::SqliteFailure(full, None));
        }
        Ok(())
    });
    fill_the_log(&mut writer);
    assert_eq!(ended(&store).failed, Some(StoreError::Full));
    write(&mut writer, "after it").unwrap();
    ended_after(&store, &mut |told| told.failed.is_none());
    assert_eq!(*marks.lock().unwrap(), [false, true]);
}

/// Another process moves the log and waits for a reader, so SQLite is busy for the store. That is over before anybody
/// is to hear of it.
#[test]
fn a_checkpoint_that_another_process_keeps_out_is_tried_again_and_told_as_well() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let (has_come, goes) = hold(&store);
    let reader = plain(&folder, &[NOTES]);
    let moment = reader.unchecked_transaction().unwrap();
    assert_eq!(notes_of(&moment).unwrap().len(), 0);
    fill_the_log(&mut writer);
    has_come.recv_timeout(PATIENCE).unwrap();
    let (process, looks) = (other(&folder, ""), other(&folder, ""));
    process.busy_timeout(Duration::from_millis(700)).unwrap();
    looks.busy_timeout(Duration::ZERO).unwrap();
    thread::scope(|scope| {
        let process = scope.spawn(move || {
            let moves = "PRAGMA wal_checkpoint(FULL)";
            process.query_row(moves, [], |row| row.get::<_, bool>(0))
        });
        // It keeps the writers out as well while it waits for the reader.
        wait_until("it waits", || {
            looks.execute_batch("BEGIN IMMEDIATE; ROLLBACK").is_err()
        });
        drop(goes);
        assert_eq!(
            process.join().unwrap(),
            Ok(true),
            "the reader is still there"
        );
    });
    let told = ended(&store);
    assert_eq!(told.failed, None);
}

#[test]
fn the_longest_time_stays_when_the_next_checkpoint_is_shorter() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let long = Duration::from_millis(300);
    let mut waits = Some(long);
    before(&store, move |_| {
        thread::sleep(waits.take().unwrap_or_default());
        Ok(())
    });
    fill_the_log(&mut writer);
    let first = ended(&store).last.unwrap();
    assert!(first >= long);
    fill_the_log(&mut writer);
    let told = ended_after(&store, &mut |told| {
        told.last != Some(first) && told.running.is_none()
    });
    // The machine may be slow, and the second one the longer.
    assert_eq!(told.longest, first.max(told.last.unwrap()));
}

/// How long the log can grow before anybody looks is a matter of the distances, which are those of a writer.
#[test]
fn a_checkpoint_that_cannot_open_its_connection_again_says_so() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let database = folder.file();
    let away = database.with_extension("away");
    let moves = away.clone();
    let (stored, is_stored) = mpsc::channel();
    let mut is_first = true;
    before(&store, move |_| {
        if std::mem::take(&mut is_first) {
            // The change that asks for this one looks for its files once more at its end.
            is_stored.recv_timeout(PATIENCE).unwrap();
            fs::rename(&database, &moves).unwrap();
            return Err(io_error());
        }
        Ok(())
    });
    fill_the_log(&mut writer);
    stored.send(()).unwrap();
    ended(&store);
    let committed = || store.0.checkpointer.committed(1_000, None);
    committed();
    let is_not_open = Some(StoreError::NotOpen(Box::new(StoreError::Gone)));
    ended_after(&store, &mut |told| told.failed == is_not_open);
    fs::rename(away, folder.file()).unwrap();
    wait_until("it is open again", || {
        committed();
        store.checkpoints().failed.is_none()
    });
}

#[test]
fn a_store_that_ends_while_a_checkpoint_runs_does_not_wait_for_ever_and_loses_nothing() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let (has_come, goes) = hold(&store);
    fill_the_log(&mut writer);
    has_come.recv_timeout(PATIENCE).unwrap();
    write(&mut writer, "last").unwrap();
    let checkpointer = Arc::clone(&store.0.checkpointer);
    let wait = Wait::of(PATIENCE);
    drop((store, writer));
    let took = wait.passed();
    // The node gives the store five seconds.
    assert!(took >= CHECKPOINT_AT_THE_END, "{took:?}");
    assert!(took < Duration::from_millis(4_500), "{took:?}");
    assert_eq!(notes(&folder.as_after_a_kill()).len(), 1_101);
    // The next start of this process has its thread beside the old one for a while.
    let (store, mut writer) = open(&folder);
    write(&mut writer, "after it").unwrap();
    drop(goes);
    wait_until("the thread is over", || {
        Arc::strong_count(&checkpointer) == 1
    });
    drop((store, writer));
    let found = notes(&folder);
    assert_eq!(found.len(), 1_102);
    assert_eq!(found[1_100..], ["last", "after it"]);
}

#[test]
fn a_store_that_ends_waits_for_a_checkpoint_that_is_soon_over_and_leaves_no_thread() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let (has_come, goes) = hold(&store);
    fill_the_log(&mut writer);
    has_come.recv_timeout(PATIENCE).unwrap();
    let checkpointer = Arc::clone(&store.0.checkpointer);
    let ends = thread::spawn(move || drop((store, writer)));
    wait_until("it is told to end", || checkpointer.is_to_end());
    goes.send(()).unwrap();
    ends.join().unwrap();
    assert_eq!(Arc::strong_count(&checkpointer), 1);
    assert_eq!(checkpointer.told().failed, None);
    assert!(!folder.log().exists());
    assert_eq!(notes(&folder).len(), 1_100);
}

#[test]
fn a_defect_in_the_thread_of_the_checkpoint_is_told_and_stops_no_change_and_no_end() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    before(&store, |_| panic!("a defect"));
    fill_the_log(&mut writer);
    let failed = Some(StoreError::Sqlite(
        "the thread of the checkpoint failed".to_owned(),
    ));
    ended_after(&store, &mut |told| {
        told.failed == failed && told.running.is_none()
    });
    fill_the_log(&mut writer);
    drop((store, writer));
    // The end of the store has moved the log.
    assert!(!folder.log().exists());
    assert_eq!(notes(&folder).len(), 2_200);
}

/// The store joins the thread at its end, or lets go of one that takes too long. A plain
/// thread that it let go would end the process with what it died of, and one that it joins would hand it that panic.
#[test]
fn a_checkpoint_that_dies_of_what_panics_again_ends_no_process_before_or_after_the_store_and_loses_nothing()
 {
    for is_dropped_before in [true, false] {
        let folder = Folder::new();
        let (store, mut writer) = open(&folder);
        let (comes, has_come) = mpsc::channel();
        let (lets_go, held) = mpsc::channel::<()>();
        let (tells, is_gone) = mpsc::channel();
        before(&store, move |_| {
            comes.send(()).unwrap();
            let _ = held.recv();
            die_again(tells.clone())
        });
        fill_the_log(&mut writer);
        has_come.recv_timeout(PATIENCE).unwrap();
        let checkpointer = Arc::clone(&store.0.checkpointer);
        if is_dropped_before {
            write(&mut writer, "last").unwrap();
            drop((store, writer));
            drop(lets_go);
            is_gone.recv_timeout(PATIENCE).unwrap();
        } else {
            drop(lets_go);
            is_gone.recv_timeout(PATIENCE).unwrap();
            write(&mut writer, "last").unwrap();
            drop((store, writer));
        }
        let failed = "the thread of the checkpoint failed".to_owned();
        assert_eq!(checkpointer.told().failed, Some(StoreError::Sqlite(failed)));
        let found = notes(&folder);
        assert_eq!((found.len(), &*found[1_100]), (1_101, "last"));
    }
}

#[test]
fn one_that_lasts_longer_than_a_minute_is_a_long_one() {
    let seconds = |seconds| Some(Duration::from_secs(seconds));
    for (last, running, is_long) in [
        (None, None, false),
        (seconds(60), None, false),
        (seconds(61), None, true),
        (None, seconds(61), true),
        // The one that runs is what counts now.
        (seconds(61), seconds(1), false),
    ] {
        let told = Checkpoints {
            last,
            running,
            ..Checkpoints::default()
        };
        assert_eq!(told.is_long(), is_long, "{told:?}");
    }
}
