//! How the changes of several writers of one store take turns, and how long one waits.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

use super::*;

/// How many changes wait in each lane, the command lane first.
fn waiting(store: &Store) -> (usize, usize) {
    let (commands, others, _) = store.0.queue.who_waits();
    (commands, others)
}

/// Whether nobody waits and nobody writes.
fn is_at_rest(store: &Store) -> bool {
    store.0.queue.who_waits() == (0, 0, false)
}

/// A writer whose changes a slow machine does not refuse.
fn patient(store: &Store, lane: Lane) -> Writer {
    store.writer_in(lane, PATIENCE, &[NOTES]).unwrap()
}

/// Bulk work of three crates that commits chunk after chunk. Each chunk under way when a command comes goes on until
/// the command waits, so the next one to begin would be a second.
#[test]
fn a_command_waits_for_the_chunk_under_way_and_never_for_a_second_one() {
    const COMMANDS: u64 = 30;
    let folder = Folder::new();
    let (store, _writer) = open(&folder);
    let begun = AtomicU64::new(0);
    let (is_asked, is_over) = (AtomicBool::new(false), AtomicBool::new(false));
    thread::scope(|scope| {
        for number in 0..3 {
            let mut bulk = patient(&store, Lane::Other);
            let (store, begun, is_asked, is_over) = (&store, &begun, &is_asked, &is_over);
            scope.spawn(move || {
                while !is_over.load(Ordering::SeqCst) {
                    let chunk = bulk.change(|transaction| {
                        begun.fetch_add(1, Ordering::SeqCst);
                        if is_asked.swap(false, Ordering::SeqCst) {
                            wait_until("the command waits", || waiting(store).0 == 1);
                        }
                        insert(transaction, &format!("chunk of {number}"))
                    });
                    chunk.unwrap();
                }
            });
        }
        let mut commands = patient(&store, Lane::Command);
        for command in 0..COMMANDS {
            is_asked.store(true, Ordering::SeqCst);
            wait_until("a chunk is under way", || !is_asked.load(Ordering::SeqCst));
            // It cannot end before the command waits.
            let before = begun.load(Ordering::SeqCst);
            let changed = commands.change(|_| Ok::<_, StoreError>(begun.load(Ordering::SeqCst)));
            assert_eq!(changed, Ok(before), "command {command}");
        }
        is_over.store(true, Ordering::SeqCst);
    });
    assert!(is_at_rest(&store));
}

/// Lets `lanes` arrive one by one behind a change that is under way, and gives the order in which they write.
fn order_of_changes(lanes: &[Lane]) -> Vec<usize> {
    let folder = Folder::new();
    let (store, mut first) = open(&folder);
    let had = Mutex::new(Vec::new());
    thread::scope(|scope| {
        let (store, had) = (&store, &had);
        let changed = first.change(|_| {
            for (place, lane) in lanes.iter().enumerate() {
                let mut writer = patient(store, *lane);
                scope.spawn(move || {
                    let changed = writer.change(|transaction| {
                        had.lock().unwrap().push(place);
                        insert(transaction, "in turn")
                    });
                    changed.unwrap();
                });
                wait_until("it waits", || {
                    let (commands, others) = waiting(store);
                    commands + others == place + 1
                });
            }
            Ok::<_, StoreError>(())
        });
        changed.unwrap();
    });
    assert!(is_at_rest(&store));
    assert_eq!(notes(&folder).len(), lanes.len());
    had.into_inner().unwrap()
}

#[test]
fn the_changes_of_a_lane_are_made_in_the_order_in_which_they_were_asked_for() {
    assert_eq!(order_of_changes(&[Lane::Other; 4]), [0, 1, 2, 3]);
    assert_eq!(order_of_changes(&[Lane::Command; 4]), [0, 1, 2, 3]);
}

#[test]
fn the_ninth_turn_goes_to_the_change_that_waits_in_the_other_lane() {
    let lanes = [[Lane::Other].as_slice(), &[Lane::Command; 10]].concat();
    let had = order_of_changes(&lanes);
    assert_eq!(had, [1, 2, 3, 4, 5, 6, 7, 8, 0, 9, 10]);
}

/// While SQLite stores the change, the next one still waits.
#[test]
fn a_turn_ends_when_its_transaction_is_over_and_not_before() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut next = patient(&store, Lane::Other);
    let (told, at_the_commit) = mpsc::channel();
    let shared = Arc::downgrade(&store.0);
    store.0.checkpointer.seams.at_a_commit(move || {
        let _ = told.send(shared.upgrade().unwrap().queue.who_waits());
    });
    thread::scope(|scope| {
        let stored = writer.change(|transaction| {
            insert(transaction, "one")?;
            scope.spawn(|| {
                let found = next.change(|transaction| notes_of(transaction));
                assert_eq!(found.unwrap(), ["one"]);
            });
            wait_until("the next waits", || waiting(&store) == (0, 1));
            Ok::<_, StoreError>(())
        });
        assert_eq!(stored, Ok(()));
    });
    assert_eq!(at_the_commit.recv(), Ok((0, 1, true)));
    assert!(is_at_rest(&store));
}

#[test]
fn a_panic_inside_a_change_ends_its_turn_and_its_connection() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut next = store.command_writer(&[NOTES]).unwrap();
    mark(&mut writer);
    let died = catch_unwind(AssertUnwindSafe(|| {
        writer.change(|transaction| -> Result<(), StoreError> {
            insert(transaction, "half")?;
            panic!("a defect");
        })
    }));
    assert!(died.is_err());
    assert!(is_at_rest(&store));
    write(&mut next, "of another").unwrap();
    assert!(!is_marked(&mut writer));
    write(&mut writer, "after it").unwrap();
    assert_eq!(notes(&folder), ["of another", "after it"]);
}

/// Tries a change of `writer` that is to be refused, and gives how long that took.
fn is_refused(writer: &mut Writer) -> Duration {
    let wait = Wait::of(PATIENCE);
    let changed = writer.change(|_| -> Result<(), StoreError> { panic!("it was let in") });
    assert_eq!(changed, Err(ChangeError::NotStored(StoreError::Busy)));
    wait.passed()
}

/// SQLite waits for whole milliseconds, so what is left of a limit loses a part of one.
const ROUNDED: Duration = Duration::from_millis(1);

/// Holds that `took` is the limit and not much more. The machine may be slow, and a limit that starts again is half as
/// long again.
fn assert_is_the_limit(took: Duration, limit: Duration) {
    assert!(took + ROUNDED >= limit, "{took:?} of {limit:?}");
    assert!(took < limit + limit / 2, "{took:?} of {limit:?}");
}

#[test]
fn a_command_that_waits_for_its_turn_alone_is_refused_after_800_ms() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut commands = store.command_writer(&[NOTES]).unwrap();
    let _ = store.take_longest_waits();
    let stored = writer.change(|transaction| {
        // The one in front never ends for this one.
        let took = is_refused(&mut commands);
        assert_is_the_limit(took, COMMAND_LIMIT);
        assert_eq!(waiting(&store), (0, 0), "it waits no more");
        insert(transaction, "one")
    });
    stored.unwrap();
    assert!(is_at_rest(&store));
    let longest = store.take_longest_waits();
    assert!(longest.command >= COMMAND_LIMIT, "{longest:?}");
    assert!(longest.other < COMMAND_LIMIT, "{longest:?}");
    write(&mut commands, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

#[test]
fn a_change_that_another_process_keeps_out_is_refused_after_the_same_limit() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut commands = store.command_writer(&[NOTES]).unwrap();
    let _ = store.take_longest_waits();
    let process = other(&folder, "BEGIN IMMEDIATE");
    let before = folder.files();
    assert_is_the_limit(is_refused(&mut commands), COMMAND_LIMIT);
    assert!(is_at_rest(&store));
    assert_eq!(folder.files(), before);
    let longest = store.take_longest_waits();
    assert!(longest.command + ROUNDED >= COMMAND_LIMIT, "{longest:?}");
    // Reading waits for nobody.
    assert_eq!(commands.read(|moment| notes_of(moment)), Ok(Vec::new()));
    drop(process);
    write(&mut commands, "one").unwrap();
    write(&mut writer, "two").unwrap();
    assert_eq!(notes(&folder), ["one", "two"]);
}

/// Whoever has the turn keeps it for most of the limit, and then the lock is with another process.
#[test]
fn what_a_change_has_waited_for_its_turn_is_not_there_for_the_lock_any_more() {
    let limit = Duration::from_secs(2);
    let folder = Folder::new();
    let (store, mut late) = open(&folder);
    late.wait_at_most(limit);
    let _process = other(&folder, "BEGIN IMMEDIATE");
    let turn = store
        .0
        .queue
        .turn(Lane::Other, "base", &Wait::of(PATIENCE))
        .unwrap();
    let since = Wait::of(limit);
    thread::scope(|scope| {
        let refused = scope.spawn(|| is_refused(&mut late));
        wait_until("it waits", || waiting(&store) == (0, 1));
        wait_until("most of it is over", || since.left() < limit / 4);
        drop(turn);
        assert_is_the_limit(refused.join().unwrap(), limit);
    });
    assert!(is_at_rest(&store));
}

/// What a crate does with its own writer when it would rather be told at once.
#[test]
fn a_writer_can_wait_for_less_than_its_lane_allows_and_never_for_more() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    let mut commands = store.command_writer(&[NOTES]).unwrap();
    commands.wait_at_most(BUSY_TIMEOUT);
    let stored = writer.change(|_| {
        assert_is_the_limit(is_refused(&mut commands), COMMAND_LIMIT);
        commands.wait_at_most(Duration::ZERO);
        assert!(is_refused(&mut commands) < COMMAND_LIMIT);
        Ok::<_, StoreError>(())
    });
    stored.unwrap();
}

/// The tables of a crate are made in a turn as well.
#[test]
fn a_writer_whose_tables_are_missing_waits_for_the_change_under_way() {
    let folder = Folder::new();
    let (store, mut writer) = open(&folder);
    thread::scope(|scope| {
        let stored = writer.change(|transaction| {
            scope.spawn(|| store.command_writer(&[LETTERS]).unwrap());
            wait_until("it waits", || waiting(&store) == (1, 0));
            insert(transaction, "one")
        });
        stored.unwrap();
    });
    assert_eq!(store.check(&[LETTERS]), Ok(()));
    assert!(is_at_rest(&store));
}
