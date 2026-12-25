//! What the journal and the next recorder have of a stop in order, and when they have nothing of one.

use std::fs;
use std::sync::atomic::Ordering;
use std::sync::mpsc::RecvTimeoutError;

use kelva_base::store::faults::At;
use serde_json::{Value, json};

use super::log::Log;
use super::replaced::Site;
use super::trips::{self, is_slow};
use super::*;
use crate::event::Evaluated;
use crate::journal::micros;
use crate::recorder::ending::LAST_TRY;

/// Has the thread of the test do all of a stop in order, up to its end.
pub(super) fn stops(worker: Worker, tells: &Sender<Told>) -> Stopped {
    let since = worker.recorder.turn.backlog.0.clock.now().monotonic();
    tells.send(Told::Stop(since)).unwrap();
    ends(worker)
}

/// The number and the body of each entry of a stop.
pub(super) fn ends_in(folder: &Folder) -> Vec<(u64, Value)> {
    let file = Connection::open(folder.file()).unwrap();
    let ends = "SELECT sequence, body FROM base_journal WHERE kind = 'faults.rule.stopped' ORDER BY sequence";
    let mut ends = file.prepare(ends).unwrap();
    let ends = ends.query_map([], |row| {
        Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?))
    });
    let read =
        |(number, body): (u32, String)| (number.into(), serde_json::from_str(&body).unwrap());
    ends.unwrap().map(|end| read(end.unwrap())).collect()
}

/// What the recorder after the next start of the node knows before its first frame: its session, and when the rule was
/// evaluated.
fn next_start(folder: &Folder) -> (Option<u64>, Evaluated) {
    let recorder = open(&folder.store()).unwrap();
    let status = recorder.turn.backlog.monitor().status();
    (status.session, status.evaluated)
}

/// Why there is no entry, from the log.
fn reasons(log: &Log) -> Vec<String> {
    let line =
        "INFO the journal may not say when the fault rule last gave an answer before this stop";
    let lines = log.lines().into_iter().filter(|it| it.starts_with(line));
    lines
        .map(|it| it.split_once(" cause=").unwrap().1.to_owned())
        .collect()
}

/// Does `work`, and counts how often it asks a store that somebody else has locked. The store says for how long the change
/// that waits has done so, and that begins again with each try. So no try counts twice, however busy the machine is.
fn tries_at<T>(store: &Store, work: impl FnOnce() -> T) -> (T, usize) {
    // It is dropped when the work is over, also by a panic.
    let (goes_on, is_over) = channel::<()>();
    thread::scope(|scope| {
        let looks = scope.spawn(move || {
            let (mut tries, mut before) = (0, None);
            while is_over.recv_timeout(Duration::from_millis(1)) == Err(RecvTimeoutError::Timeout) {
                let waits = store.holder().map(|it| it.lasts);
                let is_new = |waits| before.is_none_or(|before| waits < before);
                tries += usize::from(waits.is_some_and(is_new));
                before = waits;
            }
            tries
        });
        let done = work();
        drop(goes_on);
        (done, looks.join().unwrap())
    })
}

impl Site {
    /// The scan thread is gone, as it is before a recorder is stopped.
    fn scan_ends(&mut self) {
        self.queue = frame_queue(NonZeroUsize::MIN).0;
    }

    /// A recorder that has stored the events until the rule is clear, and the time of the last of them.
    fn is_clear(&mut self, worker: &mut Worker) -> SystemTime {
        let frames = self.fan.until_clear();
        let last = frames.last().unwrap().read_at.civil();
        deliver(&mut self.queue, frames);
        catch_up(worker);
        last
    }
}

const NO_EVENT: &str = "the rule has no event since the recorder started";

#[test]
fn the_last_entry_of_a_stop_has_the_time_of_the_last_answer_and_the_next_start_knows_it() {
    let mut site = Site::new(ROOM);
    let (mut worker, tells) = site.next();
    site.is_clear(&mut worker);
    // For an hour it says the same.
    let frames = site.fan.frames(720, false, false);
    let last = frames.last().unwrap().read_at.civil();
    deliver(&mut site.queue, frames);
    site.scan_ends();
    let recording = recording_of(worker, tells);
    assert_eq!(recording.stop(), Ok(Stopped::default()));

    let events = stored(&site.folder);
    let newest = events.last().unwrap();
    let end = json!({
        "rule": "AHU-0039",
        "program_key": newest.event.subject.program.key.to_string(),
        "session": 1,
        "last_evaluated_utc_us": micros(last),
        "not_evaluated_since_utc_us": null,
        "frames_refused": 0,
        "frames_lost": 0,
        "events_lost": 0,
    });
    assert_eq!(ends_in(&site.folder), [(newest.sequence + 1, end)]);
    let evaluated = Evaluated {
        last: Some(last),
        not_since: None,
    };
    assert_eq!(next_start(&site.folder), (Some(2), evaluated));
    // The recorder says it of the equipment, as it does with an event. The row still names the event.
    let who = "SELECT count(*), count(DISTINCT actor), count(DISTINCT subject) FROM base_journal";
    let file = Connection::open(site.folder.file()).unwrap();
    let who = file.query_row(who, [], |row| {
        Ok((row.get::<_, u32>(0)? as usize, row.get(1)?, row.get(2)?))
    });
    assert_eq!(who, Ok((events.len() + 1, 1, 1)));
    let latest = EventReader::open(&site.folder.file()).unwrap().latest();
    assert_eq!(latest.unwrap(), events[events.len() - 1..]);
}

#[test]
fn a_rule_that_never_gave_an_answer_has_an_entry_that_says_so_with_the_frames_that_were_refused() {
    let mut site = Site::new(ROOM);
    let (worker, tells) = site.next();
    let no = || NotEvaluated::EngineRefused("no".to_owned());
    let frames = site.fan.frames(4, false, false);
    let first = frames[0].read_at.civil();
    let frames = frames.iter().zip(1..);
    deliver(
        &mut site.queue,
        frames.map(|(it, count)| refused(it, count, no())).collect(),
    );
    site.scan_ends();
    assert_eq!(stops(worker, &tells), Stopped::default());
    let [(_, end)] = &ends_in(&site.folder)[..] else {
        panic!("one entry")
    };
    assert_eq!(end["last_evaluated_utc_us"], Value::Null);
    assert_eq!(end["not_evaluated_since_utc_us"], json!(micros(first)));
    // The event has the first of them.
    assert_eq!(stored(&site.folder).len(), 1);
    assert_eq!(end["frames_refused"], 3);
}

/// Three starts of the node on one file. In the second one no frame came.
#[test]
fn a_session_without_an_event_leaves_no_entry_and_the_one_after_it_has_its_number_and_knows_the_stop_before()
 {
    let (log, _guard) = Log::new();
    let folder = Folder::new();
    let mut fan = Fan::new();
    let mut last = None;
    for frames in [
        [fan.until_clear(), fan.frames(9, false, false)].concat(),
        Vec::new(),
        vec![fan.frame(false, false)],
    ] {
        let (mut queue, worker, tells) = worker(recorder(&folder), ROOM, fan.clock());
        let evaluated = worker.monitor().status().evaluated;
        assert_eq!(evaluated.last, last);
        last = frames.last().map(|it| it.read_at.civil()).or(last);
        deliver(&mut queue, frames);
        drop(queue);
        assert_eq!(stops(worker, &tells), Stopped::default());
    }
    let ends = ends_in(&folder);
    let sessions: Vec<_> = ends.iter().map(|(_, it)| &it["session"]).collect();
    assert_eq!(sessions, [1, 2]);
    assert_eq!(ends[1].1["last_evaluated_utc_us"], json!(last.map(micros)));
    assert_eq!(reasons(&log), [NO_EVENT]);
}

/// The releases of the claims wait for this stop.
#[test]
fn with_nothing_to_store_a_stop_asks_a_busy_store_once_for_a_second_and_not_for_the_five_of_an_event()
 {
    let (log, _guard) = Log::new();
    let mut site = Site::new(ROOM);
    let recorder = site.backlog.next_turn().open(&site.store).unwrap();
    let (mut worker, tells) = its_worker(recorder);
    let last_event = site.is_clear(&mut worker);
    deliver(&mut site.queue, site.fan.frames(3, false, false));
    site.scan_ends();
    let lock = other(&site.folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let began = Instant::now();
    let (stopped, tries) = tries_at(&site.store, || stops(worker, &tells));
    let took = began.elapsed();
    assert_eq!((stopped, tries), (Stopped::default(), 1));
    assert!(
        took >= Duration::from_secs(1) && took < BUSY_TIMEOUT,
        "{took:?}"
    );
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(ends_in(&site.folder), []);
    let busy = format!("it is not stored: {}", StoreError::Busy);
    assert_eq!(reasons(&log), [busy]);
    assert_eq!(next_start(&site.folder).1.last, Some(last_event));
}

/// It has the five seconds of every event. Only the entry of the stop has less.
#[test]
fn an_event_that_waits_at_the_stop_outlasts_a_store_that_is_busy_for_more_than_a_second() {
    let mut site = Site::new(ROOM);
    let recorder = site.backlog.next_turn().open(&site.store).unwrap();
    let (worker, tells) = its_worker(recorder);
    site.finds(1);
    site.scan_ends();
    let lock = other(&site.folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let frees = thread::spawn(move || {
        thread::sleep(Duration::from_millis(1_500));
        lock.execute_batch("ROLLBACK").unwrap();
    });
    assert_eq!(stops(worker, &tells), Stopped::default());
    frees.join().unwrap();
    site.has_stored_all_in(&[1]);
    assert_eq!(ends_in(&site.folder).len(), 1);
}

#[test]
fn a_slow_disk_has_the_entry_of_a_stop_once_and_the_guard_ends_that() {
    let (log, _guard) = Log::new();
    let mut site = Site::new(ROOM);
    let (mut worker, tells) = trips::next(&site);
    site.is_clear(&mut worker);
    site.scan_ends();
    let held_up = is_slow(&site.store);
    assert_eq!(stops(worker, &tells), Stopped::default());
    assert_eq!(held_up.load(Ordering::Relaxed), 1);
    assert_eq!(ends_in(&site.folder), []);
    let held = format!(
        "it is not stored: {}",
        StoreError::HeldTooLong(trips::LIMIT)
    );
    assert_eq!(reasons(&log), [held]);
}

/// The last event is slow, and the clock that the test steps has all of that time.
#[test]
fn the_entry_of_a_stop_is_tried_only_while_the_stop_has_time_for_all_of_the_try() {
    assert_eq!(LAST_TRY, Duration::from_secs(3));
    let most = STOP_LIMIT - LAST_TRY;
    for passes in [most, most + Duration::from_nanos(1)] {
        let (log, _guard) = Log::new();
        let mut site = Site::new(ROOM);
        let (worker, tells) = site.next();
        site.finds(1);
        site.scan_ends();
        let clock = site.fan.clock.clone();
        site.once(At::TheCommit, move || clock.advance(passes));
        assert_eq!(stops(worker, &tells), Stopped::default());
        site.has_stored_all_in(&[1]);
        let is_there = passes == most;
        assert_eq!(ends_in(&site.folder).len(), usize::from(is_there));
        let expected = ["the stop has no time left for it"];
        assert_eq!(reasons(&log), expected[usize::from(is_there)..]);
    }
}

#[test]
fn a_stop_with_an_event_that_waits_or_a_scan_thread_that_has_not_ended_leaves_no_entry() {
    let waits = "an event of the rule is not stored";
    let may_come = "the scan thread has not ended";
    for expected in [waits, may_come] {
        let (log, _guard) = Log::new();
        let mut site = Site::new(ROOM);
        let (mut worker, tells) = site.next();
        site.is_clear(&mut worker);
        let lock = other(&site.folder);
        if expected == waits {
            site.finds(1);
            site.scan_ends();
            lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        }
        let stopped = stops(worker, &tells);
        assert_eq!(stopped.unstored, u64::from(expected == waits));
        assert_eq!(ends_in(&site.folder), []);
        assert_eq!(reasons(&log), [expected]);
    }
}

#[test]
fn a_stop_before_the_store_has_said_which_session_it_is_leaves_no_entry() {
    let (log, _guard) = Log::new();
    let folder = Folder::new();
    drop(recorder(&folder));
    let lock = other(&folder);
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (queue, worker, tells) = worker(recorder(&folder), ROOM, Fan::new().clock());
    assert_eq!(worker.monitor().status().session, None);
    drop(queue);
    assert_eq!(stops(worker, &tells), Stopped::default());
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(ends_in(&folder), []);
    assert_eq!(reasons(&log), ["the session of the recorder is not known"]);
}

#[test]
fn a_recorder_that_is_stopped_before_it_was_told_to_begin_stores_nothing() {
    let mut site = Site::new(ROOM);
    site.finds(1);
    site.scan_ends();
    let recorder = site.backlog.next_turn().open(&site.store).unwrap();
    let recording = recorder.start(Heartbeat::default()).unwrap();
    let unstored = Stopped {
        unstored: 1,
        frames_lost: 0,
    };
    assert_eq!(recording.stop(), Ok(unstored));
    assert_eq!(stored(&site.folder), []);
    assert_eq!(ends_in(&site.folder), []);
}

/// Nobody asked it to stop, or somebody else goes on with its events. Neither is a stop in order.
#[test]
fn a_recorder_that_is_dropped_or_replaced_leaves_no_entry_and_the_next_one_counts_all_that_is_lost()
{
    for is_replaced in [false, true] {
        let (log, _guard) = Log::new();
        // Room for what the rule needs to be clear.
        let mut site = Site::new(NonZeroUsize::new(5).unwrap());
        let (mut first, tells) = site.next();
        site.is_clear(&mut first);
        // Two of them find no room.
        deliver(&mut site.queue, site.fan.frames(7, false, false));
        if is_replaced {
            site.backlog.end_turn();
            assert_eq!(
                stops(first, &tells),
                Stopped {
                    unstored: 0,
                    frames_lost: 2
                }
            );
        } else {
            drop(tells);
            first.run();
        }
        assert_eq!((ends_in(&site.folder), reasons(&log)), (vec![], vec![]));

        let (mut next, tells) = site.next();
        // The gap is an event of the next one, and it is not lost once more.
        deliver(&mut site.queue, site.fan.frames(1, false, false));
        catch_up(&mut next);
        deliver(&mut site.queue, site.fan.frames(8, false, false));
        site.scan_ends();
        let at_the_end = Stopped {
            unstored: 0,
            frames_lost: 3,
        };
        assert_eq!(stops(next, &tells), at_the_end);
        let events = stored(&site.folder);
        let lost: u64 = events.iter().map(|it| it.event.lost.frames).sum();
        let [(_, end)] = &ends_in(&site.folder)[..] else {
            panic!("one entry")
        };
        assert_eq!(
            (&end["session"], &end["frames_lost"]),
            (&json!(2), &json!(3))
        );
        assert_eq!(lost, 2);
    }
}

/// As when the step of the recorder in the stop of the node is over. The releases of the claims may have begun by then.
#[test]
fn a_recorder_whose_turn_is_ended_in_its_stop_leaves_neither_an_entry_nor_a_line() {
    let (log, _guard) = Log::new();
    let mut site = Site::new(ROOM);
    let (mut worker, tells) = site.next();
    site.is_clear(&mut worker);
    site.scan_ends();
    site.backlog.end_turn();
    assert_eq!(stops(worker, &tells), Stopped::default());
    assert_eq!((ends_in(&site.folder), reasons(&log)), (vec![], vec![]));
}

/// As a commit that the disk has taken, or not, before the power goes.
#[test]
fn after_a_commit_of_which_nobody_knows_the_next_start_has_the_entry_with_its_time_or_neither() {
    for is_there in [true, false] {
        let (log, _guard) = Log::new();
        let mut site = Site::new(ROOM);
        let (mut worker, tells) = site.next();
        let last_event = site.is_clear(&mut worker);
        let frames = site.fan.frames(3, false, false);
        let last = frames[2].read_at.civil();
        deliver(&mut site.queue, frames);
        site.scan_ends();
        other(&site.folder)
            .execute_batch("PRAGMA wal_checkpoint(PASSIVE)")
            .unwrap();
        let [wal, away] = ["node.db-wal", "away"].map(|name| site.folder.path().join(name));
        let to = away.clone();
        site.once(At::TheCommit, move || fs::rename(&wal, &to).unwrap());
        assert_eq!(stops(worker, &tells), Stopped::default());
        let unknown = format!("nobody knows whether it is stored: {}", StoreError::Gone);
        assert_eq!(reasons(&log), [unknown]);

        let left = Folder::new();
        fs::copy(site.folder.file(), left.file()).unwrap();
        if is_there {
            fs::copy(away, left.path().join("node.db-wal")).unwrap();
        }
        let expected = if is_there { last } else { last_event };
        assert_eq!(
            next_start(&left),
            (
                Some(2),
                Evaluated {
                    last: Some(expected),
                    not_since: None
                }
            )
        );
        assert_eq!(ends_in(&left).len(), usize::from(is_there));
        assert_eq!(stored(&left).len(), 3);
    }
}
