//! The last entries of a node: that they ask the store itself, also right after its disk has failed, and how many entries the
//! journal misses then.

use std::sync::Mutex;

use kelva_base::store::ChangeError;
use proptest::collection::vec;
use proptest::prelude::*;
use rusqlite::{Connection, ffi};

use super::*;
use crate::node::timekeeping::tests::a_step_and_a_change;
use crate::node::untold::Sent;

const STOPPED: &str = "node.process.stopped";

/// What the log says of a try for an entry of a part that failed. It says nothing of one that is not tried.
const FAILED_TRY: &str = "the journal misses a change of a part";

const MISSING: &str = "the journal misses the last entries";

/// The error that the writer keeps while it leaves the store alone.
fn kept() -> StoreError {
    StoreError::NotOpen(Box::new(StoreError::Gone))
}

/// Takes the store away, or brings it back.
fn move_store(folder: &Folder, is_away: bool) {
    let (here, away) = (folder.store(), folder.store().with_file_name("away"));
    let (from, to) = if is_away { (here, away) } else { (away, here) };
    fs::rename(from, to).unwrap();
}

/// The disk fails, which ends the connection, and fails seven times more when another one is to be opened. So the writer
/// leaves the store alone for a minute. The disk works again when this is back.
fn fail(folder: &Folder, writer: &mut Writer) {
    let changed = writer.change(|_| {
        let failed = ffi::Error::new(ffi::SQLITE_IOERR_READ);
        Err::<(), StoreError>(rusqlite::Error::SqliteFailure(failed, None).into())
    });
    assert!(changed.is_err());
    move_store(folder, true);
    for _ in 0..7 {
        writer.pass_over_the_pause();
        let read = writer.read(|_| Ok::<_, StoreError>(()));
        assert_eq!(read, Err(kept()));
    }
    move_store(folder, false);
}

/// The entries of a whole node, with the journal that they had. Its disk has [failed](fail) a moment ago.
pub fn after_an_error(folder: &Folder, all: Entries) -> Entries {
    drop((all.hand_over, all.queue));
    let mut journal = all.keeper.join().unwrap().unwrap().journal;
    fail(folder, &mut journal.writer);
    let mut all = Entries::start(all.stop.clock.clone()).unwrap();
    all.keep(journal);
    all
}

/// A node whose disk has [failed](fail) a moment ago. Its clock stands still.
struct AfterAnError {
    folder: Folder,
    clock: SimulatedClock,
    all: Entries,
    by_hand: ByHand,
}

impl AfterAnError {
    fn new() -> Self {
        let folder = Folder::new();
        let clock = SimulatedClock::starting_at(UNIX_EPOCH);
        let (all, mut by_hand) = ByHand::start(journal(&folder), clock.clock());
        fail(&folder, by_hand.writer());
        Self {
            folder,
            clock,
            all,
            by_hand,
        }
    }

    fn other(&self) -> Connection {
        Connection::open(self.folder.store()).unwrap()
    }
}

/// Stops the node, whose thread does its work here. Each time that the log tells of a failed try for an entry of a part, this
/// does `then`. Gives what came of the entry of the stop, and what the log says that the journal misses.
fn stop(
    mut all: Entries,
    mut by_hand: ByHand,
    then: impl Fn() + Send + Sync + 'static,
) -> (Result<(), String>, Vec<String>) {
    let lines = Arc::<Mutex<Vec<String>>>::default();
    let told = Arc::clone(&lines);
    let log = on_each_line(move |line| {
        if let Some(at) = line.find("the journal misses") {
            let words = line[at..].trim().to_owned();
            let is_of_a_try = words.starts_with(FAILED_TRY);
            told.lock().unwrap().push(words);
            if is_of_a_try {
                then();
            }
        }
    });
    all.stop.call();
    by_hand.run(&mut all);
    by_hand.end();
    let stopped = all.stop(last());
    drop(log);
    let lines = lines.lock().unwrap().clone();
    (stopped, lines)
}

/// What the entry of the stop says is missing. It is the last one that is stored.
fn missing_at_the_stop(folder: &Folder) -> u64 {
    let (kind, _, body) = entries(folder).pop().unwrap();
    assert_eq!(kind, STOPPED);
    body["not_stored_before"].as_u64().unwrap()
}

/// The next entry of one source. It has those before it, as the supervisor gives them.
type Teller = Box<dyn FnMut() -> Telling>;

fn teller<N: News + 'static>(news: N, telling: impl Fn(Message<N>) -> Telling + 'static) -> Teller {
    let mut earlier = Vec::<Sent<N>>::new();
    Box::new(move || {
        let (message, sent) = Message::of(Untold::of(news), earlier.clone());
        earlier.push(sent);
        telling(message)
    })
}

/// The places of the [`tellers`].
const PART: usize = 0;
const THREAD: usize = 1;
const STEPS: usize = 3;

/// One for each source, with two scan threads.
fn tellers() -> [Teller; 5] {
    let (step, change) = a_step_and_a_change();
    let thread = |name: &'static str| {
        teller(OVERRAN, move |message| {
            Telling::Scan(name.to_owned(), message)
        })
    };
    [
        teller(stalled(Part::Driver), Telling::Part),
        thread("kelva-scan-0"),
        thread("kelva-scan-1"),
        teller(step, Telling::Steps),
        teller(change, Telling::Trust),
    ]
}

/// How many entries the stored ones before that of the stop say are missing. Each overrun of these tests has one frame, and
/// the next entry of its thread has that frame too when it was not stored.
fn missing_by_the_others(folder: &Folder) -> u64 {
    let bodies = entries(folder).into_iter();
    let bodies = bodies.filter(|(kind, ..)| kind != STOPPED);
    let missing = bodies.map(|(.., body)| {
        let counted = body["not_stored_before"].as_u64();
        counted.unwrap_or_else(|| body["frames"].as_u64().unwrap() - 1)
    });
    missing.sum()
}

#[test]
fn a_stop_right_after_the_disk_has_failed_is_an_ordered_one_when_the_disk_works_again() {
    let folder = Folder::new();
    let mut first = journal(&folder);
    fail(&folder, &mut first.writer);
    let mut all = Entries::start(Clock::system()).unwrap();
    all.keep(first);
    assert_eq!(all.stop(last()), Ok(()));
    assert_eq!(missing_at_the_stop(&folder), 0);
    drop(journal(&folder));
    let (_, _, next) = entries(&folder).pop().unwrap();
    assert_eq!(next["run_before"]["ended"], "stopped");
}

#[test]
fn all_that_waits_at_a_stop_right_after_the_disk_has_failed_is_stored_before_its_entry() {
    let folder = Folder::new();
    let mut journal = journal(&folder);
    fail(&folder, &mut journal.writer);
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let mut all = Entries::start(clock.clock()).unwrap();
    all.stamps = Some(journal.stamps());
    for mut next in tellers() {
        all.put(next());
    }
    all.stop.call();
    all.keep(journal);
    assert_eq!(all.stop(last()), Ok(()));
    let kinds = entries(&folder).into_iter().map(|(kind, ..)| kind);
    let expected = [
        "node.part.changed",
        "runtime.scan.overran",
        "runtime.scan.overran",
        "node.clock.stepped",
        "node.clock.trust_changed",
        STOPPED,
    ];
    assert_eq!(kinds.collect::<Vec<_>>(), expected);
    assert_eq!(missing_at_the_stop(&folder), 0);
}

/// The disk works again, so an entry that had asked it would be stored.
#[test]
fn while_the_node_runs_no_entry_asks_a_store_whose_disk_has_just_failed() {
    let AfterAnError {
        folder,
        mut all,
        mut by_hand,
        ..
    } = AfterAnError::new();
    let log = Log::new();
    for part in PARTS {
        all.put(message(part));
        by_hand.run(&mut all);
    }
    assert_eq!(entries(&folder), []);
    let lines = log.with(FAILED_TRY);
    assert_eq!(lines.len(), PARTS.len());
    let kept = kept().to_string();
    assert!(lines.iter().all(|line| line.contains(&kept)), "{lines:?}");
}

/// Nobody tries it again. Either an entry that waits at the stop tells of it, or that of the stop.
#[test]
fn an_entry_that_was_refused_while_the_node_ran_is_counted_once_at_the_stop() {
    for one_waits in [false, true] {
        let AfterAnError {
            folder,
            mut all,
            mut by_hand,
            ..
        } = AfterAnError::new();
        all.put(message(Part::Driver));
        by_hand.run(&mut all);
        if one_waits {
            all.put(message(Part::Api));
        }
        assert_eq!(stop(all, by_hand, || ()).0, Ok(()));
        let waited = one_waits.then(|| ("api".to_owned(), 1));
        assert_eq!(told(&folder), Vec::from_iter(waited));
        assert_eq!(missing_at_the_stop(&folder), u64::from(!one_waits));
    }
}

/// It gets the error that the writer has kept, and the stop is called before it is over. The entry after it finds the disk
/// well, when a second has not passed by then.
#[test]
fn a_try_that_fails_and_was_running_when_the_stop_was_called_is_not_the_last() {
    let a_moment = Duration::from_nanos(1);
    for (passes, is_tried) in [
        (Duration::ZERO, true),
        (LAST_TRY, true),
        (LAST_TRY + a_moment, false),
    ] {
        let AfterAnError {
            folder,
            clock,
            mut all,
            mut by_hand,
        } = AfterAnError::new();
        all.put(message(Part::Driver));
        all.put(message(Part::Api));
        let call = Arc::clone(&all.stop);
        let log = on_each_line(move |line| {
            if line.contains(FAILED_TRY) {
                call.call();
                clock.advance(passes);
            }
        });
        by_hand.run(&mut all);
        drop(log);
        assert_eq!(stop(all, by_hand, || ()).0, Ok(()));
        let tried = is_tried.then(|| ("api".to_owned(), 1));
        assert_eq!(told(&folder), Vec::from_iter(tried), "{passes:?}");
        assert_eq!(missing_at_the_stop(&folder), if is_tried { 0 } else { 2 });
    }
}

/// Another program spoils the store, each time in another way. So the error of each try shows that it has asked the disk.
#[test]
fn a_stop_with_a_disk_that_is_still_broken_asks_it_twice_and_the_log_says_what_is_missing() {
    let mut node = AfterAnError::new();
    let other = Mutex::new(node.other());
    let spoil = move |by: &str| other.lock().unwrap().execute_batch(by).unwrap();
    spoil("ALTER TABLE base_start ADD COLUMN colour TEXT");
    for mut next in tellers() {
        node.all.put(next());
    }
    let (stopped, lines) = stop(node.all, node.by_hand, move || {
        spoil("DROP TABLE base_start");
    });
    let [first, second] = [StoreError::OtherShape("base_start"), StoreError::NoTable].map(|why| {
        let why = ChangeError::NotStored(StoreError::NotOpen(Box::new(why)));
        why.to_string()
    });
    assert_eq!(stopped, Err(second));
    let expected = [
        format!("{FAILED_TRY} part=driver after=stalled error={first:?}"),
        format!("{MISSING} missing=5"),
    ];
    assert_eq!(lines, expected);
    assert_eq!(entries(&node.folder), []);
}

/// Nobody else calls it here. The thread gets its journal after that, so each of its tries begins after the call.
#[test]
fn the_end_of_the_entries_calls_the_stop_when_nobody_has() {
    let folder = Folder::new();
    let journal = journal(&folder);
    let clock = SimulatedClock::starting_at(UNIX_EPOCH);
    let mut all = Entries::start(clock.clock()).unwrap();
    all.stamps = Some(journal.stamps());
    for part in PARTS {
        all.put(message(part));
    }
    move_store(&folder, true);
    let (stop, hand_over) = (Arc::clone(&all.stop), all.hand_over.clone());
    let hands_over = thread::spawn(move || {
        let began = Instant::now();
        while !stop.is_called() && began.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(1));
        }
        hand_over.send(journal).is_ok()
    });
    let failed = Arc::clone(&all.failed);
    assert!(all.stop(last()).is_err());
    assert!(hands_over.join().unwrap());
    assert_eq!(failed.load(Ordering::Acquire), 1);
}

/// Somebody has the store from before the stop on, or lets go of it right after the first try. Then the others are not
/// tried all the same, and the entry of the stop is stored.
#[test]
fn a_stop_while_somebody_else_holds_the_store_asks_it_twice_and_counts_the_rest() {
    for is_let_go in [false, true] {
        let mut node = AfterAnError::new();
        node.by_hand
            .writer()
            .wait_at_most(Duration::from_millis(50));
        let lock = Mutex::new(node.other());
        let held = move |does: &str| lock.lock().unwrap().execute_batch(does).unwrap();
        held("BEGIN IMMEDIATE");
        for mut next in tellers() {
            node.all.put(next());
        }
        let (stopped, lines) = stop(node.all, node.by_hand, move || {
            if is_let_go {
                held("ROLLBACK");
            }
        });
        let busy = ChangeError::NotStored(StoreError::Busy).to_string();
        let expected = [
            format!("{FAILED_TRY} part=driver after=stalled error={busy:?}"),
            format!("{MISSING} missing=5"),
        ];
        assert_eq!(lines, expected);
        if is_let_go {
            assert_eq!(stopped, Ok(()));
            assert_eq!(missing_at_the_stop(&node.folder), 5);
            assert_eq!(entries(&node.folder).len(), 1);
        } else {
            assert_eq!(stopped, Err(busy));
            assert_eq!(entries(&node.folder), []);
        }
    }
}

/// What the store refuses while the node runs, and which of those sources have another entry after that, which is stored.
#[test]
fn the_entry_of_a_stop_counts_what_no_later_entry_of_the_same_source_has_told_of() {
    let three = vec![STEPS, THREAD, PART];
    let mut cases = vec![(three.clone(), None, 3), (three, Some(STEPS), 2)];
    cases.extend((0..5).map(|source| ((0..5).collect(), Some(source), 4)));
    for (refused, stored, missing) in cases {
        let folder = Folder::new();
        let (mut all, mut by_hand) = ByHand::start(journal(&folder), Clock::system());
        let mut tellers = tellers();
        move_store(&folder, true);
        for source in &refused {
            all.put(tellers[*source]());
        }
        by_hand.run(&mut all);
        move_store(&folder, false);
        if let Some(source) = stored {
            all.put(tellers[source]());
            by_hand.run(&mut all);
        }
        assert_eq!(
            missing_by_the_others(&folder),
            refused.len() as u64 - missing
        );
        assert_eq!(stop(all, by_hand, || ()).0, Ok(()));
        assert_eq!(
            missing_at_the_stop(&folder),
            missing,
            "{refused:?} {stored:?}"
        );
    }
}

/// The first one waits, the second finds no room, and then the first is stored. It was made before the second, so it says
/// nothing of it. The third does.
#[test]
fn an_entry_without_room_is_counted_until_one_that_was_made_after_it_is_stored() {
    for source in 0..5 {
        for has_a_third in [false, true] {
            let folder = Folder::new();
            let (mut all, mut by_hand) = ByHand::start(journal(&folder), Clock::system());
            by_hand.room = 1;
            by_hand.run(&mut all);
            let next = &mut tellers()[source];
            all.put(next());
            all.put(next());
            by_hand.run(&mut all);
            assert_eq!(missing_by_the_others(&folder), 0);
            if has_a_third {
                all.put(next());
                by_hand.run(&mut all);
            }
            let told = u64::from(has_a_third);
            assert_eq!(missing_by_the_others(&folder), told, "{source}");
            assert_eq!(stop(all, by_hand, || ()).0, Ok(()));
            assert_eq!(missing_at_the_stop(&folder), 1 - told, "{source}");
        }
    }
}

#[test]
fn entries_from_before_there_is_a_journal_are_counted_and_the_next_one_of_a_part_says_so() {
    for has_another in [false, true] {
        let folder = Folder::new();
        let (mut all, mut by_hand) = ByHand::start(journal(&folder), Clock::system());
        let stamps = all.stamps.take();
        let mut tellers = tellers();
        for source in [PART, STEPS] {
            all.put(tellers[source]());
        }
        all.stamps = stamps;
        if has_another {
            all.put(tellers[PART]());
        }
        by_hand.run(&mut all);
        let another = has_another.then(|| ("driver".to_owned(), 1));
        assert_eq!(told(&folder), Vec::from_iter(another));
        assert_eq!(stop(all, by_hand, || ()).0, Ok(()));
        assert_eq!(missing_at_the_stop(&folder), 2 - u64::from(has_another));
    }
}

/// What a node does, one after the other.
#[derive(Clone, Copy, Debug)]
enum Act {
    /// It makes an entry of this source.
    Make(usize),
    /// Its thread takes all that waits, and the store refuses it or not.
    Store { is_away: bool },
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        3 => (0..5_usize).prop_map(Act::Make),
        1 => any::<bool>().prop_map(|is_away| Act::Store { is_away }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100, failure_persistence: None, ..ProptestConfig::default() })]

    /// Two entries have room at a time, and some are made before there is a journal.
    #[test]
    fn a_later_entry_of_its_source_or_that_of_the_stop_tells_once_of_each_entry_that_is_not_stored(
        early in vec(0..5_usize, 0..4),
        acts in vec(act(), 1..24),
    ) {
        let folder = Folder::in_memory();
        let (mut all, mut by_hand) = ByHand::start(journal(&folder), Clock::system());
        by_hand.room = 2;
        by_hand.run(&mut all);
        let mut tellers = tellers();
        let mut made = early.len();
        let stamps = all.stamps.take();
        early.into_iter().for_each(|source| all.put(tellers[source]()));
        all.stamps = stamps;
        for act in acts {
            match act {
                Act::Make(source) => {
                    all.put(tellers[source]());
                    made += 1;
                }
                Act::Store { is_away: false } => by_hand.run(&mut all),
                Act::Store { is_away: true } => {
                    move_store(&folder, true);
                    by_hand.run(&mut all);
                    move_store(&folder, false);
                }
            }
        }
        prop_assert_eq!(stop(all, by_hand, || ()).0, Ok(()));
        let stored = entries(&folder).len() - 1;
        let missing = missing_by_the_others(&folder) + missing_at_the_stop(&folder);
        prop_assert_eq!(missing, (made - stored) as u64);
    }
}
