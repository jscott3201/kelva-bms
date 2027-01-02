//! What the journal and the log have of the frames that a scan thread has lost, and which entries are late.

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

use kelva_runtime::scan::{Overran, Stage, ThreadMeter};
use proptest::collection::vec;
use proptest::prelude::*;
use rusqlite::Connection;

use super::hanging::wait_until;
use super::keeps_changing::Kept;
use super::told_later::{locker, set_locked};
use super::*;
use crate::node::entries::tests::last_entries::after_an_error;
use crate::node::entries::tests::{entries, failed_so_far, failures, fill, last};
use crate::node::tests::building::on_each_line;

const THREAD: &str = "kelva-scan-0";
const MISSED: &str = "the journal misses the overruns of a scan thread";
const AGAIN: &str = "the journal has the overruns of a scan thread again";
const LEFT: &str = "the last overruns of a scan thread have no entry in the journal";

/// The line of the log with these words, and with these fields after the name of the thread.
fn line(level: &str, words: &str, fields: &str) -> String {
    format!("{level} {words} thread=\"{THREAD}\" {fields}")
}

/// What a scan thread tells next, and how many frames it has lost. The test puts it there, in place of the meter.
#[derive(Clone, Default)]
struct Tells(Arc<Mutex<Lost>>);

impl Tells {
    /// The thread loses the frames of this, and tells of them.
    fn tell(&self, overran: Overran) {
        self.lose(overran.frames);
        self.0.lock().unwrap().0 = Some(overran);
    }

    /// The thread loses frames, and has not caught up.
    fn lose(&self, frames: u64) {
        self.0.lock().unwrap().1 += frames;
    }

    /// What takes that.
    fn taker(&self) -> impl FnMut() -> Lost + Send + 'static {
        let Self(tells) = self.clone();
        move || {
            let mut tells = tells.lock().unwrap();
            (tells.0.take(), tells.1)
        }
    }
}

/// A scan thread that tells what a test has it tell, beside two parts that are well.
struct Told {
    kept: Kept,
    tells: Tells,
}

impl Told {
    fn new() -> Self {
        let mut told = Self {
            kept: Kept::new(),
            tells: Tells::default(),
        };
        told.tells = told.thread(THREAD);
        told
    }

    /// One more scan thread.
    fn thread(&mut self, name: &str) -> Tells {
        let tells = Tells::default();
        let scan = Scan::of(name, tells.taker());
        self.kept.watched.children.scans.push(scan);
        tells
    }

    fn now(&self) -> MonotonicTime {
        self.kept.watched.clock.clock().now().monotonic()
    }

    /// The thread tells of a run that has begun this long ago.
    fn tell(&self, run: Stage, frames: u64, ago: Duration) {
        let began = self.now().since_origin().saturating_sub(ago);
        self.tells.tell(Overran {
            run,
            runs: 1,
            frames,
            longest_delay: ago,
            began: MonotonicTime::from_origin(began),
        });
    }

    /// Has the supervisor look once a second, and the store take what there is. Before each look `tells` is asked with
    /// the second, which begins at 1.
    fn run(&mut self, seconds: u32, tells: impl Fn(u32) -> Option<(Stage, u64)>) {
        for second in 1..=seconds {
            if let Some((run, frames)) = tells(second) {
                self.tell(run, frames, 5 * SECOND);
            }
            self.look_after(SECOND);
            while self.kept.by_hand.store_next().is_some() {}
        }
    }

    fn look_after(&mut self, time: Duration) {
        self.kept.driver.mark();
        self.kept.api.mark();
        self.kept.watched.look_after(time);
    }

    /// Each entry of the thread: when it was made, in seconds, and its body.
    fn stored(&self) -> Vec<(u32, Json)> {
        let bodies = stored(&self.kept.folder);
        let store = Connection::open(self.kept.folder.store()).unwrap();
        let times = "SELECT boot_ns / 1000000000 FROM base_journal WHERE kind = 'runtime.scan.overran' ORDER BY sequence";
        let mut times = store.prepare(times).unwrap();
        let times = times.query_map([], |row| row.get(0)).unwrap();
        times.map(Result::unwrap).zip(bodies).collect()
    }
}

/// The bodies of the entries of a scan thread.
fn stored(folder: &Folder) -> Vec<Json> {
    let bodies = entries(folder).into_iter();
    let bodies = bodies.filter(|(kind, ..)| kind == "runtime.scan.overran");
    bodies.map(|(.., body)| body).collect()
}

fn frames_of(bodies: &[Json]) -> u64 {
    let frames = bodies.iter().map(|body| body["frames"].as_u64().unwrap());
    frames.sum()
}

#[test]
fn a_short_run_of_overruns_has_one_entry() {
    let mut told = Told::new();
    told.run(300, |second| (second == 20).then_some((Stage::Ended, 3)));
    // The thread told of it a second before the look.
    let expected = json!({
        "thread": THREAD,
        "run": "ended",
        "runs": 1,
        "frames": 3,
        "longest_delay_ms": 5000,
        "first_loss_ms_ago": 6000,
    });
    let bodies = told.stored().into_iter().map(|(_, body)| body);
    assert_eq!(bodies.collect::<Vec<_>>(), [expected]);
    assert_eq!(told.kept.close(), Vec::<String>::new());
}

#[test]
fn a_thread_that_falls_behind_every_ten_seconds_for_an_hour_has_one_entry_a_minute_with_all_of_it()
{
    let mut told = Told::new();
    let falls_behind = |second| (second % 10 == 0).then_some((Stage::Ended, 2));
    told.run(3600, falls_behind);
    let stored = told.stored();
    let minutes = stored
        .iter()
        .map(|(at, _)| f64::from(at - stored[0].0) / 60.0);
    assert!(minutes.eq((0..60).map(f64::from)), "{stored:?}");
    let told_of = stored
        .iter()
        .map(|(_, body)| (&body["runs"], &body["frames"]));
    let expected = [(1, 2)].into_iter().chain([(6, 12); 59]);
    let expected: Vec<_> = expected
        .map(|(runs, frames)| (json!(runs), json!(frames)))
        .collect();
    assert!(
        told_of.eq(expected.iter().map(|(runs, frames)| (runs, frames))),
        "{stored:?}"
    );
    // The rest came within a minute of the last entry.
    let left = line("INFO", LEFT, "runs=5 frames=10");
    assert_eq!(told.kept.close(), [left]);
}

/// The thread tells of it twice, and the minutes between the two have none.
#[test]
fn a_run_of_five_minutes_has_an_entry_at_its_first_minute_and_one_at_its_end() {
    let mut told = Told::new();
    told.run(600, |second| match second {
        60 => Some((Stage::GoesOn, 9)),
        300 => Some((Stage::Ended, 40)),
        _ => None,
    });
    let stored = told.stored();
    let said = |(at, body): &(u32, Json)| {
        let of = ["run", "runs", "frames"].map(|field| body[field].clone());
        (at - stored[0].0, of)
    };
    let expected = [
        (0, [json!("goes_on"), json!(1), json!(9)]),
        (240, [json!("ended"), json!(1), json!(40)]),
    ];
    assert_eq!(stored.iter().map(said).collect::<Vec<_>>(), expected);
    assert_eq!(told.kept.close(), Vec::<String>::new());
}

/// The minute of one holds back nothing of the other.
#[test]
fn two_threads_have_entries_of_their_own_each_with_its_own_minute() {
    let mut told = Told::new();
    let other = told.thread("kelva-scan-1");
    told.run(100, |second| {
        if second % 20 == 5 {
            other.tell(Overran {
                run: Stage::Ended,
                runs: 1,
                frames: 5,
                longest_delay: SECOND,
                began: MonotonicTime::from_origin(Duration::ZERO),
            });
        }
        (second % 20 == 0).then_some((Stage::Ended, 2))
    });
    let stored = told.stored();
    let said = |(at, body): &(u32, Json)| {
        let thread = body["thread"].as_str().unwrap().to_owned();
        (at - stored[0].0, thread, body["frames"].clone())
    };
    let expected = [(0, 1, 5), (15, 0, 2), (60, 1, 15), (75, 0, 6)];
    let expected =
        expected.map(|(at, number, frames)| (at, format!("kelva-scan-{number}"), json!(frames)));
    assert_eq!(stored.iter().map(said).collect::<Vec<_>>(), expected);
    let left = [("0", "runs=1 frames=2"), ("1", "runs=1 frames=5")];
    let left =
        left.map(|(number, fields)| format!("INFO {LEFT} thread=\"kelva-scan-{number}\" {fields}"));
    assert_eq!(told.kept.close(), left);
}

/// The parts and the thread are read in the same look, and wait for five seconds. That makes none late, and the first loss
/// was no longer ago for it.
#[test]
fn an_entry_that_waited_while_one_before_it_was_refused_is_late_and_no_other_is() {
    for is_refused in [false, true] {
        let mut told = Told::new();
        let locker = locker(&mut told.kept);
        for _ in 0..9 {
            told.kept.watched.look_after(SECOND);
        }
        told.tell(Stage::Ended, 1, SECOND);
        told.kept.watched.look_after(SECOND);
        let looked = u32::try_from(told.now().since_origin().as_secs()).unwrap();
        told.kept.watched.clock.advance(5 * SECOND);
        for (part, is_locked) in [
            (Part::Driver, is_refused),
            (Part::Api, false),
            (Part::Scan, false),
        ] {
            set_locked(&locker, is_locked);
            let (of, _, is_stored) = told.kept.by_hand.store_next().unwrap();
            assert_eq!((of, is_stored), (part, !is_locked));
        }
        // This one is made after the refused one, and does not wait for it.
        told.run(100, |_| None);
        let store = Connection::open(told.kept.folder.store()).unwrap();
        let rows = "SELECT concat_ws(' ', ifnull(body ->> 'part', 'overruns'), recorded_late, boot_ns / 1000000000 - ?, \
                    body ->> 'first_loss_ms_ago') \
                    FROM base_journal WHERE sequence BETWEEN 2 AND 4 ORDER BY sequence";
        let mut rows = store.prepare(rows).unwrap();
        let rows = rows
            .query_map([looked], |row| row.get::<_, String>(0))
            .unwrap();
        let rows: Vec<_> = rows.map(Result::unwrap).collect();
        let expected = match is_refused {
            false => ["driver 0 0", "api 0 0", "overruns 0 0 2000"],
            true => ["api 1 0", "overruns 1 0 2000", "driver 0 60"],
        };
        assert_eq!(rows, expected);
    }
}

/// The scan thread has no id, and what stores the entry is the node itself.
#[test]
fn the_overruns_of_a_scan_thread_are_told_by_the_node_and_about_it() {
    let mut told = Told::new();
    told.run(2, |second| (second == 1).then_some((Stage::Ended, 3)));
    let store = Connection::open(told.kept.folder.store()).unwrap();
    let envelopes = "SELECT concat_ws(' ', actor_kind, actor_name, actor_known, subject_kind, outcome) FROM base_journal \
                     WHERE kind = 'runtime.scan.overran' AND actor = subject \
                     AND actor = (SELECT id FROM base_service WHERE code = 'node')";
    let mut envelopes = store.prepare(envelopes).unwrap();
    let envelopes = envelopes.query_map([], |row| row.get::<_, String>(0));
    let envelopes: Vec<_> = envelopes.unwrap().map(Result::unwrap).collect();
    assert_eq!(envelopes, ["node_service Node own node_service"]);
}

/// The first of them went on, so the end that came after it is of the same run.
#[test]
fn the_last_line_adds_what_a_thread_told_at_last_to_what_was_held_back_before_it() {
    let mut told = Told::new();
    told.run(1, |_| Some((Stage::Ended, 1)));
    told.tell(Stage::GoesOn, 9, SECOND);
    told.look_after(SECOND);
    told.tell(Stage::Stopped, 4, SECOND);
    assert_eq!(told.kept.close(), [line("INFO", LEFT, "runs=1 frames=13")]);
}

/// A thread that is given up at the stop never tells of its last run.
#[test]
fn the_last_line_has_the_frames_of_a_run_that_the_thread_never_told_of() {
    type Tell = Option<(Stage, u64)>;
    let cases: [([Tell; 2], &str); 4] = [
        ([None, None], "runs=0 frames=5"),
        ([Some((Stage::Ended, 3)), None], "runs=0 frames=5"),
        ([Some((Stage::GoesOn, 3)), None], "runs=0 frames=5"),
        (
            [Some((Stage::Ended, 3)), Some((Stage::Ended, 2))],
            "runs=1 frames=7",
        ),
    ];
    for (tells, left) in cases {
        let mut told = Told::new();
        told.run(2, |second| tells[second as usize - 1]);
        told.tells.lose(5);
        told.look_after(SECOND);
        assert_eq!(told.kept.close(), [line("INFO", LEFT, left)], "{tells:?}");
    }
}

/// Has the store take the next entry and not know it: the file is away just when the change is over, and back after that.
fn store_while_nobody_knows(told: &mut Told) {
    let here = &told.kept.folder.store();
    let away = &here.with_file_name("away");
    let locker = Connection::open(here).unwrap();
    set_locked(&locker, true);
    let store = &told.kept.store;
    thread::scope(|scope| {
        scope.spawn(move || {
            // It has seen that the file is there before it waits for the lock.
            let waits = || store.holder().is_some_and(|holder| holder.by.is_none());
            wait_until("the entry waits for the lock", waits);
            fs::rename(here, away).unwrap();
            set_locked(&locker, false);
        });
        assert!(matches!(told.kept.by_hand.store_next(), Some((.., false))));
    });
    fs::rename(away, here).unwrap();
}

/// It counts as refused, as with the changes of a part. So the sum can be too high, and is never too low.
#[test]
fn an_entry_that_was_stored_while_nobody_knew_has_its_frames_in_the_next_one_again_and_none_is_missing()
 {
    for (more, next, left) in [
        (0, Some((1, 3)), None),
        (2, Some((2, 5)), None),
        // The node stops before the minute is over.
        (0, None, Some("runs=1 frames=3")),
    ] {
        let mut told = Told::new();
        told.tell(Stage::Ended, 3, SECOND);
        told.look_after(SECOND);
        store_while_nobody_knows(&mut told);
        let missed = told.kept.log.with(MISSED);
        let words = "runs=1 frames=3 error=\"nobody knows whether it is stored: ";
        let words = line("ERROR", MISSED, words);
        assert!(
            matches!(&*missed, [one] if one.starts_with(&words)),
            "{missed:?}"
        );
        if more > 0 {
            told.tell(Stage::Ended, more, SECOND);
        }
        let mut expected = vec![(1, 3)];
        if let Some(next) = next {
            told.run(60, |_| None);
            expected.push(next);
            let again = format!("frames={} refused=1", next.1);
            assert_eq!(told.kept.log.with(AGAIN), [line("INFO", AGAIN, &again)]);
        }
        let entries = told.kept.watched.children.entries.as_ref().unwrap();
        assert_eq!(failed_so_far(entries), 1);
        let left = left.map(|left| line("INFO", LEFT, left));
        assert_eq!(told.kept.close(), left.into_iter().collect::<Vec<_>>());
        let bodies = stored(&told.kept.folder);
        let counts = bodies.iter().map(|body| {
            let [runs, frames] = ["runs", "frames"].map(|field| body[field].as_u64().unwrap());
            (runs, frames)
        });
        assert_eq!(counts.collect::<Vec<_>>(), expected);
        assert!(frames_of(&bodies) >= 3 + more);
    }
}

/// Whoever stops the node does not wait for a look, and what has no entry when the journal is gone is in the log.
#[test]
fn what_a_thread_tells_at_its_stop_has_an_entry_when_its_minute_allows_that_and_a_line_otherwise() {
    for (after, entries, left) in [(59, 1, "runs=2 frames=6"), (60, 2, "runs=1 frames=2")] {
        let mut told = Told::new();
        told.run(1, |_| Some((Stage::Ended, 1)));
        told.kept.watched.clock.advance(after * SECOND);
        told.tell(Stage::Stopped, 4, SECOND);
        let now = told.now();
        told.kept.watched.children.read_the_scans(now);
        while told.kept.by_hand.store_next().is_some() {}
        assert_eq!(told.stored().len(), entries);
        // It did not end in time, and tells more when nobody looks any more.
        told.tell(Stage::Stopped, 2, SECOND);
        assert_eq!(told.kept.close(), [line("INFO", LEFT, left)]);
    }
}

/// This is the supervisor with its own thread, and that has most of a second until its next look.
#[tokio::test]
async fn what_a_thread_has_told_since_the_last_look_is_taken_with_the_entries_at_the_stop() {
    let folder = Folder::new();
    let store = Store::open(&folder.store()).unwrap();
    let journal = Journal::start(&store, Clock::system(), untrusted(), boot("first"), None);
    let supervisor = alone(Clock::system());
    supervisor.keep(journal.unwrap().1);
    let tells = Tells::default();
    supervisor.reads(THREAD, tells.taker());
    tells.tell(Overran {
        run: Stage::Stopped,
        runs: 1,
        frames: 3,
        longest_delay: SECOND,
        began: Clock::system().now().monotonic(),
    });
    let entries = supervisor.take_entries().unwrap();
    assert_eq!(entries.stop(last()), Ok(()));
    assert_eq!(frames_of(&stored(&folder)), 3);
}

/// It tells of a run that is still open only when it ends, and that is in the middle of the stop of the node.
#[tokio::test(start_paused = true)]
async fn what_a_scan_thread_tells_at_its_end_has_an_entry_before_that_of_the_stop() {
    let has_ended = Arc::<AtomicBool>::default();
    let ends = Arc::clone(&has_ended);
    let log = on_each_line(move |line| {
        if line.contains("stopped part=scan thread") {
            ends.store(true, Ordering::SeqCst);
        }
    });
    let (building, node) = Building::with_node().await;
    let tells = Tells::default();
    tells.tell(Overran {
        run: Stage::Stopped,
        runs: 1,
        frames: 3,
        longest_delay: SECOND,
        began: building.clock.clock().now().monotonic(),
    });
    let mut take = tells.taker();
    let supervisor = &node.node.parts.supervisor;
    supervisor.reads("kelva-scan-1", move || {
        let told = has_ended.load(Ordering::SeqCst).then(&mut take);
        told.unwrap_or_default()
    });
    assert!(node.node.stop().await.is_in_order());
    drop(log);
    // The clock goes on so fast here that the thread of the node can lose a frame as well.
    let entries = entries(&building.folder).into_iter();
    let entries = entries.filter(|(.., body)| body["thread"] != THREAD);
    // Another thread stores the first answer on the clock beside the start, so its place is a matter of the machine.
    let (of_the_trust, kinds): (Vec<_>, Vec<_>) = entries
        .map(|(kind, ..)| kind)
        .partition(|kind| kind == "node.clock.trust_changed");
    assert_eq!(of_the_trust.len(), 1);
    let expected = [
        "node.zone_data.changed",
        "model.draft.opened",
        "model.revision.published",
        "node.file_authority.changed",
        "runtime.program.stored",
        "runtime.binding.stored",
        "runtime.scan.overran",
        "node.process.stopped",
    ];
    assert_eq!(kinds, expected);
}

/// The stop makes two entries itself: that of the overruns, and then that of the clock. It goes no further here before the
/// store has answered for the first, so a stop that is called too late is always found.
#[tokio::test(start_paused = true)]
async fn what_the_stop_still_puts_into_the_journal_is_stored_right_after_the_disk_has_failed() {
    let building = Building::new().await;
    building.system.says(true);
    let node = building.start("first").await;
    let supervisor = &node.node.parts.supervisor;
    supervisor.judge_only(&[]);
    let failed_by_now = {
        let mut children = lock(&supervisor.children);
        // So that nothing else has an entry from here on.
        children.scans.clear();
        let entries = after_an_error(&building.folder, children.entries.take().unwrap());
        let failed = failures(&entries);
        children.entries = Some(entries);
        failed
    };
    // The supervisor looks on a thread of its own, and gets nothing.
    let stops = thread::current().id();
    let is_the_stop = move || thread::current().id() == stops;
    let mut overran = Some(Overran {
        run: Stage::Stopped,
        runs: 1,
        frames: 3,
        longest_delay: SECOND,
        began: building.clock.clock().now().monotonic(),
    });
    supervisor.reads("kelva-scan-1", move || {
        (is_the_stop().then(|| overran.take()).flatten(), 0)
    });
    let store = Connection::open(building.store()).unwrap();
    supervisor.reads("kelva-scan-2", move || {
        if is_the_stop() {
            let stored =
                "SELECT EXISTS (SELECT 1 FROM base_journal WHERE kind = 'runtime.scan.overran')";
            let is_stored = || store.query_row(stored, [], |row| row.get(0)).unwrap();
            wait_until("the store has answered", || {
                failed_by_now() > 0 || is_stored()
            });
        }
        Lost::default()
    });
    assert!(node.node.stop().await.is_in_order());
    let mut entries = entries(&building.folder);
    let last = entries.split_off(entries.len() - 3);
    let kinds = last.iter().map(|(kind, ..)| &**kind);
    let expected = [
        "runtime.scan.overran",
        "node.clock.trust_changed",
        "node.process.stopped",
    ];
    assert_eq!(kinds.collect::<Vec<_>>(), expected);
    assert_eq!(last[2].2["not_stored_before"], 0);
}

#[test]
fn what_a_full_disk_refuses_is_in_the_first_entry_that_has_room() {
    let mut told = Told::new();
    told.kept.by_hand.leave_room(0);
    let falls_behind = |second| (second % 10 == 0).then_some((Stage::Ended, 2));
    told.run(200, falls_behind);
    assert_eq!(told.stored(), []);
    let [missed] = &*told.kept.log.with(MISSED) else {
        panic!("{:?}", told.kept.log.with(MISSED));
    };
    let first = line("ERROR", MISSED, "runs=1 frames=2 error=");
    assert!(
        missed.starts_with(&first) && missed.contains("full"),
        "{missed}"
    );
    told.kept.by_hand.leave_room(100);
    told.run(60, |_| None);
    let bodies = told.stored();
    assert_eq!(bodies.len(), 1);
    let sums = ["runs", "frames"].map(|field| bodies[0].1[field].clone());
    assert_eq!(sums, [json!(20), json!(40)]);
    let again = line("INFO", AGAIN, "frames=40 refused=4");
    assert_eq!(told.kept.log.with(AGAIN), [again]);
    assert_eq!(told.kept.close(), Vec::<String>::new());
}

/// The log has one line for all the tries, whatever the reason is.
#[test]
fn that_the_overruns_find_no_room_or_nobody_to_store_them_is_said_once() {
    for (is_full, why) in [
        (true, "too many entries wait"),
        (false, "nobody stores the entries any more"),
    ] {
        let mut told = Told::new();
        if is_full {
            fill(told.kept.watched.children.entries.as_mut().unwrap(), 0);
        } else {
            told.kept.by_hand.die();
        }
        for second in 0..300 {
            if second % 100 == 0 {
                told.tell(Stage::Ended, 1, SECOND);
            }
            told.look_after(SECOND);
        }
        let fields = format!("runs=1 frames=1 error=\"{why}\"");
        assert_eq!(told.kept.log.with(MISSED), [line("ERROR", MISSED, &fields)]);
        assert_eq!(told.kept.close(), [line("INFO", LEFT, "runs=3 frames=3")]);
    }
}

/// How many seconds pass until a look, whether the thread has told of the end of a run or that it goes on, and with how
/// many frames, how many entries the store gets to then, and whether it is free for them.
type Step = (u32, Option<(bool, u64)>, usize, bool);

fn step() -> impl Strategy<Value = Step> {
    let seconds = prop_oneof![Just(1_u32), Just(20), Just(60)];
    let tells = proptest::option::of((any::<bool>(), 0..50_u64));
    (seconds, tells, 0..3_usize, any::<bool>())
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// And an entry says no more and no less than what the thread has told since the one before it.
    #[test]
    fn each_lost_frame_is_in_one_entry_or_in_the_last_line_whatever_the_store_refuses(
        steps in vec(step(), 1..40),
        never_told in 0..5_u64,
    ) {
        let mut told = Told::new();
        let locker = locker(&mut told.kept);
        let (mut reports, mut tries) = (Vec::new(), Vec::new());
        let mut goes_on = false;
        for (seconds, tells, count, is_free) in steps {
            if let Some((ends, frames)) = tells {
                // What follows a run that goes on is its end.
                goes_on = !ends && !goes_on;
                let run = if goes_on { Stage::GoesOn } else { Stage::Ended };
                told.tell(run, frames, SECOND);
                let at = told.now().since_origin() + seconds * SECOND;
                reports.push((i64::try_from(at.as_micros()).unwrap(), run, frames));
            }
            told.look_after(seconds * SECOND);
            set_locked(&locker, !is_free);
            tries.extend((0..count).map_while(|_| told.kept.by_hand.store_next()));
        }
        set_locked(&locker, false);
        told.tells.lose(never_told);
        let left = told.kept.close();

        let made = tries.windows(2).map(|pair| pair[1].1 - pair[0].1);
        prop_assert!(made.min() >= Some(60_000_000) || tries.len() < 2, "{:?}", tries);
        let mut reports = reports.iter().peekable();
        let mut bodies = stored(&told.kept.folder).into_iter();
        let (mut refused, mut missed, mut again) = (0, 0, Vec::new());
        let sums = |of: &[&(i64, Stage, u64)]| {
            let is_told_again = |pair: &&[&(i64, Stage, u64)]| pair[0].1 == Stage::GoesOn;
            let again = of.windows(2).filter(is_told_again).count();
            (of.len() - again, of.iter().map(|(.., frames)| frames).sum::<u64>())
        };
        for (_, at, is_stored) in tries {
            if !is_stored {
                missed += usize::from(refused == 0);
                refused += 1;
                continue;
            }
            let of: Vec<_> = std::iter::from_fn(|| reports.next_if(|(told, ..)| *told <= at)).collect();
            let (runs, frames) = sums(&of);
            let body = bodies.next().unwrap();
            prop_assert_eq!((&body["runs"], &body["frames"]), (&json!(runs), &json!(frames)));
            prop_assert_eq!(&body["run"], &json!(of.last().unwrap().1));
            if refused > 0 {
                again.push(line("INFO", AGAIN, &format!("frames={frames} refused={refused}")));
            }
            refused = 0;
        }
        prop_assert_eq!(bodies.next(), None);
        prop_assert_eq!(told.kept.log.with(MISSED).len(), missed);
        prop_assert_eq!(told.kept.log.with(AGAIN), again);
        let (runs, frames) = sums(&reports.collect::<Vec<_>>());
        let frames = frames + never_told;
        let is_left = runs > 0 || frames > 0;
        let last = is_left.then(|| line("INFO", LEFT, &format!("runs={runs} frames={frames}")));
        prop_assert_eq!(left, last.into_iter().collect::<Vec<_>>());
    }
}

/// Has the scan thread hang while this time goes by for the node, and waits until it has seen what it lost.
fn lose(node: &Running, building: &Building, meter: &ThreadMeter, time: Duration) {
    let before = meter.overruns();
    let hangs = node.node.parts.supervisor.put_in(Part::Scan, Fault::Block);
    wait_until("the scan thread hangs", || hangs.is_taken());
    building.clock.advance(time);
    drop(hangs);
    wait_until("it has seen its losses", || meter.overruns() > before);
    // Whoever reads what the threads count takes none of the losses from the supervisor.
    let _ = node.node.meter().readings(SECOND);
}

/// The scan thread is that of the node, and so is what stores the entries. The store is gone for one of them.
#[tokio::test(start_paused = true)]
async fn the_entries_and_the_last_line_have_every_frame_that_a_node_has_lost() {
    let log = Log::new();
    let (building, node) = Building::with_node().await;
    let supervisor = &node.node.parts.supervisor;
    supervisor.judge_only(&[]);
    let children = Arc::clone(&supervisor.children);
    let pool = node.node.parts.scan.as_ref().unwrap();
    let (name, meter) = pool.meters().next().unwrap();
    assert_eq!(name, THREAD);
    let meter = meter.clone();
    let look = || lock(&children).look(building.clock.clock().now().monotonic());
    let until_stored = |count: usize| {
        wait_until("the entry is stored", || {
            look();
            stored(&building.folder).len() >= count
        });
    };

    lose(&node, &building, &meter, 60 * SECOND);
    until_stored(1);
    building.take_store_away();
    lose(&node, &building, &meter, 60 * SECOND);
    wait_until("the entry is refused", || {
        look();
        let children = lock(&children);
        failed_so_far(children.entries.as_ref().unwrap()) > 0
    });
    building.bring_store_back();
    lose(&node, &building, &meter, 60 * SECOND);
    until_stored(2);
    lose(&node, &building, &meter, 20 * SECOND);
    assert!(node.node.stop().await.is_in_order());

    let left = log.with(LEFT).into_iter();
    let left = left.map(|line| {
        line.rsplit_once("frames=")
            .unwrap()
            .1
            .parse::<u64>()
            .unwrap()
    });
    let told = frames_of(&stored(&building.folder)) + left.sum::<u64>();
    assert_eq!(told, meter.overruns());
}
